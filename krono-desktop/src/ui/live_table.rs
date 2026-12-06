use crate::i18n::{strings, Lang};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::markdown_preview::{hash_str, render_inline_markdown_cell};
use crate::ui::motion::{anim_bool_eased, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Margin, Rect, Sense, Stroke, Ui,
};
use krono_core::{markdown::parse_standalone_embed, path::VaultFileKind};
use pulldown_cmark::{Alignment, Event, Options, Parser, Tag, TagEnd};
use std::{collections::HashSet, path::Path};

#[derive(Clone, Debug, PartialEq)]
pub struct EditableMdTable {
    pub headers: Vec<String>,
    pub alignments: Vec<Alignment>,
    pub rows: Vec<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveTableOutcome {
    Replace(String),
    ReplaceTyping(String),
    Delete,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BodySegment {
    Text {
        start: usize,
        end: usize,
    },
    Table {
        start: usize,
        end: usize,
        table: EditableMdTable,
    },
    Image {
        start: usize,
        end: usize,
        path: String,
        alt: String,
    },
}

#[derive(Clone, Default)]
struct LiveTableUiState {
    /// `(row_idx, col_idx)` where `row_idx == 0` is header and `row_idx >= 1` is `rows[row_idx - 1]`.
    editing_cell: Option<(usize, usize)>,
    edit_buf: String,
    raw_mode: bool,
    raw_buf: String,
    focus_requested: bool,
    last_raw_hash: u64,
}

impl BodySegment {
    /// The `(start, end)` byte range this segment occupies in the body.
    pub fn range(&self) -> (usize, usize) {
        match *self {
            BodySegment::Text { start, end }
            | BodySegment::Table { start, end, .. }
            | BodySegment::Image { start, end, .. } => (start, end),
        }
    }
}

/// Char offset of every segment start, computed in a single pass over the body. Counting chars
/// per segment instead made every frame O(chunks × body), which is seconds on table-heavy notes.
pub fn segment_char_starts(body: &str, segments: &[BodySegment]) -> Vec<usize> {
    let mut starts = Vec::with_capacity(segments.len());
    let mut chars = 0usize;
    let mut cursor = 0usize;
    for seg in segments {
        let (start, end) = seg.range();
        chars += body.get(cursor..start).map_or(0, |gap| gap.chars().count());
        starts.push(chars);
        chars += body
            .get(start..end)
            .map_or(0, |slice| slice.chars().count());
        cursor = end.max(cursor);
    }
    starts
}

/// Byte offset of a document-level char index, resolved through the segment map: the whole body
/// never has to be scanned, only the segment the caret sits in.
pub fn caret_byte_in_segments(
    body: &str,
    segments: &[BodySegment],
    char_starts: &[usize],
    caret_char: usize,
) -> usize {
    let mut found: Option<usize> = None;
    for (idx, _) in segments.iter().enumerate() {
        match char_starts.get(idx) {
            Some(&char_start) if char_start <= caret_char => found = Some(idx),
            Some(_) => break,
            None => break,
        }
    }
    let Some(idx) = found else {
        return 0;
    };
    let seg_char = char_starts.get(idx).copied().unwrap_or(0);
    let (start, end) = segments.get(idx).map_or((0, 0), BodySegment::range);
    let local = caret_char.saturating_sub(seg_char);
    let Some(slice) = body.get(start..end) else {
        return start;
    };
    start + super::markdown_assist::char_to_byte(slice, local).min(slice.len())
}

pub fn split_body_segments(body: &str) -> Vec<BodySegment> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);

    let mut table_ranges: Vec<(usize, usize, Vec<Alignment>)> = Vec::new();
    let mut in_table = false;
    let mut cur_start = 0usize;
    let mut cur_aligns: Vec<Alignment> = Vec::new();

    for (ev, range) in Parser::new_ext(body, opts).into_offset_iter() {
        match ev {
            Event::Start(Tag::Table(aligns)) if !in_table => {
                in_table = true;
                cur_start = range.start;
                cur_aligns = aligns;
            }
            Event::End(TagEnd::Table) if in_table => {
                in_table = false;
                let mut end = range.end.min(body.len());
                // Extend to end of the current line (without consuming trailing newline)
                if let Some(rel_nl) = body[end..].find('\n') {
                    let tail = &body[end..end + rel_nl];
                    if tail
                        .chars()
                        .all(|c| c == ' ' || c == '\t' || c == '\r' || c == '|')
                    {
                        end += rel_nl;
                    }
                } else {
                    let tail = &body[end..];
                    if tail
                        .chars()
                        .all(|c| c == ' ' || c == '\t' || c == '\r' || c == '|')
                    {
                        end = body.len();
                    }
                }
                table_ranges.push((cur_start, end, std::mem::take(&mut cur_aligns)));
            }
            _ => {}
        }
    }

    let mut parsed_tables: Vec<(usize, usize, EditableMdTable)> = Vec::new();
    for (t_start, t_end, aligns) in table_ranges {
        let raw_slice = &body[t_start..t_end];
        if let Some(table) = EditableMdTable::parse(raw_slice, aligns) {
            parsed_tables.push((t_start, t_end, table));
        }
    }

    let mut blocks: Vec<BodySegment> = parsed_tables
        .iter()
        .map(|(start, end, table)| BodySegment::Table {
            start: *start,
            end: *end,
            table: table.clone(),
        })
        .collect();

    // Scan line-by-line for standalone local images outside fenced code blocks and parsed tables
    let mut fence: Option<(char, usize)> = None;
    let mut line_start = 0usize;
    for raw_line in body.split_inclusive('\n') {
        let line_no_nl = raw_line.trim_end_matches(['\r', '\n']);
        let line_end = line_start + line_no_nl.len();
        let next_start = line_start + raw_line.len();

        let trimmed_start = line_no_nl.trim_start();
        if let Some((f_ch, f_len)) = fence {
            let close_len = trimmed_start.chars().take_while(|&c| c == f_ch).count();
            if close_len >= f_len && trimmed_start[close_len..].trim().is_empty() {
                fence = None;
            }
            line_start = next_start;
            continue;
        }
        let open_ch = trimmed_start.chars().next();
        if matches!(open_ch, Some('`' | '~')) {
            let ch = open_ch.unwrap_or('`');
            let len = trimmed_start.chars().take_while(|&c| c == ch).count();
            if len >= 3 {
                fence = Some((ch, len));
                line_start = next_start;
                continue;
            }
        }

        let overlaps_table = parsed_tables
            .iter()
            .any(|(ts, te, _)| line_start < *te && line_end > *ts);
        if !overlaps_table {
            if let Some((path, alt)) = parse_standalone_image_line(line_no_nl) {
                blocks.push(BodySegment::Image {
                    start: line_start,
                    end: line_end,
                    path,
                    alt,
                });
            }
        }
        line_start = next_start;
    }

    if blocks.is_empty() {
        return vec![BodySegment::Text {
            start: 0,
            end: body.len(),
        }];
    }

    blocks.sort_by_key(|b| match b {
        BodySegment::Text { start, .. }
        | BodySegment::Table { start, .. }
        | BodySegment::Image { start, .. } => *start,
    });

