use crate::config::CustomSlashSnippet;
use crate::i18n::Lang;
use crate::spellcheck::SpellChecker;
use crate::ui::motion::with_alpha;
use crate::ui::theme::{
    font_body, font_bold, font_mono, font_semibold, font_serif_bold, font_serif_semibold,
    ThemePalette,
};
use crate::ui::{EditorPrefs, UiAction};
use eframe::egui;
use eframe::egui::{Color32, Stroke, TextFormat, Ui};
use egui::text::LayoutJob;
use krono_core::daily::SimpleDate;
use krono_core::note::NoteMeta;
use layout::{append_inline_markdown, detect_bullet_line, detect_heading, detect_task_line};
use std::collections::HashSet;

mod caret;
mod doc_selection;
mod layout;
mod render;
mod render_chunk;
mod selection;
mod toolbar;
mod undo;
mod unicode;

pub use caret::paint_smooth_caret;
pub use doc_selection::{
    clear_doc_selection, doc_selection, hit_char_at, replace_char_span, selection_text,
    set_doc_selection, spans_segments, DocSelection, SegHit,
};
pub use render::render_markdown_editor;
pub use render_chunk::render_markdown_editor_chunk_ex;
pub use undo::get_global_cursor_char;
pub use undo::has_doc_undo_history;
pub use undo::record_doc_typing;
pub use undo::record_doc_undo_checkpoint;
pub use undo::set_global_cursor_char;
pub use undo::sync_doc_undo_after_mutation;
pub use undo::sync_doc_undo_external_for_path;
pub use undo::try_doc_undo_redo;
pub use unicode::finish_unicode_text_shortcuts;
pub use unicode::handle_unicode_text_shortcuts;

#[derive(Clone, Copy)]
pub struct ChunkContext {
    pub doc_editor_id: egui::Id,
    pub chunk_char_offset: usize,
    pub doc_char_len: usize,
    pub is_chunked: bool,
    pub chunk_idx: usize,
    pub chunk_count: usize,
}

#[allow(clippy::too_many_arguments)]
pub fn render_markdown_editor_chunk(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    today: SimpleDate,
    body: &mut String,
    editor_id: egui::Id,
    prefs: EditorPrefs,
    custom_snippets: &[CustomSlashSnippet],
    all_notes: &[NoteMeta],
    resolved_titles: &HashSet<String>,
    focus_body: bool,
    spellchecker: &mut SpellChecker,
    show_tail: bool,
    desired_rows: usize,
) -> (bool, Option<UiAction>) {
    render_markdown_editor_chunk_ex(
        ui,
        p,
        lang,
        today,
        body,
        editor_id,
        prefs,
        custom_snippets,
        all_notes,
        resolved_titles,
        focus_body,
        spellchecker,
        show_tail,
        desired_rows,
        None,
    )
}

/// Swaps the selected line(s) one line up or down, returning `(new_body, new_sel_start, new_sel_end)`.
pub fn swap_selected_lines(
    body: &str,
    sel_start: usize,
    sel_end: usize,
    move_up: bool,
) -> Option<(String, usize, usize)> {
    if body.is_empty() {
        return None;
    }
    let trailing_nl = body.ends_with('\n');
    let core = body.strip_suffix('\n').unwrap_or(body);
    let mut lines: Vec<&str> = core.split('\n').collect();
    if lines.len() < 2 {
        return None;
    }

    let total_chars = body.chars().count();
    let a = sel_start.min(sel_end).min(total_chars);
    let b = sel_start.max(sel_end).min(total_chars);

    let mut line_starts = Vec::with_capacity(lines.len());
    let mut acc = 0usize;
    for l in &lines {
        line_starts.push(acc);
        acc += l.chars().count() + 1;
    }

    let first_line = line_starts
        .partition_point(|&s| s <= a)
        .saturating_sub(1)
        .min(lines.len() - 1);
    let mut last_line = line_starts
        .partition_point(|&s| s <= b)
        .saturating_sub(1)
        .min(lines.len() - 1);
    if b > a && last_line > first_line && b == line_starts[last_line] {
        last_line -= 1;
    }

    let (new_a, new_b) = if move_up {
        if first_line == 0 {
            return None;
        }
        let moved_chars = lines[first_line - 1].chars().count() + 1;
        lines[first_line - 1..=last_line].rotate_left(1);
        (a.saturating_sub(moved_chars), b.saturating_sub(moved_chars))
    } else {
        if last_line + 1 >= lines.len() {
            return None;
        }
        let moved_chars = lines[last_line + 1].chars().count() + 1;
        lines[first_line..=last_line + 1].rotate_right(1);
        (a + moved_chars, b + moved_chars)
    };

    let mut out = lines.join("\n");
    if trailing_nl {
        out.push('\n');
    }
    let out_len = out.chars().count();
    Some((out, new_a.min(out_len), new_b.min(out_len)))
}