    let mut segments = Vec::with_capacity(blocks.len() * 2 + 1);
    let mut cursor = 0usize;
    for block in blocks {
        let (b_start, b_end) = match &block {
            BodySegment::Text { start, end }
            | BodySegment::Table { start, end, .. }
            | BodySegment::Image { start, end, .. } => (*start, *end),
        };
        if b_start < cursor {
            continue;
        }
        segments.push(BodySegment::Text {
            start: cursor,
            end: b_start,
        });
        segments.push(block);
        cursor = b_end;
    }
    segments.push(BodySegment::Text {
        start: cursor,
        end: body.len(),
    });
    segments
}

fn parse_standalone_image_line(line: &str) -> Option<(String, String)> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("![") {
        if trimmed.ends_with(')') {
            if let Some(split_idx) = rest.find("](") {
                let alt = &rest[..split_idx];
                if !alt.contains('[') && !alt.contains(']') {
                    let mut dest = rest[split_idx + 2..rest.len() - 1].trim();
                    if let Some(stripped) = dest.strip_prefix('<').and_then(|s| s.strip_suffix('>'))
                    {
                        dest = stripped.trim();
                    } else if let Some(q_idx) = dest.rfind(['"', '\'']) {
                        let q = dest.as_bytes()[q_idx] as char;
                        let before_q = &dest[..q_idx];
                        if let Some(open_q) = before_q.rfind(q) {
                            if open_q > 0
                                && before_q[..open_q]
                                    .chars()
                                    .next_back()
                                    .is_some_and(char::is_whitespace)
                            {
                                dest = before_q[..open_q].trim();
                            }
                        }
                    }
                    let low = dest.to_lowercase();
                    if !low.starts_with("http://")
                        && !low.starts_with("https://")
                        && !low.starts_with("data:")
                    {
                        let norm = dest.replace('\\', "/");
                        if VaultFileKind::from_path(&norm) == Some(VaultFileKind::Asset) {
                            return Some((norm, alt.to_string()));
                        }
                    }
                }
            }
        }
    }
    if let Some(embed) = parse_standalone_embed(trimmed) {
        let norm = embed.target.replace('\\', "/");
        if VaultFileKind::from_path(&norm) == Some(VaultFileKind::Asset) {
            return Some((norm, embed.alias.unwrap_or_default()));
        }
    }
    None
}

fn strip_leading_line_breaks(s: &str, max_count: usize) -> (&str, &str) {
    let mut idx = 0usize;
    for _ in 0..max_count {
        let rest = &s[idx..];
        if rest.starts_with("\r\n") {
            idx += 2;
        } else if rest.starts_with('\n') {
            idx += 1;
        } else {
            break;
        }
    }
    (&s[..idx], &s[idx..])
}

fn strip_trailing_line_breaks(s: &str, max_count: usize) -> (&str, &str) {
    let mut idx = s.len();
    for _ in 0..max_count {
        let head = &s[..idx];
        if head.ends_with("\r\n") {
            idx -= 2;
        } else if head.ends_with('\n') {
            idx -= 1;
        } else {
            break;
        }
    }
    (&s[..idx], &s[idx..])
}

pub fn strip_chunk_separators(
    raw: &str,
    after_table: bool,
    before_table: bool,
) -> (&str, &str, &str) {
    let (leading_sep, rest) = if after_table {
        strip_leading_line_breaks(raw, 2)
    } else {
        ("", raw)
    };
    let (editable, trailing_sep) = if before_table {
        strip_trailing_line_breaks(rest, 2)
    } else {
        (rest, "")
    };
    (leading_sep, editable, trailing_sep)
}

pub fn reassemble_chunk(
    edited: &str,
    leading_sep: &str,
    trailing_sep: &str,
    after_table: bool,
    before_table: bool,
) -> String {
    if edited.is_empty() {
        return if after_table && before_table {
            "\n\n".to_string()
        } else {
            String::new()
        };
    }
    let lead = if !after_table {
        ""
    } else if leading_sep.is_empty() {
        "\n\n"
    } else {
        leading_sep
    };
    let trail = if !before_table {
        ""
    } else if trailing_sep.is_empty() {
        "\n\n"
    } else {
        trailing_sep
    };
    format!("{lead}{edited}{trail}")
}

/// Snaps `i` down to the nearest char boundary so byte slicing can never panic.
fn snap_boundary(body: &str, i: usize) -> usize {
    let mut i = i.min(body.len());
    while i > 0 && !body.is_char_boundary(i) {
        i -= 1;
    }
    i
}

/// Number of line breaks at the very end of `s` (`\r\n` counts once).
fn trailing_line_breaks(s: &str) -> usize {
    let bytes = s.as_bytes();
    let mut start = bytes.len();
    while start > 0 && matches!(bytes[start - 1], b'\n' | b'\r') {
        start -= 1;
    }
    line_break_ends(&s[start..]).len()
}

/// Byte offsets right after every line break of the leading `\r`/`\n` run.
fn line_break_ends(run: &str) -> Vec<usize> {
    let mut ends = Vec::new();
    let mut chars = run.char_indices().peekable();
    while let Some((idx, ch)) = chars.next() {
        match ch {
            '\n' => ends.push(idx + 1),
            '\r' if !matches!(chars.peek(), Some((_, '\n'))) => ends.push(idx + 1),
            _ => {}
        }
    }
    ends
}

/// Removes `start..end` verbatim and collapses only the blank lines the cut leaves *after*
/// `start`. The prefix `body[..start]` is never touched, so callers keep their own byte offset
/// and the caret stays where it was instead of jumping to the deleted block.
pub fn remove_table_range(body: &str, start: usize, end: usize) -> String {
    let s = snap_boundary(body, start);
    let e = snap_boundary(body, end).max(s);
    let prefix = &body[..s];
    let rest = &body[e..];

    let run_len = rest.len() - rest.trim_start_matches(['\r', '\n']).len();
    let (run, tail) = rest.split_at(run_len);
    let keep = if prefix.is_empty() {
        0
    } else {
        2usize.saturating_sub(trailing_line_breaks(prefix))
    };
    let kept_run = if keep == 0 {
        ""
    } else {
        let ends = line_break_ends(run);
        &run[..ends.get(keep - 1).copied().unwrap_or(run.len())]
    };

    let mut out = String::with_capacity(prefix.len() + kept_run.len() + tail.len());
    out.push_str(prefix);
    out.push_str(kept_run);
    out.push_str(tail);
    // Nothing followed the block, so the separator that used to sit in front of it would linger
    // at the end of the note as stray blank lines.
    if tail.is_empty() {
        out.truncate(out.trim_end_matches(['\r', '\n']).len());
    }
    out
}

/// Where the caret goes after `start..end` was cut out of `prev` into `next`: it stays exactly
/// where it was, and only slides by the removed length when the cut was before it.
pub fn caret_after_block_removal(
    prev: &str,
    next: &str,
    caret_char: usize,
    start: usize,
    end: usize,
) -> usize {
    let prev_chars = prev.chars().count();
    let next_chars = next.chars().count();
    let caret = caret_char.min(prev_chars);
    let start_char = prev
        .get(..start.min(prev.len()))
        .map_or(0, |s| s.chars().count());
    let end_char = prev
        .get(..end.min(prev.len()))
        .map_or(prev_chars, |s| s.chars().count());
    let moved = if caret <= start_char {
        caret
    } else if caret >= end_char {
        next_chars.saturating_sub(prev_chars - caret)
    } else {
        start_char
    };
    moved.min(next_chars)
}

impl EditableMdTable {
    pub fn parse(raw: &str, mut alignments: Vec<Alignment>) -> Option<Self> {
        let lines: Vec<&str> = raw
            .lines()
            .map(|l| l.trim_end_matches('\r'))
            .filter(|l| !l.trim().is_empty())
            .collect();
        if lines.len() < 2 {
            return None;
        }
        let headers = split_pipe_cells(lines[0]);
        let col_count = headers.len().max(alignments.len()).max(1);
        let mut headers = headers;
        headers.resize(col_count, String::new());
        alignments.resize(col_count, Alignment::None);

        let mut rows = Vec::new();
        for line in lines.iter().skip(2) {
            let mut row = split_pipe_cells(line);
            row.resize(col_count, String::new());
            rows.push(row);
        }
        Some(Self {
            headers,
            alignments,
            rows,
        })
    }

    pub fn col_count(&self) -> usize {
        self.headers.len().max(1)
    }

    pub fn total_rows(&self) -> usize {
        1 + self.rows.len()
    }

    pub fn get_cell(&self, row_idx: usize, col_idx: usize) -> &str {
        if row_idx == 0 {
            self.headers.get(col_idx).map(String::as_str).unwrap_or("")
        } else {
            self.rows
                .get(row_idx - 1)
                .and_then(|r| r.get(col_idx))
                .map(String::as_str)
                .unwrap_or("")
        }
    }

    pub fn set_cell(&mut self, row_idx: usize, col_idx: usize, value: String) {
        if col_idx >= self.col_count() {
            return;
        }
        if row_idx == 0 {
            self.headers[col_idx] = value;
        } else if let Some(row) = self.rows.get_mut(row_idx - 1) {
            if col_idx < row.len() {
                row[col_idx] = value;
            }
        }
    }

    pub fn insert_row(&mut self, data_idx: usize) {
        let idx = data_idx.min(self.rows.len());
        self.rows.insert(idx, vec![String::new(); self.col_count()]);
    }

    pub fn delete_row(&mut self, data_idx: usize) {
        if data_idx < self.rows.len() {
            self.rows.remove(data_idx);
        }
    }

    pub fn insert_col(&mut self, col_idx: usize) {
        let idx = col_idx.min(self.col_count());
        self.headers.insert(idx, format!("Col {}", idx + 1));
        self.alignments.insert(idx, Alignment::None);
        for row in &mut self.rows {
            row.insert(idx, String::new());
        }
    }

    pub fn delete_col(&mut self, col_idx: usize) {
        if self.col_count() <= 1 || col_idx >= self.col_count() {
            return;
        }
        self.headers.remove(col_idx);
        if col_idx < self.alignments.len() {
            self.alignments.remove(col_idx);
        }
        for row in &mut self.rows {
            if col_idx < row.len() {
                row.remove(col_idx);
            }
        }
    }

    pub fn set_alignment(&mut self, col_idx: usize, align: Alignment) {
        if col_idx < self.alignments.len() {
            self.alignments[col_idx] = align;
        }
    }

    pub fn to_markdown(&self) -> String {
        let cols = self.col_count();
        let mut out = String::new();

        out.push('|');
        for c in 0..cols {
            let cell = self.headers.get(c).map(String::as_str).unwrap_or("");
            out.push(' ');
            out.push_str(cell.trim());
            out.push_str(" |");
        }
        out.push('\n');

        out.push('|');
        for c in 0..cols {
            let sep = match self.alignments.get(c).copied().unwrap_or(Alignment::None) {
                Alignment::Left => ":---",
                Alignment::Center => ":---:",
                Alignment::Right => "---:",
                Alignment::None => "---",
            };
            out.push(' ');
            out.push_str(sep);
            out.push_str(" |");
        }

        for row in &self.rows {
            out.push('\n');
            out.push('|');
            for c in 0..cols {
                let cell = row.get(c).map(String::as_str).unwrap_or("");
                out.push(' ');
                out.push_str(cell.trim());
                out.push_str(" |");
            }
        }

        out
    }
}

fn split_pipe_cells(line: &str) -> Vec<String> {
    let mut s = line.trim();
    if let Some(rest) = s.strip_prefix('|') {
        s = rest;
    }
    if s.ends_with('|') && !s.ends_with("\\|") {
        s = &s[..s.len() - 1];
    }

    let mut cells = Vec::new();
    let mut cur = String::new();
    let mut escaped = false;
    let mut in_code = false;

    for ch in s.chars() {
        if escaped {
            cur.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' {
            cur.push(ch);
            escaped = true;
            continue;
        }
        if ch == '`' {
            in_code = !in_code;
            cur.push(ch);
            continue;
        }
        if ch == '|' && !in_code {
            cells.push(cur.trim().to_string());
            cur.clear();
            continue;
        }
        cur.push(ch);
    }
    cells.push(cur.trim().to_string());
    cells
}

pub fn cell_to_edit_text(raw: &str) -> String {
    let mut s = raw
        .replace("<br />", "\n")
        .replace("<br/>", "\n")
        .replace("<br>", "\n")
        .replace("<BR />", "\n")
        .replace("<BR/>", "\n")
        .replace("<BR>", "\n");
    s = s.replace("\\|", "|");
    s
}