pub fn build_editor_layout_job(
    text: &str,
    wrap_width: f32,
    font_size: f32,
    heading_serif: bool,
    p: &ThemePalette,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    job.break_on_newline = true;

    let body_sz = font_size.clamp(14.0, 18.0);
    let base_lh = Some((body_sz * 1.6).round());
    let mono_sz = (body_sz - 1.5).max(12.0);
    let code_lh = Some((mono_sz * 1.55).round());

    let base_fmt = TextFormat {
        font_id: font_body(body_sz),
        color: p.text_primary,
        line_height: base_lh,
        ..Default::default()
    };

    let mut in_fence: Option<char> = None;

    for segment in text.split_inclusive('\n') {
        let (line, has_nl) = if let Some(stripped) = segment.strip_suffix('\n') {
            (stripped, "\n")
        } else {
            (segment, "")
        };

        let trimmed = line.trim_start();
        let fence_ch = if trimmed.starts_with("```") {
            Some('`')
        } else if trimmed.starts_with("~~~") {
            Some('~')
        } else {
            None
        };

        if let Some(ch) = fence_ch {
            let mut fmt = TextFormat {
                font_id: font_mono(mono_sz),
                color: p.accent_text,
                background: with_alpha(p.bg_code, 0.55),
                line_height: code_lh,
                ..Default::default()
            };
            job.append(line, 0.0, fmt.clone());
            if !has_nl.is_empty() {
                fmt.background = Color32::TRANSPARENT;
                job.append(has_nl, 0.0, fmt);
            }
            if in_fence == Some(ch) {
                in_fence = None;
            } else if in_fence.is_none() {
                in_fence = Some(ch);
            }
            continue;
        }

        if in_fence.is_some() {
            let mut fmt = TextFormat {
                font_id: font_mono(mono_sz),
                color: p.text_secondary,
                background: with_alpha(p.bg_code, 0.55),
                line_height: code_lh,
                ..Default::default()
            };
            job.append(line, 0.0, fmt.clone());
            if !has_nl.is_empty() {
                fmt.background = Color32::TRANSPARENT;
                job.append(has_nl, 0.0, fmt);
            }
            continue;
        }

        // Heading lines (Serif or Sans per user preference)
        if let Some((prefix_len, h_size, kind)) = detect_heading(line, body_sz) {
            let marker = &line[..prefix_len];
            let content = &line[prefix_len..];
            let h_font = match (kind, heading_serif) {
                (1, true) => font_serif_bold(h_size),
                (1, false) => font_bold(h_size),
                (2, true) => font_serif_semibold(h_size),
                (2, false) => font_semibold(h_size),
                _ => font_semibold(h_size),
            };
            let lh = h_size * 1.45;
            job.append(
                marker,
                0.0,
                TextFormat {
                    font_id: font_mono(h_size * 0.68),
                    color: p.text_muted,
                    line_height: Some(lh),
                    ..Default::default()
                },
            );
            job.append(
                content,
                0.0,
                TextFormat {
                    font_id: h_font.clone(),
                    color: p.text_primary,
                    line_height: Some(lh),
                    ..Default::default()
                },
            );
            if !has_nl.is_empty() {
                job.append(
                    has_nl,
                    0.0,
                    TextFormat {
                        font_id: h_font,
                        color: p.text_primary,
                        line_height: Some(lh),
                        ..Default::default()
                    },
                );
            }
            continue;
        }

        // Blockquotes
        if trimmed.starts_with("> ") || trimmed == ">" {
            let indent_len = line.len() - trimmed.len();
            if indent_len > 0 {
                job.append(&line[..indent_len], 0.0, base_fmt.clone());
            }
            let marker_len = if trimmed.starts_with("> ") { 2 } else { 1 };
            job.append(
                &trimmed[..marker_len],
                0.0,
                TextFormat {
                    font_id: font_bold(body_sz),
                    color: p.accent_text,
                    line_height: base_lh,
                    ..Default::default()
                },
            );
            let quote_fmt = TextFormat {
                font_id: font_body(body_sz),
                color: p.text_secondary,
                italics: true,
                line_height: base_lh,
                ..Default::default()
            };
            append_inline_markdown(&mut job, &trimmed[marker_len..], &quote_fmt, p);
            if !has_nl.is_empty() {
                job.append(has_nl, 0.0, base_fmt.clone());
            }
            continue;
        }

        // Checklists (`- [ ] ` / `- [x] `)
        if let Some((prefix, rest, done)) = detect_task_line(line) {
            job.append(
                prefix,
                0.0,
                TextFormat {
                    font_id: font_mono(mono_sz),
                    color: if done { p.success } else { p.accent_text },
                    line_height: base_lh,
                    ..Default::default()
                },
            );
            let mut task_fmt = base_fmt.clone();
            if done {
                task_fmt.color = p.text_muted;
                task_fmt.strikethrough = Stroke::new(1.0_f32, p.text_muted);
            }
            append_inline_markdown(&mut job, rest, &task_fmt, p);
            if !has_nl.is_empty() {
                job.append(has_nl, 0.0, base_fmt.clone());
            }
            continue;
        }

        // Bullets (`- ` / `* `)
        if let Some((prefix, rest)) = detect_bullet_line(line) {
            job.append(
                prefix,
                0.0,
                TextFormat {
                    font_id: font_bold(body_sz),
                    color: p.accent_text,
                    line_height: base_lh,
                    ..Default::default()
                },
            );
            append_inline_markdown(&mut job, rest, &base_fmt, p);
            if !has_nl.is_empty() {
                job.append(has_nl, 0.0, base_fmt.clone());
            }
            continue;
        }

        // Horizontal rule
        if trimmed == "---" || trimmed == "***" {
            job.append(
                line,
                0.0,
                TextFormat {
                    font_id: font_mono(mono_sz),
                    color: p.text_muted,
                    line_height: base_lh,
                    ..Default::default()
                },
            );
            if !has_nl.is_empty() {
                job.append(has_nl, 0.0, base_fmt.clone());
            }
            continue;
        }

        append_inline_markdown(&mut job, line, &base_fmt, p);
        if !has_nl.is_empty() {
            job.append(has_nl, 0.0, base_fmt.clone());
        }
    }

    if text.is_empty() {
        job.append("", 0.0, base_fmt);
    }
    job
}

#[cfg(test)]
mod tests;