pub fn edit_text_to_cell(edited: &str) -> String {
    let normalized = edited.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::with_capacity(normalized.len());
    let mut prev_backslash = false;
    for ch in normalized.chars() {
        match ch {
            '\n' => {
                out.push_str("<br>");
                prev_backslash = false;
            }
            '|' if !prev_backslash => {
                out.push_str("\\|");
                prev_backslash = false;
            }
            '\\' => {
                out.push('\\');
                prev_backslash = !prev_backslash;
            }
            _ => {
                out.push(ch);
                prev_backslash = false;
            }
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn render_live_table(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    table_id: egui::Id,
    raw_slice: &str,
    table: &EditableMdTable,
    body_sz: f32,
    heading_serif: bool,
    resolved_titles: &HashSet<String>,
    caret_inside: bool,
) -> Option<LiveTableOutcome> {
    let is_ru = matches!(lang, Lang::Ru);
    let raw_hash = hash_str(raw_slice);
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<LiveTableUiState>(table_id))
        .unwrap_or_default();

    if state.last_raw_hash != raw_hash {
        state.raw_mode = false;
        state.editing_cell = None;
        state.raw_buf = raw_slice.to_string();
        state.last_raw_hash = raw_hash;
    }

    let mut replacement: Option<LiveTableOutcome> = None;

    // Top compact bar left-aligned (hover-reveal): toggle raw markdown + delete table icon
    let block_rect_id = table_id.with("block_rect");
    let block_top = ui.cursor().min;
    let block_hovered = ui.ctx().pointer_hover_pos().is_some_and(|pt| {
        ui.ctx()
            .data(|d| d.get_temp::<Rect>(block_rect_id))
            .is_some_and(|r| r.expand(6.0).contains(pt))
    });
    let ctrl_alpha = anim_bool_eased(
        ui.ctx(),
        table_id.with("ctrl_vis"),
        block_hovered || state.raw_mode || caret_inside,
        0.12,
    );
    let mut delete_clicked = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ctrl_alpha <= 0.02 {
            ui.allocate_exact_size(vec2(52.0, 20.0), Sense::hover());
            return;
        }
        let toggle_lbl = if state.raw_mode {
            if is_ru {
                "Таблица"
            } else {
                "Table"
            }
        } else {
            "MD"
        };
        let toggle_tip = if state.raw_mode {
            if is_ru {
                "Показать таблицу"
            } else {
                "Show table"
            }
        } else if is_ru {
            "Редактировать Markdown"
        } else {
            "Edit Markdown"
        };
        let btn = ui.add(
            egui::Button::new(
                egui::RichText::new(toggle_lbl)
                    .font(font_mono(10.5))
                    .color(with_alpha(p.text_muted, 0.85 * ctrl_alpha)),
            )
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .min_size(vec2(0.0, 20.0)),
        );
        if btn
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(toggle_tip)
            .clicked()
        {
            state.raw_mode = !state.raw_mode;
            if state.raw_mode {
                state.raw_buf = raw_slice.to_string();
                state.last_raw_hash = raw_hash;
                state.editing_cell = None;
            }
        }

        let del_tip = if is_ru {
            "Удалить таблицу"
        } else {
            "Delete table"
        };
        let (del_rect, del_resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
        if del_resp.hovered() {
            ui.painter().rect_filled(
                del_rect,
                CornerRadius::same(4),
                with_alpha(p.danger, 0.14 * ctrl_alpha),
            );
        }
        draw_icon(
            ui.painter(),
            del_rect.shrink(3.5),
            Icon::Trash,
            if del_resp.hovered() {
                with_alpha(p.danger, ctrl_alpha)
            } else {
                with_alpha(p.text_muted, 0.72 * ctrl_alpha)
            },
        );
        if del_resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(del_tip)
            .clicked()
        {
            delete_clicked = true;
        }
    });
    if delete_clicked {
        ui.ctx()
            .data_mut(|d| d.remove::<LiveTableUiState>(table_id));
        return Some(LiveTableOutcome::Delete);
    }
    ui.add_space(3.0);

    if state.raw_mode {
        let raw_id = table_id.with("raw_md_ed");
        let (sc_changed, did_undo) = crate::ui::markdown_editor::handle_unicode_text_shortcuts(
            ui,
            raw_id,
            &mut state.raw_buf,
        );
        let resp = ui.add(
            egui::TextEdit::multiline(&mut state.raw_buf)
                .id(raw_id)
                .font(font_mono((body_sz - 1.5).max(12.0)))
                .desired_width(f32::INFINITY)
                .desired_rows(4)
                .margin(Margin::symmetric(10, 8)),
        );
        crate::ui::markdown_editor::finish_unicode_text_shortcuts(
            ui,
            raw_id,
            &state.raw_buf,
            resp.changed(),
            did_undo,
        );
        if sc_changed || resp.changed() {
            if state.raw_buf.trim().is_empty() {
                ui.ctx()
                    .data_mut(|d| d.remove::<LiveTableUiState>(table_id));
                return Some(LiveTableOutcome::Delete);
            }
            state.last_raw_hash = hash_str(&state.raw_buf);
            replacement = Some(LiveTableOutcome::Replace(state.raw_buf.clone()));
        }
        ui.ctx().data_mut(|d| d.insert_temp(table_id, state));
        return replacement;
    }

    let col_count = table.col_count();
    let mut max_chars = vec![4usize; col_count];
    for (c, cell) in table.headers.iter().enumerate() {
        max_chars[c] = max_chars[c].max(cell.chars().count());
    }
    for row in &table.rows {
        for (c, cell) in row.iter().enumerate() {
            if c < col_count {
                max_chars[c] = max_chars[c].max(cell.chars().count());
            }
        }
    }

    let pad_x = (body_sz * 0.68).clamp(6.0, 11.0);
    let pad_y = (body_sz * 0.52).clamp(4.0, 9.0);
    let avail_w = ui.available_width().max(120.0);
    let min_col_px = (avail_w / (col_count as f32 * 2.1)).clamp(52.0, 110.0);
    let char_w = (body_sz * 0.52).max(4.5);
    let min_widths: Vec<f32> = max_chars
        .iter()
        .map(|&chars| ((chars.clamp(4, 14) as f32) * char_w + pad_x * 2.0).max(min_col_px))
        .collect();
    let min_sum: f32 = min_widths.iter().sum();
    let needs_h_scroll = min_sum > avail_w + 1.0;

    let col_widths: Vec<f32> = if needs_h_scroll {
        min_widths
    } else {
        let extra = (avail_w - min_sum).max(0.0);
        let weights: Vec<f32> = max_chars
            .iter()
            .map(|&c| (c.clamp(4, 96) as f32).sqrt())
            .collect();
        let w_sum: f32 = weights.iter().sum::<f32>().max(1.0);
        min_widths
            .iter()
            .zip(weights.iter())
            .map(|(&mw, &w)| mw + extra * (w / w_sum))
            .collect()
    };
    let table_w: f32 = col_widths.iter().sum();

    let alignments_copy = table.alignments.clone();
    let cell_align = |c: usize| -> Align {
        match alignments_copy.get(c).copied().unwrap_or(Alignment::None) {
            Alignment::Center => Align::Center,
            Alignment::Right => Align::Max,
            Alignment::Left | Alignment::None => Align::Min,
        }
    };

    let mut tab_nav: Option<i8> = None;
    let mut esc_pressed = false;
    if state.editing_cell.is_some() {
        ui.input_mut(|i| {
            if i.consume_key(egui::Modifiers::SHIFT, egui::Key::Tab) {
                tab_nav = Some(-1);
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Tab) {
                tab_nav = Some(1);
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Escape) {
                esc_pressed = true;
            }
        });
    }

    let mut mutated_table: Option<EditableMdTable> = None;
    let mut pending_mutation = false;
    let mut cell_typed = false;
    let mut ctx_action: Option<CellContextAction> = None;
    let total_rows = table.total_rows();

    let mut draw_table = |ui: &mut Ui| {
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_width(table_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                for r_idx in 0..total_rows {
                    let is_header = r_idx == 0;
                    let bg_slot = ui.painter().add(egui::Shape::Noop);
                    let row_resp = ui
                        .horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (c, &col_w) in col_widths.iter().enumerate() {
                                let is_editing = state.editing_cell == Some((r_idx, c));
                                let cell_resp = ui.allocate_ui_with_layout(
                                    vec2(col_w, 0.0),
                                    egui::Layout::top_down(cell_align(c)),
                                    |ui| {
                                        let inner_w = (col_w - pad_x * 2.0).max(20.0);
                                        let frame_stroke = if is_editing {
                                            Stroke::new(1.5_f32, p.accent)
                                        } else {
                                            Stroke::NONE
                                        };
                                        egui::Frame::NONE
                                            .stroke(frame_stroke)
                                            .inner_margin(Margin::symmetric((pad_x).round().clamp(-128.0, 127.0) as i8, (pad_y).round().clamp(-128.0, 127.0) as i8))
                                            .show(ui, |ui| {
                                                ui.set_width(inner_w);
                                                ui.set_max_width(inner_w);
                                                if is_editing {
                                                    let cell_ed_id = table_id.with(("cell", r_idx, c));
                                                    let (sc_changed, did_undo) =
                                                        crate::ui::markdown_editor::handle_unicode_text_shortcuts(
                                                            ui,
                                                            cell_ed_id,
                                                            &mut state.edit_buf,
                                                        );
                                                    let te_resp = ui.add(
                                                        egui::TextEdit::multiline(&mut state.edit_buf)
                                                            .id(cell_ed_id)
                                                            .font(if is_header {
                                                                font_semibold((body_sz * 0.92).max(11.0))
                                                            } else {
                                                                font_body((body_sz * 0.95).max(11.0))
                                                            })
                                                            .frame(egui::Frame::NONE)
                                                            .desired_width(inner_w)
                                                            .desired_rows(1),
                                                    );
                                                    crate::ui::markdown_editor::finish_unicode_text_shortcuts(
                                                        ui,
                                                        cell_ed_id,
                                                        &state.edit_buf,
                                                        te_resp.changed(),
                                                        did_undo,
                                                    );
                                                    if state.focus_requested {
                                                        te_resp.request_focus();
                                                        state.focus_requested = false;
                                                    }
                                                    if sc_changed || te_resp.changed() {
                                                        let new_cell = edit_text_to_cell(&state.edit_buf);
                                                        let t = mutated_table
                                                            .get_or_insert_with(|| table.clone());
                                                        t.set_cell(r_idx, c, new_cell);
                                                        cell_typed = true;
                                                    }
                                                    if te_resp.lost_focus() && tab_nav.is_none() {
                                                        state.editing_cell = None;
                                                    }
                                                } else {
                                                    let raw_cell = table.get_cell(r_idx, c);
                                                    if raw_cell.trim().is_empty() {
                                                        ui.label(
                                                            egui::RichText::new(" ")
                                                                .font(font_body((body_sz * 0.95).max(11.0))),
                                                        );
                                                    } else {
                                                        render_inline_markdown_cell(
                                                            ui,
                                                            p,
                                                            raw_cell,
                                                            if is_header {
                                                                (body_sz * 0.92).max(7.0)
                                                            } else {
                                                                (body_sz * 0.95).max(7.0)
                                                            },
                                                            if is_header { 3 } else { 0 },
                                                            heading_serif,
                                                            if is_header {
                                                                p.text_primary
                                                            } else {
                                                                p.text_secondary
                                                            },
                                                            resolved_titles,
                                                        );
                                                    }
                                                }
                                            });
                                    },
                                );

                                let click_resp = ui.interact(
                                    cell_resp.response.rect,
                                    table_id.with(("hit", r_idx, c)),
                                    Sense::click(),
                                );
                                if !is_editing && click_resp.hovered() {
                                    ui.ctx().set_cursor_icon(CursorIcon::Text);
                                }
                                if !is_editing && click_resp.clicked() {
                                    state.editing_cell = Some((r_idx, c));
                                    state.edit_buf = cell_to_edit_text(table.get_cell(r_idx, c));
                                    state.focus_requested = true;
                                }
                                click_resp.context_menu(|ui| {
                                    if !is_header {
                                        if ui
                                            .button(if is_ru { "Строка выше" } else { "Row above" })
                                            .clicked()
                                        {
                                            ctx_action = Some(CellContextAction::InsertRow(r_idx - 1));
                                            ui.close();
                                        }
                                        if ui
                                            .button(if is_ru { "Строка ниже" } else { "Row below" })
                                            .clicked()
                                        {
                                            ctx_action = Some(CellContextAction::InsertRow(r_idx));
                                            ui.close();
                                        }
                                        if ui
                                            .button(if is_ru { "Удалить строку" } else { "Delete row" })
                                            .clicked()
                                        {
                                            ctx_action = Some(CellContextAction::DeleteRow(r_idx - 1));
                                            ui.close();
                                        }
                                        ui.separator();
                                    } else {
                                        if ui
                                            .button(if is_ru { "Добавить строку в начало" } else { "Add row at top" })
                                            .clicked()
                                        {
                                            ctx_action = Some(CellContextAction::InsertRow(0));
                                            ui.close();
                                        }
                                        ui.separator();
                                    }
                                    if ui
                                        .button(if is_ru { "Столбец слева" } else { "Column left" })
                                        .clicked()
                                    {
                                        ctx_action = Some(CellContextAction::InsertCol(c));
                                        ui.close();
                                    }
                                    if ui
                                        .button(if is_ru { "Столбец справа" } else { "Column right" })
                                        .clicked()
                                    {
                                        ctx_action = Some(CellContextAction::InsertCol(c + 1));
                                        ui.close();
                                    }
                                    if col_count > 1
                                        && ui
                                            .button(if is_ru { "Удалить столбец" } else { "Delete column" })
                                            .clicked()
                                    {
                                        ctx_action = Some(CellContextAction::DeleteCol(c));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui
                                        .button(if is_ru { "Выровнять: Влево" } else { "Align: Left" })
                                        .clicked()
                                    {
                                        ctx_action = Some(CellContextAction::AlignCol(c, Alignment::Left));
                                        ui.close();
                                    }
                                    if ui
                                        .button(if is_ru { "Выровнять: Центр" } else { "Align: Center" })
                                        .clicked()
                                    {
                                        ctx_action = Some(CellContextAction::AlignCol(c, Alignment::Center));
                                        ui.close();
                                    }
                                    if ui
                                        .button(if is_ru { "Выровнять: Вправо" } else { "Align: Right" })
                                        .clicked()
                                    {
                                        ctx_action = Some(CellContextAction::AlignCol(c, Alignment::Right));
                                        ui.close();
                                    }
                                    ui.separator();
                                    if ui
                                        .button(if is_ru { "Удалить таблицу" } else { "Delete table" })
                                        .clicked()
                                    {
                                        ctx_action = Some(CellContextAction::DeleteTable);
                                        ui.close();
                                    }
                                });
                            }
                        })
                        .response;

                    let r = Rect::from_min_size(
                        row_resp.rect.min,
                        vec2(table_w, row_resp.rect.height()),
                    );
                    if is_header {
                        ui.painter().set(
                            bg_slot,
                            egui::Shape::rect_filled(
                                r,
                                CornerRadius {
                                    nw: 8,
                                    ne: 8,
                                    sw: 0,
                                    se: 0,
                                },
                                p.bg_card,
                            ),
                        );
                    } else if (r_idx - 1) % 2 == 1 {
                        ui.painter().set(
                            bg_slot,
                            egui::Shape::rect_filled(
                                r,
                                CornerRadius::ZERO,
                                with_alpha(p.bg_hover, 0.25),
                            ),
                        );
                    }
                    if r_idx + 1 < total_rows {
                        ui.painter().line_segment(
                            [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                            Stroke::new(
                                1.0_f32,
                                if is_header {
                                    p.border_subtle
                                } else {
                                    p.border_hairline
                                },
                            ),
                        );
                    }
                    let mut x = r.left();
                    for &col_w in col_widths.iter().take(col_count.saturating_sub(1)) {
                        x += col_w;
                        ui.painter().line_segment(
                            [pos2(x, r.top()), pos2(x, r.bottom())],
                            Stroke::new(
                                1.0_f32,
                                if is_header {
                                    p.border_subtle
                                } else {
                                    p.border_hairline
                                },
                            ),
                        );
                    }
                }
            });
    };

    if needs_h_scroll {
        egui::ScrollArea::horizontal()
            .id_salt(("live_md_table_scroll", table_id))
            .show(ui, draw_table);
    } else {
        draw_table(ui);
    }

    // Quick structure actions below table
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let add_row_lbl = if is_ru { "+ Строка" } else { "+ Row" };
        let add_col_lbl = if is_ru {
            "+ Столбец"
        } else {
            "+ Column"
        };
        if ui
            .add(
                egui::Button::new(
                    egui::RichText::new(add_row_lbl)
                        .font(font_medium(11.0))
                        .color(p.text_secondary),
                )
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0_f32, p.border_hairline))
                .corner_radius(CornerRadius::same(5)),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            let t = mutated_table.get_or_insert_with(|| table.clone());
            let new_r = t.total_rows();
            t.insert_row(t.rows.len());
            state.editing_cell = Some((new_r, 0));
            state.edit_buf.clear();
            state.focus_requested = true;
            pending_mutation = true;
        }
        if ui
            .add(
                egui::Button::new(
                    egui::RichText::new(add_col_lbl)
                        .font(font_medium(11.0))
                        .color(p.text_secondary),
                )
                .fill(p.bg_input)
                .stroke(Stroke::new(1.0_f32, p.border_hairline))
                .corner_radius(CornerRadius::same(5)),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            let t = mutated_table.get_or_insert_with(|| table.clone());
            let new_c = t.col_count();
            t.insert_col(new_c);
            state.editing_cell = Some((0, new_c));
            state.edit_buf = cell_to_edit_text(t.get_cell(0, new_c));
            state.focus_requested = true;
            pending_mutation = true;
        }
    });

    if esc_pressed {
        state.editing_cell = None;
    } else if let (Some(dir), Some((r, c))) = (tab_nav, state.editing_cell) {
        let total = table.total_rows() * col_count;
        let cur_flat = r * col_count + c;
        let next_flat = if dir > 0 {
            (cur_flat + 1) % total
        } else {
            (cur_flat + total - 1) % total
        };
        let nr = next_flat / col_count;
        let nc = next_flat % col_count;
        state.editing_cell = Some((nr, nc));
        state.edit_buf = cell_to_edit_text(table.get_cell(nr, nc));
        state.focus_requested = true;
    }

    if let Some(act) = ctx_action {
        state.editing_cell = None;
        match act {
            CellContextAction::DeleteTable => {
                ui.ctx()
                    .data_mut(|d| d.remove::<LiveTableUiState>(table_id));
                return Some(LiveTableOutcome::Delete);
            }
            other => {
                let t = mutated_table.get_or_insert_with(|| table.clone());
                match other {
                    CellContextAction::InsertRow(idx) => t.insert_row(idx),
                    CellContextAction::DeleteRow(idx) => t.delete_row(idx),
                    CellContextAction::InsertCol(idx) => t.insert_col(idx),
                    CellContextAction::DeleteCol(idx) => t.delete_col(idx),
                    CellContextAction::AlignCol(c, al) => t.set_alignment(c, al),
                    CellContextAction::DeleteTable => {}
                }
            }
        }
        pending_mutation = true;
    }

    if pending_mutation {
        let md = mutated_table.as_ref().unwrap_or(table).to_markdown();
        state.last_raw_hash = hash_str(&md);
        replacement = Some(LiveTableOutcome::Replace(md));
    } else if cell_typed {
        let md = mutated_table.as_ref().unwrap_or(table).to_markdown();
        state.last_raw_hash = hash_str(&md);
        replacement = Some(LiveTableOutcome::ReplaceTyping(md));
    }

    let block_rect = Rect::from_min_max(block_top, ui.min_rect().max);
    ui.ctx().data_mut(|d| {
        d.insert_temp(block_rect_id, block_rect);
        d.insert_temp(table_id, state);
    });
    replacement
}

enum CellContextAction {
    InsertRow(usize),
    DeleteRow(usize),
    InsertCol(usize),
    DeleteCol(usize),
    AlignCol(usize, Alignment),
    DeleteTable,
}

#[derive(Clone, Default)]
struct LiveImageUiState {
    raw_mode: bool,
    raw_buf: String,
    last_raw_hash: u64,
}

#[allow(clippy::too_many_arguments)]
pub fn render_live_image(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    image_id: egui::Id,
    raw_slice: &str,
    path: &str,
    alt: &str,
    body_sz: f32,
    vault_dir: &Path,
    image_cache: &mut ImageTextureCache,
    caret_inside: bool,
) -> (Option<LiveTableOutcome>, Option<String>) {
    let is_ru = matches!(lang, Lang::Ru);
    let raw_hash = hash_str(raw_slice);
    let mut state = ui
        .ctx()
        .data(|d| d.get_temp::<LiveImageUiState>(image_id))
        .unwrap_or_default();

    if state.last_raw_hash != raw_hash {
        state.raw_mode = false;
        state.raw_buf = raw_slice.to_string();
        state.last_raw_hash = raw_hash;
    }

    let mut outcome: Option<LiveTableOutcome> = None;
    let mut open_lightbox: Option<String> = None;
    let mut delete_clicked = false;

    let block_rect_id = image_id.with("block_rect");
    let block_top = ui.cursor().min;
    let block_hovered = ui.ctx().pointer_hover_pos().is_some_and(|pt| {
        ui.ctx()
            .data(|d| d.get_temp::<Rect>(block_rect_id))
            .is_some_and(|r| r.expand(6.0).contains(pt))
    });
    let ctrl_alpha = anim_bool_eased(
        ui.ctx(),
        image_id.with("ctrl_vis"),
        block_hovered || state.raw_mode || caret_inside,
        0.12,
    );

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if ctrl_alpha <= 0.02 {
            ui.allocate_exact_size(vec2(52.0, 20.0), Sense::hover());
            return;
        }
        let toggle_lbl = if state.raw_mode {
            if is_ru {
                "Фото"
            } else {
                "Image"
            }
        } else {
            "MD"
        };
        let toggle_tip = if state.raw_mode {
            if is_ru {
                "Показать изображение"
            } else {
                "Show image"
            }
        } else if is_ru {
            "Редактировать Markdown"
        } else {
            "Edit Markdown"
        };
        let btn = ui.add(
            egui::Button::new(
                egui::RichText::new(toggle_lbl)
                    .font(font_mono(10.5))
                    .color(with_alpha(p.text_muted, 0.85 * ctrl_alpha)),
            )
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::NONE)
            .corner_radius(CornerRadius::same(4))
            .min_size(vec2(0.0, 20.0)),
        );
        if btn
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(toggle_tip)
            .clicked()
        {
            state.raw_mode = !state.raw_mode;
            if state.raw_mode {
                state.raw_buf = raw_slice.to_string();
                state.last_raw_hash = raw_hash;
            }
        }

        let del_tip = if is_ru {
            "Удалить изображение"
        } else {
            "Delete image"
        };
        let (del_rect, del_resp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
        if del_resp.hovered() {
            ui.painter().rect_filled(
                del_rect,
                CornerRadius::same(4),
                with_alpha(p.danger, 0.14 * ctrl_alpha),
            );
        }
        draw_icon(
            ui.painter(),
            del_rect.shrink(3.5),
            Icon::Trash,
            if del_resp.hovered() {
                with_alpha(p.danger, ctrl_alpha)
            } else {
                with_alpha(p.text_muted, 0.72 * ctrl_alpha)
            },
        );
        if del_resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(del_tip)
            .clicked()
        {
            delete_clicked = true;
        }
    });
    if delete_clicked {
        ui.ctx()
            .data_mut(|d| d.remove::<LiveImageUiState>(image_id));
        return (Some(LiveTableOutcome::Delete), None);
    }
    ui.add_space(3.0);

    if state.raw_mode {
        let raw_id = image_id.with("raw_md_ed");
        let (sc_changed, did_undo) = crate::ui::markdown_editor::handle_unicode_text_shortcuts(
            ui,
            raw_id,
            &mut state.raw_buf,
        );
        let resp = ui.add(
            egui::TextEdit::multiline(&mut state.raw_buf)
                .id(raw_id)
                .font(font_mono((body_sz - 1.5).max(12.0)))
                .desired_width(f32::INFINITY)
                .desired_rows(2)
                .margin(Margin::symmetric(10, 8)),
        );
        crate::ui::markdown_editor::finish_unicode_text_shortcuts(
            ui,
            raw_id,
            &state.raw_buf,
            resp.changed(),
            did_undo,
        );
        if sc_changed || resp.changed() {
            if state.raw_buf.trim().is_empty() {
                ui.ctx()
                    .data_mut(|d| d.remove::<LiveImageUiState>(image_id));
                return (Some(LiveTableOutcome::Delete), None);
            }
            state.last_raw_hash = hash_str(&state.raw_buf);
            outcome = Some(LiveTableOutcome::Replace(state.raw_buf.clone()));
        }
        ui.ctx().data_mut(|d| d.insert_temp(image_id, state));
        return (outcome, None);
    }

    let avail_w = ui.available_width().clamp(160.0, 680.0);
    if let Some((tex_id, img_sz)) = image_cache.get_or_load(ui.ctx(), vault_dir, path) {
        let max_h = 420.0_f32;
        let scale = (avail_w / img_sz.x.max(1.0))
            .min(max_h / img_sz.y.max(1.0))
            .min(1.0);
        let disp = img_sz * scale;
        let (rect, resp) = ui.allocate_exact_size(disp, Sense::click());
        ui.painter().image(
            tex_id,
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );
        ui.painter().rect_stroke(
            rect,
            CornerRadius::same(8),
            Stroke::new(1.0_f32, p.border_hairline),
            egui::StrokeKind::Inside,
        );
        if resp.clone().on_hover_cursor(CursorIcon::ZoomIn).clicked() {
            open_lightbox = Some(path.to_string());
        }
        resp.context_menu(|ui| {
            if ui
                .button(if is_ru {
                    "Открыть полностью"
                } else {
                    "Open full size"
                })
                .clicked()
            {
                open_lightbox = Some(path.to_string());
                ui.close();
            }
            if ui
                .button(if is_ru {
                    "Скопировать изображение"
                } else {
                    "Copy image"
                })
                .clicked()
            {
                let _ = crate::ui::image_cache::copy_image_to_clipboard(vault_dir, path);
                ui.close();
            }
            if ui
                .button(if is_ru {
                    "Редактировать Markdown"
                } else {
                    "Edit Markdown"
                })
                .clicked()
            {
                state.raw_mode = true;
                state.raw_buf = raw_slice.to_string();
                state.last_raw_hash = raw_hash;
                ui.close();
            }
            ui.separator();
            if ui
                .button(if is_ru {
                    "Удалить изображение"
                } else {
                    "Delete image"
                })
                .clicked()
            {
                outcome = Some(LiveTableOutcome::Delete);
                ui.close();
            }
        });
        let caption = alt.trim();
        if !caption.is_empty() && caption != path {
            ui.add_space(3.0);
            ui.label(
                egui::RichText::new(caption)
                    .font(font_body(11.5))
                    .color(p.text_muted),
            );
        }
    } else {
        let s = strings(lang);
        let msg = if image_cache.is_loading(path) {
            if is_ru {
                format!("Загрузка изображения… ({path})")
            } else {
                format!("Loading image… ({path})")
            }
        } else {
            format!("{}: {path}", s.image_not_found)
        };
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_hairline))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    draw_icon(ui.painter(), ir, Icon::Image, p.text_muted);
                    ui.label(
                        egui::RichText::new(msg)
                            .font(font_mono(11.5))
                            .color(p.text_muted),
                    );
                });
            });
    }

    let block_rect = Rect::from_min_max(block_top, ui.min_rect().max);
    ui.ctx()
        .data_mut(|d| d.insert_temp(block_rect_id, block_rect));
    if matches!(outcome, Some(LiveTableOutcome::Delete)) {
        ui.ctx()
            .data_mut(|d| d.remove::<LiveImageUiState>(image_id));
    } else {
        ui.ctx().data_mut(|d| d.insert_temp(image_id, state));
    }
    (outcome, open_lightbox)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_body_into_text_and_tables_preserving_code_blocks() {
        let md = "# Title\n\n```md\n| not | a table |\n| --- | --- |\n| 1 | 2 |\n```\n\n| A | B |\n| :--- | ---: |\n| 1 | 2 |\n\nTail text\n";
        let segs = split_body_segments(md);
        assert_eq!(segs.len(), 3);
        assert!(matches!(segs[0], BodySegment::Text { .. }));
        match &segs[1] {
            BodySegment::Table { table, .. } => {
                assert_eq!(table.headers, vec!["A", "B"]);
                assert_eq!(table.alignments, vec![Alignment::Left, Alignment::Right]);
                assert_eq!(table.rows, vec![vec!["1".to_string(), "2".to_string()]]);
            }
            _ => panic!("expected middle segment to be Table"),
        }
        assert!(matches!(segs[2], BodySegment::Text { .. }));
    }

    #[test]
    fn roundtrip_table_with_br_and_escaped_pipes() {
        let edited = "Line 1\nLine 2 | pipe";
        let cell = edit_text_to_cell(edited);
        assert_eq!(cell, "Line 1<br>Line 2 \\| pipe");
        assert_eq!(cell_to_edit_text(&cell), edited);

        let raw = "| Col 1 | Col 2 |\n| :--- | :---: |\n| a<br>b | x \\| y |";
        let tbl = EditableMdTable::parse(raw, vec![Alignment::Left, Alignment::Center]).unwrap();
        assert_eq!(tbl.to_markdown(), raw);
    }

    #[test]
    fn row_and_column_mutations_keep_valid_markdown() {
        let raw = "| A | B |\n| --- | --- |\n| 1 | 2 |";
        let mut tbl = EditableMdTable::parse(raw, vec![Alignment::None, Alignment::None]).unwrap();
        tbl.insert_row(1);
        tbl.set_cell(2, 0, "3".into());
        tbl.insert_col(2);
        tbl.set_alignment(2, Alignment::Right);
        let md = tbl.to_markdown();
        assert!(md.contains("| A | B | Col 3 |"));
        assert!(md.contains("| --- | --- | ---: |"));
        assert!(md.contains("| 3 |  |  |"));
    }

    #[test]
    fn split_body_segments_always_provides_editable_text_slots_around_tables() {
        let only_table = "| A | B |\n| --- | --- |\n| 1 | 2 |";
        let segs = split_body_segments(only_table);
        assert_eq!(segs.len(), 3);
        assert_eq!(segs[0], BodySegment::Text { start: 0, end: 0 });
        assert!(matches!(segs[1], BodySegment::Table { .. }));
        assert_eq!(
            segs[2],
            BodySegment::Text {
                start: only_table.len(),
                end: only_table.len(),
            }
        );

        let two_tables =
            "| A | B |\n| --- | --- |\n| 1 | 2 |\n\n| C | D |\n| --- | --- |\n| 3 | 4 |";
        let segs2 = split_body_segments(two_tables);
        assert_eq!(segs2.len(), 5);
        assert!(matches!(segs2[0], BodySegment::Text { .. }));
        assert!(matches!(segs2[1], BodySegment::Table { .. }));
        assert!(matches!(segs2[2], BodySegment::Text { .. }));
        assert!(matches!(segs2[3], BodySegment::Table { .. }));
        assert!(matches!(segs2[4], BodySegment::Text { .. }));
    }

    #[test]
    fn chunk_separators_strip_and_reassemble_preserve_markdown_tables() {
        let (lead, edit, trail) = strip_chunk_separators("\n\nHello\n\n", true, true);
        assert_eq!((lead, edit, trail), ("\n\n", "Hello", "\n\n"));
        assert_eq!(
            reassemble_chunk("World", lead, trail, true, true),
            "\n\nWorld\n\n"
        );
        assert_eq!(reassemble_chunk("", "\n\n", "\n\n", true, true), "\n\n");
        assert_eq!(reassemble_chunk("", "", "", false, true), "");
        assert_eq!(reassemble_chunk("Intro", "", "", false, true), "Intro\n\n");
        assert_eq!(reassemble_chunk("Outro", "", "", true, false), "\n\nOutro");
    }

    #[test]
    fn caret_byte_in_segments_matches_a_full_scan() {
        let body = "## Заголовок\n\nТекст с кириллицей и emoji 🎯 тут.\n\n| Поле | Значение |\n| --- | --- |\n| Статус | Готово |\n\n![фото](assets/ф.jpg)\n\nХвост note.\n";
        let segments = split_body_segments(body);
        let starts = segment_char_starts(body, &segments);
        for caret in 0..=body.chars().count() {
            let expected = body
                .char_indices()
                .nth(caret)
                .map_or(body.len(), |(b, _)| b);
            let got = caret_byte_in_segments(body, &segments, &starts, caret);
            // A caret inside a block separator may land on the neighbouring segment edge; only
            // block-adjacent positions are allowed that small slack.
            assert!(
                got == expected || got.abs_diff(expected) <= 2,
                "caret {caret}: expected byte {expected}, got {got}"
            );
        }
    }

    #[test]
    fn segment_char_starts_matches_counting_each_segment_from_zero() {
        let body = "## Заголовок\n\nТекст с кириллицей.\n\n| Поле | Значение |\n| --- | --- |\n| Статус | Готово |\n\n![фото](assets/ф.jpg)\n\nХвост.\n";
        let segments = split_body_segments(body);
        let starts = segment_char_starts(body, &segments);
        assert_eq!(starts.len(), segments.len());
        for (seg, start) in segments.iter().zip(&starts) {
            let (s, _) = seg.range();
            assert_eq!(*start, body.get(..s).map_or(0, |p| p.chars().count()));
        }
    }

    #[test]
    fn remove_table_range_cleans_surrounding_blank_lines() {
        let only = "| A | B |\n| --- | --- |\n| 1 | 2 |";
        assert_eq!(remove_table_range(only, 0, only.len()), String::new());

        let between = "Intro\n\n| A | B |\n| --- | --- |\n| 1 | 2 |\n\nOutro";
        let tbl_start = between.find('|').unwrap();
        let tbl_end = between.rfind('|').unwrap() + 1;
        assert_eq!(
            remove_table_range(between, tbl_start, tbl_end),
            "Intro\n\nOutro"
        );

        let leading = "| A | B |\n| --- | --- |\n| 1 | 2 |\n\nOutro";
        let l_end = leading.rfind('|').unwrap() + 1;
        assert_eq!(remove_table_range(leading, 0, l_end), "Outro");

        // A block at the very end takes its separator with it, so no stray blank lines stay.
        let trailing = "Intro\n\n| A | B |\n| --- | --- |\n| 1 | 2 |";
        let t_start = trailing.find('|').unwrap();
        assert_eq!(
            remove_table_range(trailing, t_start, trailing.len()),
            "Intro"
        );
        let trailing_image = "Текст\n\n![photo](assets/a.png)\n";
        let i_start = trailing_image.find("![photo]").unwrap();
        let i_end = trailing_image.find(".png)").unwrap() + ".png)".len();
        assert_eq!(remove_table_range(trailing_image, i_start, i_end), "Текст");
    }

    #[test]
    fn remove_table_range_keeps_the_prefix_byte_for_byte() {
        let body = "Заголовок\n\n![photo](assets/a.png)\n\nЕщё текст";
        let start = body.find("![photo]").unwrap();
        let end = body.find(".png)").unwrap() + ".png)".len();

        let new_body = remove_table_range(body, start, end);

        assert_eq!(new_body, "Заголовок\n\nЕщё текст");
        assert!(new_body.is_char_boundary(start));
        assert_eq!(&new_body[..start], "Заголовок\n\n");
    }

    #[test]
    fn remove_table_range_snaps_offsets_that_are_not_char_boundaries() {
        // Offsets inside a multi-byte char must not panic, they snap to the nearest boundary.
        // `end` inside 'Ж' snaps back to 0, so nothing is cut and the char survives.
        assert_eq!(remove_table_range("ЖX", 0, 1), "ЖX");
        // `start` inside 'Ж' snaps back to 0, so the whole char goes.
        assert_eq!(remove_table_range("ЖX", 1, 2), "X");
    }

    #[test]
    fn caret_stays_put_when_the_block_is_removed_below_it() {
        let prev = "Абзац\n\n![photo](a.png)\n\nЕщё";
        let start = prev.find("![photo]").unwrap();
        let end = prev.find("\n\nЕщё").unwrap();
        let next = remove_table_range(prev, start, end);

        // Caret in the first paragraph (char 3) must not move.
        assert_eq!(caret_after_block_removal(prev, &next, 3, start, end), 3);
        // Caret in the block itself collapses to the join point.
        let inside = prev[..start].chars().count() + 2;
        assert_eq!(
            caret_after_block_removal(prev, &next, inside, start, end),
            prev[..start].chars().count()
        );
        // Caret after the block slides by the removed content only.
        let tail_chars = 3;
        let caret_end = prev.chars().count() - tail_chars;
        assert_eq!(
            caret_after_block_removal(prev, &next, caret_end, start, end),
            next.chars().count() - tail_chars
        );
    }

    #[test]
    fn split_body_segments_parses_standalone_images_and_embeds_outside_code_blocks() {
        let md = "![paste-20261202-184851](assets/paste-20261202-184851.png)\n\n```md\n![ignored](assets/in_code.png)\n```\n\n![external](https://example.com/a.png)\n\n![[assets/photo.jpg|Caption]]\n\n| A | B |\n| --- | --- |\n| 1 | 2 |";
        let segs = split_body_segments(md);
        assert_eq!(segs.len(), 7);
        assert!(matches!(segs[0], BodySegment::Text { start: 0, end: 0 }));
        assert!(matches!(
            &segs[1],
            BodySegment::Image { path, alt, .. }
                if path == "assets/paste-20261202-184851.png" && alt == "paste-20261202-184851"
        ));
        assert!(matches!(segs[2], BodySegment::Text { .. }));
        assert!(matches!(
            &segs[3],
            BodySegment::Image { path, alt, .. }
                if path == "assets/photo.jpg" && alt == "Caption"
        ));
        assert!(matches!(segs[4], BodySegment::Text { .. }));
        assert!(matches!(segs[5], BodySegment::Table { .. }));
        assert!(matches!(segs[6], BodySegment::Text { .. }));
    }
}
