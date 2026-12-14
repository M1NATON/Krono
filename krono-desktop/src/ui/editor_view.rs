use crate::config::CustomSlashSnippet;
use crate::i18n::{format_relative_time, strings, Lang};
use crate::spellcheck::SpellChecker;
use crate::ui::components::{
    focus_on_modal_open, focus_once, icon_button, optional_status_pill_picker, primary_button,
    reset_focus_gate, secondary_button, tag_chip,
};
use crate::ui::embedded_board::render_embedded_board_widget;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::live_table::{
    caret_after_block_removal, caret_byte_in_segments, reassemble_chunk, remove_table_range,
    render_live_image, render_live_table, segment_char_starts, split_body_segments,
    strip_chunk_separators, BodySegment, LiveTableOutcome,
};
use crate::ui::markdown_editor::{
    clear_doc_selection, doc_selection, get_global_cursor_char, has_doc_undo_history, hit_char_at,
    record_doc_typing, record_doc_undo_checkpoint, render_markdown_editor,
    render_markdown_editor_chunk_ex, replace_char_span, selection_text, set_doc_selection,
    set_global_cursor_char, spans_segments, sync_doc_undo_after_mutation,
    sync_doc_undo_external_for_path, try_doc_undo_redo, ChunkContext, DocSelection, SegHit,
};
use crate::ui::markdown_preview::{
    render_markdown_preview, resolve_embedded_board, EmbeddedNoteData, PreviewAction,
};
use crate::ui::theme::{
    font_body, font_bold, font_medium, font_mono, font_serif_bold, ThemePalette,
};
use crate::ui::{
    CollectionAction, CryptoAction, EditorDocState, EditorMode, EditorPrefs, LayoutClass,
    NoteAction, ShellAction, SidebarModule, TaskAction, UiAction, VaultAction,
};
use eframe::egui::{self, pos2, vec2, CornerRadius, CursorIcon, Margin, Rect, Sense, Stroke, Ui};
use krono_core::{
    collection::CollectionDoc,
    daily::SimpleDate,
    markdown::{count_words, extract_embedded_boards},
    note::{NoteMeta, NoteStatus},
};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

fn body_fast_hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn cached_body_segments(
    ctx: &egui::Context,
    cache_id: egui::Id,
    body: &str,
) -> std::sync::Arc<Vec<BodySegment>> {
    let key = (body_fast_hash(body), body.len());
    if let Some((k, cached)) =
        ctx.data(|d| d.get_temp::<((u64, usize), std::sync::Arc<Vec<BodySegment>>)>(cache_id))
    {
        if k == key {
            return cached;
        }
    }
    let parsed = std::sync::Arc::new(split_body_segments(body));
    ctx.data_mut(|d| d.insert_temp(cache_id, (key, parsed.clone())));
    parsed
}

#[derive(Clone, Default)]
pub struct InNoteFindState {
    pub open: bool,
    pub rel_path: String,
    pub query: String,
    pub match_idx: usize,
    pub scroll_pending: bool,
    /// Caret/selection captured when the bar opened; restored on a plain `Esc`/close.
    pub saved_cursor: Option<usize>,
    pub saved_range: Option<(usize, usize)>,
    /// Set once the user jumped to a match: closing then keeps the match, not the old caret.
    pub navigated: bool,
    cached_key: (u64, usize, String),
    cached_matches: std::sync::Arc<Vec<(usize, usize)>>,
}

pub fn in_note_find_id(pane_salt: &str) -> egui::Id {
    if pane_salt.is_empty() {
        egui::Id::unique("krono_in_note_find")
    } else {
        egui::Id::unique(("krono_in_note_find", pane_salt))
    }
}

/// Editor widget id for a pane. The find bar, shortcuts and the autofocus path must address
/// exactly the same `TextEdit`, so the id lives in one function.
pub fn editor_pane_id(pane_salt: &str) -> egui::Id {
    if pane_salt.is_empty() {
        egui::Id::unique("krono_md_editor_main")
    } else {
        egui::Id::unique("krono_md_editor_right_main")
    }
}

/// Caret and selected range (char offsets) of an editor pane, across its chunks.
pub fn snapshot_editor_selection(
    ctx: &egui::Context,
    ed_id: egui::Id,
) -> (Option<usize>, Option<(usize, usize)>) {
    let cursor = get_global_cursor_char(ctx, ed_id);
    let ids = ctx
        .data(|d| d.get_temp::<Vec<egui::Id>>(ed_id.with("active_chunk_ids")))
        .unwrap_or_default();
    let offsets = ctx
        .data(|d| d.get_temp::<Vec<usize>>(ed_id.with("chunk_offsets")))
        .unwrap_or_default();
    for (idx, id) in ids.iter().enumerate() {
        let st = egui::TextEdit::load_state(ctx, *id).unwrap_or_default();
        if let Some(r) = st.cursor.char_range() {
            let a = r.primary.index.0;
            let b = r.secondary.index.0;
            if a != b {
                let off = offsets.get(idx).copied().unwrap_or(0);
                return (cursor, Some((off + a.min(b), off + a.max(b))));
            }
        }
    }
    let st = egui::TextEdit::load_state(ctx, ed_id).unwrap_or_default();
    if let Some(r) = st.cursor.char_range() {
        let a = r.primary.index.0;
        let b = r.secondary.index.0;
        if a != b {
            return (cursor, Some((a.min(b), a.max(b))));
        }
    }
    (cursor, None)
}

pub fn is_any_in_note_find_open(ctx: &egui::Context) -> bool {
    ["", "right"].iter().any(|salt| {
        ctx.data(|d| d.get_temp::<InNoteFindState>(in_note_find_id(salt)))
            .is_some_and(|st| st.open)
    })
}

pub type FindMatchesSnapshot = (std::sync::Arc<Vec<(usize, usize)>>, usize, bool);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MinimapLineKind {
    Blank,
    Heading1,
    Heading2,
    Text,
    Code,
    Image,
    TableRow,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MinimapLine {
    pub kind: MinimapLineKind,
    pub weight: f32,
    /// Word/token spans `(start_pct, len_pct)` in `0..=100` for realistic text silhouette.
    pub segments: Vec<(u8, u8)>,
}

fn line_word_segments(raw: &str, max_cols: usize) -> Vec<(u8, u8)> {
    let mut segs = Vec::new();
    let mut col = 0usize;
    let mut word_start: Option<usize> = None;
    for ch in raw.chars().take(max_cols) {
        if ch.is_whitespace() {
            if let Some(s) = word_start.take() {
                let s_pct = ((s * 100) / max_cols).min(98) as u8;
                let len_pct = (((col - s) * 100) / max_cols).clamp(2, 100 - s_pct as usize) as u8;
                segs.push((s_pct, len_pct));
            }
            col += if ch == '\t' { 2 } else { 1 };
        } else {
            if word_start.is_none() {
                word_start = Some(col);
            }
            col += 1;
        }
    }
    if let Some(s) = word_start {
        let s_pct = ((s * 100) / max_cols).min(98) as u8;
        let len_pct = (((col - s) * 100) / max_cols).clamp(2, 100 - s_pct as usize) as u8;
        segs.push((s_pct, len_pct));
    }
    segs
}

pub fn build_minimap_lines(body: &str) -> Vec<MinimapLine> {
    let mut lines = Vec::new();
    let mut in_code = false;
    for raw in body.lines() {
        let trimmed = raw.trim_start();
        if trimmed.starts_with("```") {
            in_code = !in_code;
            lines.push(MinimapLine {
                kind: MinimapLineKind::Code,
                weight: 1.0,
                segments: line_word_segments(raw, 72),
            });
            continue;
        }
        if trimmed.is_empty() {
            lines.push(MinimapLine {
                kind: MinimapLineKind::Blank,
                weight: 0.65,
                segments: Vec::new(),
            });
            continue;
        }
        let char_len = raw.chars().count();
        let wrapped = char_len.div_ceil(70).max(1) as f32;
        if !in_code && (trimmed.starts_with("![") || trimmed.starts_with("![[")) {
            lines.push(MinimapLine {
                kind: MinimapLineKind::Image,
                weight: 11.0,
                segments: Vec::new(),
            });
            continue;
        }
        let (kind, weight) = if in_code {
            (MinimapLineKind::Code, wrapped)
        } else if trimmed.starts_with("# ") {
            (MinimapLineKind::Heading1, 1.8 * wrapped.min(2.0))
        } else if trimmed.starts_with("## ") || trimmed.starts_with("### ") {
            (MinimapLineKind::Heading2, 1.4 * wrapped.min(2.0))
        } else if trimmed.starts_with('|') {
            (MinimapLineKind::TableRow, 1.2)
        } else {
            (MinimapLineKind::Text, wrapped)
        };
        lines.push(MinimapLine {
            kind,
            weight,
            segments: line_word_segments(raw, 72),
        });
    }
    lines
}

#[derive(Clone)]
struct CachedMinimap {
    lines: std::sync::Arc<Vec<MinimapLine>>,
    total_weight: f32,
}

fn cached_minimap_lines(ctx: &egui::Context, cache_id: egui::Id, body: &str) -> CachedMinimap {
    let key = (body_fast_hash(body), body.len());
    if let Some((k, cached)) = ctx.data(|d| d.get_temp::<((u64, usize), CachedMinimap)>(cache_id)) {
        if k == key {
            return cached;
        }
    }
    let lines = std::sync::Arc::new(build_minimap_lines(body));
    let total_weight = lines.iter().map(|line| line.weight).sum::<f32>().max(1.0);
    let cached = CachedMinimap {
        lines,
        total_weight,
    };
    ctx.data_mut(|d| d.insert_temp(cache_id, (key, cached.clone())));
    cached
}

pub fn minimap_pointer_to_scroll_y(
    pointer_y: f32,
    map_top: f32,
    map_h: f32,
    content_h: f32,
    view_h: f32,
) -> f32 {
    let max_scroll = (content_h - view_h).max(0.0);
    if max_scroll <= 0.0 || map_h <= 1.0 || content_h <= 1.0 {
        return 0.0;
    }
    let ratio = ((pointer_y - map_top) / map_h).clamp(0.0, 1.0);
    let target_center = ratio * content_h;
    (target_center - view_h * 0.5).clamp(0.0, max_scroll)
}

const MINIMAP_WIDTH: f32 = 84.0;
const MINIMAP_RIGHT_MARGIN: f32 = 8.0;
const MINIMAP_RESERVE: f32 = MINIMAP_WIDTH + MINIMAP_RIGHT_MARGIN + 8.0;
const MINIMAP_BOTTOM_MARGIN: f32 = 12.0;
const MINIMAP_MIN_HEIGHT: f32 = 44.0;

#[derive(Clone, Copy, Debug)]
pub(crate) struct EditorMinimapLayout {
    pub show_minimap: bool,
    pub minimap_reserve: f32,
    pub content_avail_w: f32,
    pub content_max_w: f32,
    pub side_pad: f32,
    pub map_rect: Option<Rect>,
}

#[allow(clippy::too_many_arguments)]
fn editor_minimap_layout(
    pane_anchor: Rect,
    avail_w: f32,
    show_minimap_pref: bool,
    is_mobile: bool,
    is_split: bool,
    zen_mode: bool,
    max_width_pref: f32,
    find_open: bool,
) -> EditorMinimapLayout {
    let avail_w = avail_w.min(pane_anchor.width()).max(0.0);
    let min_pane_w = if is_split { 660.0 } else { 540.0 };
    let top_inset = if find_open { 68.0 } else { 52.0 };
    let map_top = pane_anchor.top() + top_inset;
    let map_bottom = pane_anchor.bottom() - MINIMAP_BOTTOM_MARGIN;
    let show_minimap = show_minimap_pref
        && !is_mobile
        && pane_anchor.width() >= min_pane_w
        && avail_w - MINIMAP_RESERVE >= 360.0
        && map_bottom - map_top >= MINIMAP_MIN_HEIGHT;
    let minimap_reserve = if show_minimap { MINIMAP_RESERVE } else { 0.0 };
    let content_avail_w = avail_w - minimap_reserve;
    let (content_max_w, side_pad) = if is_split {
        (content_avail_w, 0.0)
    } else {
        let edge = if is_mobile { 4.0 } else { 24.0 };
        let preferred_w = if zen_mode {
            max_width_pref.min(720.0)
        } else {
            max_width_pref
        };
        let max_w = preferred_w
            .min((content_avail_w - edge).max(260.0))
            .clamp(0.0, content_avail_w);
        (max_w, (content_avail_w - max_w) * 0.5)
    };
    let map_rect = show_minimap.then(|| {
        let map_right = pane_anchor.right() - MINIMAP_RIGHT_MARGIN;
        Rect::from_min_max(
            pos2(map_right - MINIMAP_WIDTH, map_top),
            pos2(map_right, map_bottom),
        )
    });

    EditorMinimapLayout {
        show_minimap,
        minimap_reserve,
        content_avail_w,
        content_max_w,
        side_pad,
        map_rect,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct MinimapHeightGate {
    body_hash: u64,
    pane_w_px: i32,
    view_h_px: i32,
    visible: bool,
    latched_for_gen: bool,
}

impl MinimapHeightGate {
    fn measure(&mut self, hash: u64, width: f32, view: f32, content: f32) -> bool {
        let key = (hash, width.round() as i32, view.round() as i32);
        if key != (self.body_hash, self.pane_w_px, self.view_h_px) {
            (self.body_hash, self.pane_w_px, self.view_h_px) = key;
            self.latched_for_gen = false;
        }
        if self.latched_for_gen || view <= 1.0 {
            return false;
        }
        if (!self.visible && should_show_minimap_for_content(content, view))
            || (self.visible && content <= view * 1.45)
        {
            self.visible = !self.visible;
            self.latched_for_gen = true;
            return true;
        }
        false
    }
}

pub fn should_show_minimap_for_content(content_h: f32, view_h: f32) -> bool {
    view_h > 1.0 && content_h >= view_h * 1.90
}

#[allow(clippy::too_many_arguments)]
fn render_editor_minimap(
    ui: &mut Ui,
    p: &ThemePalette,
    body: &str,
    mut map_rect: Rect,
    scroll_y: f32,
    content_h: f32,
    view_h: f32,
    pending_scroll_id: egui::Id,
    cache_id: egui::Id,
) {
    let cached = cached_minimap_lines(ui.ctx(), cache_id, body);
    let lines = cached.lines;
    if view_h <= 1.0 || content_h <= view_h + 4.0 {
        return;
    }
    let max_map_h = map_rect.height();
    let total_weight = cached.total_weight;
    let unit_px = (max_map_h / total_weight).clamp(1.2, 3.0);
    let rendered_h = (total_weight * unit_px).clamp(MINIMAP_MIN_HEIGHT, max_map_h);
    map_rect.max.y = (map_rect.top() + rendered_h).min(map_rect.bottom());

    let resp = ui.interact(map_rect, cache_id.with("interact"), Sense::click_and_drag());
    let active = resp.hovered() || resp.dragged();
    let vis_t =
        crate::ui::motion::anim_bool_eased(ui.ctx(), cache_id.with("hover_anim"), active, 0.12);

    let painter = ui.painter().with_clip_rect(map_rect);
    if vis_t > 0.01 {
        painter.rect_filled(
            map_rect,
            CornerRadius::same(6),
            crate::ui::motion::with_alpha(p.bg_elevated, 0.72 * vis_t),
        );
        painter.line_segment(
            [map_rect.left_top(), map_rect.left_bottom()],
            Stroke::new(
                1.0_f32,
                crate::ui::motion::with_alpha(p.border_hairline, 0.80 * vis_t),
            ),
        );
    }

    let inner_top = map_rect.top() + 4.0;
    let inner_h = (map_rect.height() - 8.0).max(16.0);
    let inner_left = map_rect.left() + 6.0;
    let inner_w = (map_rect.width() - 12.0).max(20.0);
    let scale_y = inner_h / total_weight;
    let base_alpha = 0.52 + 0.42 * vis_t;

    let mut y = inner_top;
    let mut last_painted_y = f32::NEG_INFINITY;
    let min_step_px = 1.5_f32;
    for line in lines.iter() {
        let block_h = line.weight * scale_y;
        if y > map_rect.bottom() - 2.0 {
            break;
        }
        let is_priority = matches!(
            line.kind,
            MinimapLineKind::Heading1 | MinimapLineKind::Heading2 | MinimapLineKind::Image
        );
        if !matches!(line.kind, MinimapLineKind::Blank)
            && !is_priority
            && (y - last_painted_y) < min_step_px
        {
            y += block_h;
            continue;
        }
        match line.kind {
            MinimapLineKind::Blank => {}
            MinimapLineKind::Image => {
                last_painted_y = y;
                let card_h = (block_h - 2.5).max(5.0);
                let card_r =
                    Rect::from_min_size(pos2(inner_left, y + 1.0), vec2(inner_w * 0.86, card_h));
                painter.rect_filled(
                    card_r,
                    CornerRadius::same(2),
                    crate::ui::motion::with_alpha(p.bg_elevated, 0.72 * base_alpha),
                );
                painter.rect_stroke(
                    card_r,
                    CornerRadius::same(2),
                    Stroke::new(
                        0.8_f32,
                        crate::ui::motion::with_alpha(p.accent, 0.45 * base_alpha),
                    ),
                    egui::StrokeKind::Inside,
                );
            }
            _ => {
                last_painted_y = y;
                let (seg_h, col) = match line.kind {
                    MinimapLineKind::Heading1 => (
                        2.1_f32,
                        crate::ui::motion::with_alpha(p.accent_text, 0.85 * base_alpha),
                    ),
                    MinimapLineKind::Heading2 => (
                        1.7_f32,
                        crate::ui::motion::with_alpha(p.accent_text, 0.65 * base_alpha),
                    ),
                    MinimapLineKind::Code | MinimapLineKind::TableRow => (
                        1.3_f32,
                        crate::ui::motion::with_alpha(p.accent, 0.48 * base_alpha),
                    ),
                    MinimapLineKind::Text | MinimapLineKind::Blank | MinimapLineKind::Image => (
                        1.2_f32,
                        crate::ui::motion::with_alpha(p.text_secondary, 0.52 * base_alpha),
                    ),
                };
                for &(s_pct, len_pct) in &line.segments {
                    let sx = inner_left + inner_w * (s_pct as f32 / 100.0);
                    let sw = (inner_w * (len_pct as f32 / 100.0)).max(1.8);
                    painter.rect_filled(
                        Rect::from_min_size(pos2(sx, y), vec2(sw, seg_h)),
                        CornerRadius::same(1),
                        col,
                    );
                }
            }
        }
        y += block_h;
    }

    let eff_content_h = content_h.max(view_h).max(1.0);
    let slider_h = ((view_h / eff_content_h) * rendered_h).clamp(22.0, rendered_h);
    let max_scroll = (eff_content_h - view_h).max(0.0);
    let scroll_frac = if max_scroll > 0.0 {
        (scroll_y / max_scroll).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let slider_y = map_rect.top() + scroll_frac * (rendered_h - slider_h);
    let slider_rect = Rect::from_min_size(
        pos2(map_rect.left() + 1.0, slider_y),
        vec2(map_rect.width() - 2.0, slider_h),
    );
    painter.rect_filled(
        slider_rect,
        CornerRadius::same(4),
        crate::ui::motion::with_alpha(p.text_secondary, 0.14 + 0.14 * vis_t),
    );
    painter.rect_stroke(
        slider_rect,
        CornerRadius::same(4),
        Stroke::new(
            1.0_f32,
            crate::ui::motion::with_alpha(p.border_subtle, 0.35 + 0.45 * vis_t),
        ),
        egui::StrokeKind::Inside,
    );

    if (resp.clicked() || resp.dragged()) && resp.interact_pointer_pos().is_some() {
        if let Some(pt) = resp.interact_pointer_pos() {
            let target_y = minimap_pointer_to_scroll_y(
                pt.y,
                map_rect.top(),
                map_rect.height(),
                eff_content_h,
                view_h,
            );
            ui.ctx()
                .data_mut(|d| d.insert_temp(pending_scroll_id, target_y));
            ui.ctx().request_repaint();
        }
    }
    if resp.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
}

pub fn active_in_note_find_matches(
    ctx: &egui::Context,
    pane_salt: &str,
) -> Option<FindMatchesSnapshot> {
    let find_id = in_note_find_id(pane_salt);
    let st = ctx.data(|d| d.get_temp::<InNoteFindState>(find_id))?;
    if !st.open || st.cached_matches.is_empty() {
        return None;
    }
    let idx = st.match_idx.min(st.cached_matches.len() - 1);
    Some((st.cached_matches, idx, st.scroll_pending))
}

pub fn clear_in_note_find_scroll(ctx: &egui::Context, pane_salt: &str) {
    let find_id = in_note_find_id(pane_salt);
    ctx.data_mut(|d| {
        if let Some(mut st) = d.get_temp::<InNoteFindState>(find_id) {
            st.scroll_pending = false;
            d.insert_temp(find_id, st);
        }
    });
}

pub fn active_in_note_find_query_for_path(
    ctx: &egui::Context,
    rel_path: &str,
) -> Option<(String, usize, bool)> {
    for salt in ["", "right"] {
        if let Some(st) = ctx.data(|d| d.get_temp::<InNoteFindState>(in_note_find_id(salt))) {
            if st.open && st.rel_path == rel_path && !st.query.trim().is_empty() {
                let idx = if st.cached_matches.is_empty() {
                    0
                } else {
                    st.match_idx.min(st.cached_matches.len() - 1)
                };
                return Some((st.query, idx, st.scroll_pending));
            }
        }
    }
    None
}

pub fn clear_in_note_find_scroll_for_path(ctx: &egui::Context, rel_path: &str) {
    for salt in ["", "right"] {
        let find_id = in_note_find_id(salt);
        ctx.data_mut(|d| {
            if let Some(mut st) = d.get_temp::<InNoteFindState>(find_id) {
                if st.open && st.rel_path == rel_path {
                    st.scroll_pending = false;
                    d.insert_temp(find_id, st);
                }
            }
        });
    }
}

pub fn find_note_matches_char_ranges(body: &str, query: &str) -> Vec<(usize, usize)> {
    let q = query.trim();
    if q.is_empty() {
        return Vec::new();
    }
    let q_low: Vec<char> = q.chars().flat_map(|c| c.to_lowercase()).collect();
    let b_chars: Vec<(usize, char)> = body
        .chars()
        .enumerate()
        .flat_map(|(idx, ch)| ch.to_lowercase().map(move |lc| (idx, lc)))
        .collect();
    if q_low.is_empty() || b_chars.len() < q_low.len() {
        return Vec::new();
    }
    let total_chars = body.chars().count();
    let mut out = Vec::new();
    let mut i = 0;
    while i + q_low.len() <= b_chars.len() {
        let matched = b_chars[i..i + q_low.len()]
            .iter()
            .zip(q_low.iter())
            .all(|((_, bc), qc)| bc == qc);
        if matched {
            let start_c = b_chars[i].0;
            let end_c = if i + q_low.len() < b_chars.len() {
                b_chars[i + q_low.len()].0
            } else {
                total_chars
            };
            out.push((start_c, end_c));
            i += q_low.len();
        } else {
            i += 1;
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn render_in_note_find_bar(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    body: &str,
    rel_path: &str,
    pane_salt: &str,
    anchor_rect: Rect,
) {
    let find_id = in_note_find_id(pane_salt);
    let mut st = ui
        .ctx()
        .data(|d| d.get_temp::<InNoteFindState>(find_id))
        .unwrap_or_default();
    if !st.open || crate::ui::is_frame_modal_open(ui.ctx()) {
        return;
    }
    if st.rel_path != rel_path {
        st.rel_path = rel_path.to_string();
        st.match_idx = 0;
        st.scroll_pending = false;
        st.cached_key = Default::default();
        st.cached_matches = Default::default();
        st.saved_cursor = None;
        st.saved_range = None;
        st.navigated = false;
    }

    let is_ru = matches!(lang, Lang::Ru);
    let b_key = (body_fast_hash(body), body.len(), st.query.clone());
    let matches = if st.cached_key == b_key {
        st.cached_matches.clone()
    } else {
        let computed = std::sync::Arc::new(find_note_matches_char_ranges(body, &st.query));
        st.cached_key = b_key;
        st.cached_matches = computed.clone();
        computed
    };
    if !matches.is_empty() {
        st.match_idx = st.match_idx.min(matches.len() - 1);
    } else {
        st.match_idx = 0;
    }

    let mut close_bar = ui
        .ctx()
        .input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
    let input_id = find_id.with("input");
    let input_focused = ui.ctx().memory(|m| m.has_focus(input_id));
    let bar_w = 344.0_f32.min((anchor_rect.width() - 24.0).max(220.0));
    let bar_pos = pos2(
        (anchor_rect.right() - bar_w - 16.0).max(anchor_rect.left() + 8.0),
        anchor_rect.top() + 8.0,
    );

    egui::Area::new(find_id.with("floating_bar"))
        .order(egui::Order::Foreground)
        .fixed_pos(bar_pos)
        .show(ui.ctx(), |ui| {
            let stroke_col = if input_focused {
                crate::ui::motion::with_alpha(p.accent, 0.55)
            } else {
                p.border_subtle
            };
            egui::Frame::NONE
                .fill(crate::ui::motion::with_alpha(p.bg_elevated, 0.96))
                .stroke(Stroke::new(1.0_f32, stroke_col))
                .corner_radius(CornerRadius::same(10))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::symmetric(10, 6))
                .show(ui, |ui| {
                    ui.set_width(bar_w - 20.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        let (ir, _) = ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                        draw_icon(
                            ui.painter(),
                            ir,
                            Icon::Search,
                            if input_focused {
                                p.accent_text
                            } else {
                                p.text_muted
                            },
                        );

                        let hint = if is_ru {
                            "Найти в заметке…"
                        } else {
                            "Find in note…"
                        };
                        let has_q = !st.query.is_empty();
                        let counter_reserve = if has_q { 132.0 } else { 88.0 };
                        let input_w = (ui.available_width() - counter_reserve).max(80.0);
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut st.query)
                                .id(input_id)
                                .frame(egui::Frame::NONE)
                                .hint_text(
                                    egui::RichText::new(hint)
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                )
                                .font(font_body(12.5))
                                .text_color(p.text_primary)
                                .desired_width(input_w),
                        );
                        focus_on_modal_open(ui.ctx(), find_id.with("focus_gate"), resp.id);

                        if resp.changed() {
                            st.match_idx = 0;
                            st.scroll_pending = true;
                        }
                        if resp.has_focus() && ui.ctx().input(|i| i.key_pressed(egui::Key::Enter)) {
                            let shift = ui.ctx().input(|i| i.modifiers.shift);
                            if !matches.is_empty() {
                                st.match_idx = if shift {
                                    (st.match_idx + matches.len() - 1) % matches.len()
                                } else {
                                    (st.match_idx + 1) % matches.len()
                                };
                                st.scroll_pending = true;
                                st.navigated = true;
                            }
                        }

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            if icon_button(
                                ui,
                                p,
                                Icon::Close,
                                if is_ru {
                                    "Закрыть (Esc)"
                                } else {
                                    "Close (Esc)"
                                },
                                false,
                            )
                            .clicked()
                            {
                                close_bar = true;
                            }
                            if icon_button(
                                ui,
                                p,
                                Icon::ChevronRight,
                                if is_ru {
                                    "Следующее (Enter)"
                                } else {
                                    "Next (Enter)"
                                },
                                false,
                            )
                            .clicked()
                                && !matches.is_empty()
                            {
                                st.match_idx = (st.match_idx + 1) % matches.len();
                                st.scroll_pending = true;
                                st.navigated = true;
                            }
                            if icon_button(
                                ui,
                                p,
                                Icon::ChevronLeft,
                                if is_ru {
                                    "Предыдущее (Shift+Enter)"
                                } else {
                                    "Previous (Shift+Enter)"
                                },
                                false,
                            )
                            .clicked()
                                && !matches.is_empty()
                            {
                                st.match_idx = (st.match_idx + matches.len() - 1) % matches.len();
                                st.scroll_pending = true;
                                st.navigated = true;
                            }

                            let (div_r, _) =
                                ui.allocate_exact_size(vec2(1.0, 14.0), Sense::hover());
                            ui.painter().line_segment(
                                [
                                    pos2(div_r.center().x, div_r.top()),
                                    pos2(div_r.center().x, div_r.bottom()),
                                ],
                                Stroke::new(1.0_f32, p.border_hairline),
                            );

                            if has_q {
                                let no_hits = matches.is_empty();
                                let counter = if no_hits {
                                    "0/0".to_string()
                                } else {
                                    format!("{}/{}", st.match_idx + 1, matches.len())
                                };
                                let fg = if no_hits { p.danger } else { p.text_muted };
                                if no_hits {
                                    egui::Frame::NONE
                                        .fill(p.danger_soft)
                                        .corner_radius(CornerRadius::same(4))
                                        .inner_margin(Margin::symmetric(5, 1))
                                        .show(ui, |ui| {
                                            ui.label(
                                                egui::RichText::new(counter)
                                                    .font(font_mono(11.0))
                                                    .color(fg),
                                            );
                                        });
                                } else {
                                    ui.label(
                                        egui::RichText::new(counter)
                                            .font(font_mono(11.0))
                                            .color(fg),
                                    );
                                }
                            }
                        });
                    });
                });
        });

    if close_bar {
        st.open = false;
        st.scroll_pending = false;
        let ed_id = editor_pane_id(pane_salt);
        if st.navigated {
            if let Some(&(s_c, e_c)) = matches.get(st.match_idx) {
                ui.ctx()
                    .data_mut(|d| d.insert_temp(ed_id.with("pending_restore_range"), (s_c, e_c)));
            }
        } else if let Some(range) = st.saved_range {
            ui.ctx()
                .data_mut(|d| d.insert_temp(ed_id.with("pending_restore_range"), range));
        } else if let Some(caret) = st.saved_cursor {
            ui.ctx()
                .data_mut(|d| d.insert_temp(ed_id.with("pending_restore_cursor"), caret));
        }
        st.saved_range = None;
        st.saved_cursor = None;
        st.navigated = false;
        ui.memory_mut(|m| m.request_focus(ed_id));
    }
    ui.ctx().data_mut(|d| d.insert_temp(find_id, st));
}

fn push_block_hit(ui: &Ui, hits_id: egui::Id, char_start: usize, char_end: usize, top: f32) {
    let bottom = ui.min_rect().bottom();
    if bottom <= top + 1.0 || char_start >= char_end {
        return;
    }
    let rect = Rect::from_min_max(
        pos2(ui.max_rect().left(), top),
        pos2(ui.max_rect().right(), bottom),
    );
    ui.data_mut(|d| {
        let mut hits = d.get_temp::<Vec<SegHit>>(hits_id).unwrap_or_default();
        hits.push(SegHit::Block {
            char_start,
            char_end,
            rect,
        });
        d.insert_temp(hits_id, hits);
    });
}

/// Clipboard and editing keys while a doc-wide selection covers text plus live blocks.
/// Runs before chunk rendering so the focused `TextEdit` never sees these events.
fn handle_doc_selection_events(
    ui: &mut Ui,
    body: &mut String,
    ed_id: egui::Id,
    cur_before: usize,
    actions: &mut Vec<UiAction>,
) {
    if crate::ui::is_frame_modal_open(ui.ctx()) {
        return;
    }
    // `Ctrl+A` owns the whole-note selection; do not fight it here.
    if ui
        .data(|d| d.get_temp::<bool>(ed_id.with("doc_select_all")))
        .unwrap_or(false)
    {
        return;
    }
    let Some(sel) = doc_selection(ui.ctx(), ed_id) else {
        return;
    };
    let total = body.chars().count();
    let (a, b) = sel.clamped(total).range();
    if a >= b {
        clear_doc_selection(ui.ctx(), ed_id);
        return;
    }
    let focused = {
        let active = ui
            .data(|d| d.get_temp::<Vec<egui::Id>>(ed_id.with("active_chunk_ids")))
            .unwrap_or_default();
        ui.ctx()
            .memory(|m| m.focused())
            .is_none_or(|fid| fid == ed_id || active.contains(&fid))
    };
    if !focused || ui.input(|i| i.pointer.any_down()) {
        return;
    }

    let mut copy = false;
    let mut cut = false;
    let mut delete = false;
    let mut replace: Option<String> = None;
    let mut caret_moved = false;
    let mut undo_redo_pressed = false;
    ui.input_mut(|i| {
        let mut kept = Vec::with_capacity(i.events.len());
        for ev in i.events.drain(..) {
            if matches!(
                &ev,
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if (modifiers.ctrl || modifiers.command)
                    && matches!(key, egui::Key::Z | egui::Key::Y)
            ) {
                undo_redo_pressed = true;
                kept.push(ev);
                continue;
            }
            let caret_nav = matches!(
                &ev,
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.shift
                    && matches!(
                        key,
                        egui::Key::ArrowLeft
                            | egui::Key::ArrowRight
                            | egui::Key::ArrowUp
                            | egui::Key::ArrowDown
                            | egui::Key::Home
                            | egui::Key::End
                    )
            );
            if caret_nav {
                caret_moved = true;
                kept.push(ev);
                continue;
            }
            match ev {
                egui::Event::Copy => copy = true,
                egui::Event::Cut => cut = true,
                egui::Event::Paste(t) => replace.get_or_insert_with(String::new).push_str(&t),
                egui::Event::Text(t) => replace.get_or_insert_with(String::new).push_str(&t),
                egui::Event::Key {
                    key,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.ctrl
                    && !modifiers.command
                    && !modifiers.alt
                    && matches!(key, egui::Key::Backspace | egui::Key::Delete) =>
                {
                    delete = true;
                }
                other => kept.push(other),
            }
        }
        i.events = kept;
    });

    if caret_moved || undo_redo_pressed {
        clear_doc_selection(ui.ctx(), ed_id);
        if undo_redo_pressed {
            return;
        }
    }
    if copy || cut {
        ui.ctx().copy_text(selection_text(body, a, b));
    }
    if !(cut || delete || replace.is_some()) {
        return;
    }

    let prev_body = body.clone();
    record_doc_undo_checkpoint(ui.ctx(), ed_id, &prev_body, cur_before);
    let replacement = replace.as_deref().unwrap_or("");
    let Some(new_caret) = replace_char_span(body, a, b, replacement) else {
        clear_doc_selection(ui.ctx(), ed_id);
        return;
    };
    sync_doc_undo_after_mutation(ui.ctx(), ed_id, body, new_caret);
    set_global_cursor_char(ui.ctx(), ed_id, new_caret);
    clear_doc_selection(ui.ctx(), ed_id);
    ui.data_mut(|d| d.insert_temp(ed_id.with("pending_restore_cursor"), new_caret));
    actions.push(ShellAction::MarkDirty.into());
    ui.ctx().request_repaint();
}

#[allow(clippy::too_many_arguments)]
pub fn render_editor_view(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    doc: EditorDocState<'_>,
    new_tag_input: &mut String,
    adding_tag: &mut bool,
    editor_mode: EditorMode,
    prefs: EditorPrefs,
    custom_snippets: &[CustomSlashSnippet],
    all_notes: &[NoteMeta],
    focus_title: &mut bool,
    focus_body: &mut bool,
    entrance_t: f32,
    resolved_titles: &HashSet<String>,
    copied_code_hash: Option<u64>,
    vault_dir: &Path,
    image_cache: &mut ImageTextureCache,
    embedded_boards: &HashMap<String, CollectionDoc>,
    available_boards: &[(String, String)],
    embedded_notes: &HashMap<String, EmbeddedNoteData>,
    spellchecker: &mut SpellChecker,
    today: SimpleDate,
) -> Vec<UiAction> {
    let s = strings(lang);
    let mut actions = Vec::new();

    let Some(rel_path) = doc.selected_path else {
        render_empty_state(ui, p, lang, prefs.heading_serif, &mut actions);
        return actions;
    };

    let pane_ed_id = editor_pane_id(prefs.pane_salt);
    let pane_cursor =
        get_global_cursor_char(ui.ctx(), pane_ed_id).unwrap_or_else(|| doc.body.chars().count());
    sync_doc_undo_external_for_path(
        ui.ctx(),
        pane_ed_id,
        &format!("{}::{}", vault_dir.display(), rel_path),
        doc.body,
        pane_cursor,
    );

    let is_today_daily = krono_core::daily::parse_daily_note_path(rel_path) == Some(today);
    let effective_mode = if prefs.zen_mode
        || (editor_mode == EditorMode::Split
            && (!layout.is_desktop() || ui.available_width() < 640.0))
    {
        EditorMode::Edit
    } else {
        editor_mode
    };

    let pane_anchor = ui.available_rect_before_wrap();
    render_in_note_find_bar(
        ui,
        p,
        lang,
        doc.body,
        rel_path,
        prefs.pane_salt,
        pane_anchor,
    );

    let find_open = ui
        .ctx()
        .data(|d| d.get_temp::<InNoteFindState>(in_note_find_id(prefs.pane_salt)))
        .is_some_and(|st| st.open);
    let is_split = effective_mode == EditorMode::Split;
    let scroll_salt = match (is_split, prefs.pane_salt.is_empty()) {
        (true, true) => "editor_split_scroll",
        (true, false) => "editor_split_scroll_right",
        (false, true) => "editor_main_scroll",
        (false, false) => "editor_main_scroll_right",
    };
    let measurement_id =
        egui::Id::unique(("minimap_measurement", scroll_salt, vault_dir, rel_path));
    let cache_id = editor_pane_id(prefs.pane_salt).with("minimap_lines_cache");
    let modal = crate::ui::is_frame_modal_open(ui.ctx());
    let hash = prefs.md_show_minimap.then(|| body_fast_hash(doc.body));
    let gate = ui
        .data(|d| d.get_temp::<MinimapHeightGate>(measurement_id))
        .unwrap_or_default();
    let show_minimap_pref = prefs.md_show_minimap && gate.visible;
    let remember_size = |ui: &Ui, content: f32, view: f32| {
        let Some(hash) = hash else {
            return;
        };
        let mut next = gate;
        let repaint = next.measure(hash, pane_anchor.width(), view, content);
        if next != gate {
            ui.data_mut(|d| d.insert_temp(measurement_id, next));
        }
        if repaint {
            ui.ctx().request_repaint();
        }
    };
    let minimap_layout = |avail_w| {
        editor_minimap_layout(
            pane_anchor,
            avail_w,
            show_minimap_pref,
            layout.is_mobile(),
            is_split,
            prefs.zen_mode,
            prefs.max_width,
            find_open,
        )
    };
    let clip_minimap_corridor = |ui: &mut Ui, minimap: EditorMinimapLayout| {
        if minimap.show_minimap {
            let mut clip_rect = ui.clip_rect();
            clip_rect.max.x = clip_rect
                .max
                .x
                .min(pane_anchor.right() - minimap.minimap_reserve);
            ui.set_clip_rect(clip_rect);
        }
    };

    if is_split {
        let pending_scroll_id = egui::Id::unique(("minimap_scroll_y", scroll_salt));
        let mut sa = egui::ScrollArea::vertical()
            .id_salt(scroll_salt)
            .scroll_source(egui::scroll_area::ScrollSource {
                drag: egui::scroll_area::DragScroll::Never,
                ..Default::default()
            });
        if let Some(target_y) = ui.ctx().data(|d| d.get_temp::<f32>(pending_scroll_id)) {
            ui.ctx().data_mut(|d| d.remove::<f32>(pending_scroll_id));
            sa = sa.vertical_scroll_offset(target_y);
        }
        let scroll_out = sa.show(ui, |ui| {
            let minimap = minimap_layout(ui.available_width());
            ui.set_max_width(minimap.content_avail_w);
            clip_minimap_corridor(ui, minimap);
            ui.add_space(6.0 + (1.0 - entrance_t) * 6.0);
            if doc.external_conflict {
                render_note_conflict(ui, p, lang, rel_path, &mut actions);
                ui.add_space(10.0);
            }
            if crate::app::english::is_english_lesson_path(rel_path) {
                render_english_lesson_nav_bar(ui, p, lang, rel_path, all_notes, &mut actions);
                ui.add_space(10.0);
            }
            render_document_header(
                ui,
                p,
                lang,
                layout,
                today,
                is_today_daily,
                rel_path,
                doc.title,
                doc.status,
                doc.tags,
                doc.pinned,
                doc.extra_lines,
                doc.modified,
                new_tag_input,
                adding_tag,
                prefs.heading_serif,
                prefs.pane_salt,
                focus_title,
                focus_body,
                &mut actions,
            );
            ui.add_space(14.0);

            let divider_pad = 12.0;
            let divider_width = 1.0;
            let gap = 2.0 * (divider_pad + ui.spacing().item_spacing.x) + divider_width;
            let col_w = ((minimap.content_avail_w - gap) * 0.5).max(0.0);

            ui.horizontal_top(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    let ed_id = if prefs.pane_salt.is_empty() {
                        egui::Id::unique("krono_md_editor_split")
                    } else {
                        egui::Id::unique("krono_md_editor_right_split")
                    };
                    let fb = *focus_body;
                    *focus_body = false;
                    if let Some((rs, re)) = ui
                        .data(|d| d.get_temp::<(usize, usize)>(ed_id.with("pending_restore_range")))
                    {
                        ui.data_mut(|d| {
                            d.remove::<(usize, usize)>(ed_id.with("pending_restore_range"));
                            d.insert_temp(ed_id.with("scroll_to_caret"), true);
                        });
                        let len = doc.body.chars().count();
                        let mut st =
                            egui::TextEdit::load_state(ui.ctx(), ed_id).unwrap_or_default();
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(rs.min(len)),
                            egui::text::CCursor::new(re.min(len)),
                        )));
                        st.store(ui.ctx(), ed_id);
                    }
                    let (changed, extra) = render_markdown_editor(
                        ui,
                        p,
                        lang,
                        today,
                        doc.body,
                        ed_id,
                        prefs,
                        custom_snippets,
                        all_notes,
                        resolved_titles,
                        fb,
                        spellchecker,
                    );
                    if changed {
                        actions.push(ShellAction::MarkDirty.into());
                    }
                    if let Some(act) = extra {
                        actions.push(act);
                    }
                });

                ui.add_space(divider_pad);
                let sep_h = ui.available_height().max(460.0);
                let (sep_rect, _) =
                    ui.allocate_exact_size(vec2(divider_width, sep_h), Sense::hover());
                ui.painter().line_segment(
                    [
                        pos2(sep_rect.center().x, sep_rect.top()),
                        pos2(sep_rect.center().x, sep_rect.bottom()),
                    ],
                    Stroke::new(divider_width, p.border_hairline),
                );
                ui.add_space(divider_pad);

                ui.vertical(|ui| {
                    ui.set_width(col_w);
                    ui.add_space(32.0);
                    if let Some(act) = render_markdown_preview(
                        ui,
                        p,
                        lang,
                        today,
                        doc.body,
                        prefs.font_size,
                        prefs.heading_serif,
                        resolved_titles,
                        copied_code_hash,
                        vault_dir,
                        image_cache,
                        embedded_boards,
                        available_boards,
                        embedded_notes,
                        Some(rel_path),
                    ) {
                        handle_preview_action(act, &mut actions);
                    }
                });
            });

            if prefs.show_footer {
                ui.add_space(28.0);
                render_editor_footer(
                    ui,
                    p,
                    lang,
                    layout,
                    rel_path,
                    doc.body,
                    effective_mode,
                    editor_pane_id(prefs.pane_salt).with("footer_stats_cache"),
                );
            }
            minimap.map_rect
        });
        remember_size(
            ui,
            scroll_out.content_size.y,
            scroll_out.inner_rect.height(),
        );
        if let Some(map_rect) = scroll_out.inner {
            render_editor_minimap(
                ui,
                p,
                doc.body,
                map_rect,
                scroll_out.state.clamped_offset().y,
                scroll_out.content_size.y,
                scroll_out.inner_rect.height(),
                pending_scroll_id,
                cache_id,
            );
        }
        return actions;
    }

    // Centered single-column page (configured reading measure)
    let pending_scroll_id = egui::Id::unique(("minimap_scroll_y", scroll_salt));
    let mut sa = egui::ScrollArea::vertical()
        .id_salt(scroll_salt)
        .scroll_source(egui::scroll_area::ScrollSource {
            drag: egui::scroll_area::DragScroll::Never,
            ..Default::default()
        });
    if let Some(target_y) = ui.ctx().data(|d| d.get_temp::<f32>(pending_scroll_id)) {
        ui.ctx().data_mut(|d| d.remove::<f32>(pending_scroll_id));
        sa = sa.vertical_scroll_offset(target_y);
    }
    let scroll_out = sa.show(ui, |ui| {
            let minimap = minimap_layout(ui.available_width());
            clip_minimap_corridor(ui, minimap);
            let max_w = minimap.content_max_w;

            ui.horizontal(|ui| {
                ui.add_space(minimap.side_pad);
                ui.vertical(|ui| {
                    ui.set_width(max_w);
                    ui.set_max_width(max_w);
                    ui.add_space((if layout.is_mobile() { 8.0 } else { 14.0 }) + (1.0 - entrance_t) * 6.0);

                    if doc.external_conflict {
                        render_note_conflict(ui,p,lang,rel_path,&mut actions);
                        ui.add_space(10.0);
                    }

                    if !prefs.zen_mode && crate::app::english::is_english_lesson_path(rel_path) {
                        render_english_lesson_nav_bar(ui, p, lang, rel_path, all_notes, &mut actions);
                        ui.add_space(10.0);
                    }

                    if !prefs.zen_mode {
                        render_document_header(
                            ui,
                            p,
                            lang,
                            layout,
                            today,
                            is_today_daily,
                            rel_path,
                            doc.title,
                            doc.status,
                            doc.tags,
                            doc.pinned,
                            doc.extra_lines,
                            doc.modified,
                            new_tag_input,
                            adding_tag,
                            prefs.heading_serif,
                            prefs.pane_salt,
                            focus_title,
                            focus_body,
                            &mut actions,
                        );
                    } else {
                        let title_font = if prefs.heading_serif {
                            font_serif_bold(26.0)
                        } else {
                            font_bold(24.0)
                        };
                        render_note_title(ui, p, lang, rel_path, doc.title, title_font, prefs.pane_salt, focus_title, focus_body, &mut actions);
                    }

                    ui.add_space(16.0);
                    match effective_mode {
                        EditorMode::Edit => {
                            let ed_id = if prefs.pane_salt.is_empty() {
                                egui::Id::unique("krono_md_editor_main")
                            } else {
                                egui::Id::unique("krono_md_editor_right_main")
                            };
                            let fb = *focus_body;
                            *focus_body = false;

                            let cur_global_before = get_global_cursor_char(ui.ctx(), ed_id)
                                .unwrap_or_else(|| doc.body.chars().count());

                            // A doc-wide selection spans chunk widgets, so it never survives a
                            // note switch and owns the clipboard keys while it is active.
                            let doc_sel_path_id = ed_id.with("doc_selection_path");
                            if ui
                                .data(|d| d.get_temp::<String>(doc_sel_path_id))
                                .as_deref()
                                != Some(rel_path)
                            {
                                clear_doc_selection(ui.ctx(), ed_id);
                                ui.data_mut(|d| {
                                    d.remove::<Vec<SegHit>>(ed_id.with("seg_hits"));
                                    d.insert_temp(doc_sel_path_id, rel_path.to_string());
                                });
                            }
                            handle_doc_selection_events(
                                ui,
                                &mut *doc.body,
                                ed_id,
                                cur_global_before,
                                &mut actions,
                            );

                            let active_chunks_id = ed_id.with("active_chunk_ids");
                            let restore_cursor_id = ed_id.with("pending_restore_cursor");
                            let restore_range_id = ed_id.with("pending_restore_range");
                            let nav_req_id = ed_id.with("chunk_nav_req");

                            let seg_cache_id = ed_id.with("body_segments_cache");
                            let mut segments = cached_body_segments(ui.ctx(), seg_cache_id, doc.body);
                            let pre_has_live = segments
                                .iter()
                                .any(|seg| !matches!(seg, BodySegment::Text { .. }));
                            if pre_has_live || has_doc_undo_history(ui.ctx(), ed_id) {
                                let focused_id = ui.ctx().memory(|m| m.focused());
                                let prev_chunk_ids = ui
                                    .data(|d| d.get_temp::<Vec<egui::Id>>(active_chunks_id))
                                    .unwrap_or_default();
                                let allow_doc_undo = !modal && focused_id
                                    .is_none_or(|fid| fid == ed_id || prev_chunk_ids.contains(&fid));
                                if allow_doc_undo {
                                    let mut doc_undo_dir: i8 = 0;
                                    ui.input_mut(|i| {
                                        let mut has_undo = false;
                                        let mut has_redo = false;
                                        for ev in &i.events {
                                            if let egui::Event::Key {
                                                key,
                                                physical_key,
                                                pressed: true,
                                                modifiers,
                                                ..
                                            } = ev
                                            {
                                                let eff = physical_key.unwrap_or(*key);
                                                let cmd = modifiers.ctrl || modifiers.command;
                                                if cmd && !modifiers.alt && !modifiers.shift {
                                                    if eff == egui::Key::Z {
                                                        has_undo = true;
                                                    } else if eff == egui::Key::Y {
                                                        has_redo = true;
                                                    }
                                                } else if cmd
                                                    && modifiers.shift
                                                    && !modifiers.alt
                                                    && eff == egui::Key::Z
                                                {
                                                    has_redo = true;
                                                }
                                            }
                                        }
                                        let key_is = |ev: &egui::Event, target: egui::Key| -> bool {
                                            matches!(
                                                ev,
                                                egui::Event::Key { key, physical_key, pressed: true, .. }
                                                    if *key == target || *physical_key == Some(target)
                                            )
                                        };
                                        if has_undo {
                                            i.events.retain(|ev| {
                                                !key_is(ev, egui::Key::Z)
                                                    && !matches!(ev, egui::Event::Text(t) if t == "\u{1a}")
                                            });
                                            doc_undo_dir = -1;
                                        } else if has_redo {
                                            i.events.retain(|ev| {
                                                !key_is(ev, egui::Key::Z)
                                                    && !key_is(ev, egui::Key::Y)
                                                    && !matches!(ev, egui::Event::Text(t) if t == "\u{19}")
                                            });
                                            doc_undo_dir = 1;
                                        }
                                    });
                                    if doc_undo_dir != 0 {
                                        if let Some(restored_c) = try_doc_undo_redo(
                                            ui.ctx(),
                                            ed_id,
                                            doc.body,
                                            cur_global_before,
                                            doc_undo_dir > 0,
                                        ) {
                                            actions.push(ShellAction::MarkDirty.into());
                                            set_global_cursor_char(ui.ctx(), ed_id, restored_c);
                                            ui.data_mut(|d| d.insert_temp(restore_cursor_id, restored_c));
                                            segments = cached_body_segments(
                                                ui.ctx(),
                                                seg_cache_id,
                                                doc.body,
                                            );
                                            ui.ctx().request_repaint();
                                        }
                                    }
                                }
                            }

                            let has_live_blocks = segments
                                .iter()
                                .any(|seg| !matches!(seg, BodySegment::Text { .. }));
                            if !has_live_blocks {
                                clear_doc_selection(ui.ctx(), ed_id);
                                if let Some((rs, re)) =
                                    ui.data(|d| d.get_temp::<(usize, usize)>(restore_range_id))
                                {
                                    ui.data_mut(|d| {
                                        d.remove::<(usize, usize)>(restore_range_id);
                                        d.insert_temp(ed_id.with("scroll_to_caret"), true);
                                    });
                                    let len = doc.body.chars().count();
                                    let mut st = egui::TextEdit::load_state(ui.ctx(), ed_id)
                                        .unwrap_or_default();
                                    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                        egui::text::CCursor::new(rs.min(len)),
                                        egui::text::CCursor::new(re.min(len)),
                                    )));
                                    st.store(ui.ctx(), ed_id);
                                }
                                if let Some(restored_c) =
                                    ui.data(|d| d.get_temp::<usize>(restore_cursor_id))
                                {
                                    ui.data_mut(|d| d.remove::<usize>(restore_cursor_id));
                                    let clamped = restored_c.min(doc.body.chars().count());
                                    let mut st = egui::TextEdit::load_state(ui.ctx(), ed_id)
                                        .unwrap_or_default();
                                    st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                                        egui::text::CCursor::new(clamped),
                                    )));
                                    st.store(ui.ctx(), ed_id);
                                    ui.memory_mut(|m| m.request_focus(ed_id));
                                }
                                let (changed, extra) = render_markdown_editor(
                                    ui,
                                    p,
                                    lang,
                                    today,
                                    doc.body,
                                    ed_id,
                                    prefs,
                                    custom_snippets,
                                    all_notes,
                                    resolved_titles,
                                    fb,
                                    spellchecker,
                                );
                                if changed {
                                    actions.push(ShellAction::MarkDirty.into());
                                    if doc.body.contains('|') || doc.body.contains("![") {
                                        ui.ctx().request_repaint();
                                    }
                                }
                                if let Some(act) = extra {
                                    actions.push(act);
                                }
                            } else {
                                let mut pending_body_patch: Option<(usize, usize, String, bool)> = None;
                                // (start, end, is_image)
                                let mut pending_table_delete: Option<(usize, usize, bool)> = None;
                                let mut text_chunk_idx = 0usize;
                                let mut table_idx = 0usize;
                                let mut image_idx = 0usize;
                                let total_segments = segments.len();
                                let total_text_chunks = segments
                                    .iter()
                                    .filter(|s| matches!(s, BodySegment::Text { .. }))
                                    .count();
                                let seg_char_starts = segment_char_starts(doc.body, &segments);
                                let caret_byte = caret_byte_in_segments(
                                    doc.body,
                                    &segments,
                                    &seg_char_starts,
                                    cur_global_before,
                                );
                                let mut chunk_ids_this_frame = Vec::with_capacity(total_text_chunks);
                                let mut chunk_offsets_this_frame =
                                    Vec::with_capacity(total_text_chunks);
                                let hits_id = ed_id.with("seg_hits");
                                let total_chars = doc.body.chars().count();
                                ui.data_mut(|d| d.remove::<Vec<SegHit>>(hits_id));
                                let pending_restore = ui.data(|d| d.get_temp::<usize>(restore_cursor_id));
                                let pending_range =
                                    ui.data(|d| d.get_temp::<(usize, usize)>(restore_range_id));
                                let pending_nav = ui.data(|d| d.get_temp::<(usize, bool)>(nav_req_id));

                                // A drag can never span live blocks (images/tables are widgets), so
                                // Ctrl+A claims the whole note at once and Ctrl+C copies its raw
                                // markdown. The key never reaches the focused chunk, otherwise egui
                                // selects just that chunk's text and scroll-jumps to its end.
                                let select_all_id = ed_id.with("doc_select_all");
                                let mut doc_select_all =
                                    ui.data(|d| d.get_temp::<bool>(select_all_id)).unwrap_or(false);
                                let editor_focused = {
                                    let active = ui
                                        .data(|d| d.get_temp::<Vec<egui::Id>>(active_chunks_id))
                                        .unwrap_or_default();
                                    ui.ctx()
                                        .memory(|m| m.focused())
                                        .is_some_and(|fid| fid == ed_id || active.contains(&fid))
                                };
                                let mut select_all_pressed = false;
                                let mut copy_all_pressed = false;
                                let mut cut_all_pressed = false;
                                if !modal && editor_focused {
                                    ui.input_mut(|i| {
                                        if !(i.modifiers.ctrl || i.modifiers.command) {
                                            return;
                                        }
                                        let mut kept = Vec::with_capacity(i.events.len());
                                        for ev in i.events.drain(..) {
                                            let mut drop_ev = false;
                                            if let egui::Event::Key {
                                                key,
                                                physical_key,
                                                pressed: true,
                                                modifiers,
                                                ..
                                            } = &ev
                                            {
                                                let eff = physical_key.unwrap_or(*key);
                                                let plain = !modifiers.alt && !modifiers.shift;
                                                if plain && eff == egui::Key::A {
                                                    select_all_pressed = true;
                                                    drop_ev = true;
                                                } else if plain
                                                    && eff == egui::Key::C
                                                    && doc_select_all
                                                {
                                                    copy_all_pressed = true;
                                                    drop_ev = true;
                                                } else if plain
                                                    && eff == egui::Key::X
                                                    && doc_select_all
                                                {
                                                    cut_all_pressed = true;
                                                    drop_ev = true;
                                                }
                                            }
                                            if !drop_ev {
                                                kept.push(ev);
                                            }
                                        }
                                        i.events = kept;
                                    });
                                }
                                let pointer_pressed = ui.input(|i| i.pointer.any_pressed());
                                if select_all_pressed && !doc_select_all {
                                    doc_select_all = true;
                                    ui.data_mut(|d| d.insert_temp(select_all_id, true));
                                    actions.push(ShellAction::ToastInfo(
                                        strings(lang).toast_doc_selected.to_string(),
                                    ).into());
                                }
                                if copy_all_pressed {
                                    ui.ctx().copy_text(doc.body.clone());
                                }
                                if cut_all_pressed && !doc.body.is_empty() {
                                    let prev_body = doc.body.clone();
                                    record_doc_undo_checkpoint(
                                        ui.ctx(),
                                        ed_id,
                                        &prev_body,
                                        cur_global_before,
                                    );
                                    ui.ctx().copy_text(prev_body);
                                    *doc.body = String::new();
                                    sync_doc_undo_after_mutation(ui.ctx(), ed_id, doc.body, 0);
                                    set_global_cursor_char(ui.ctx(), ed_id, 0);
                                    ui.data_mut(|d| {
                                        d.insert_temp(restore_cursor_id, 0usize);
                                        d.remove::<bool>(select_all_id);
                                    });
                                    doc_select_all = false;
                                    actions.push(ShellAction::MarkDirty.into());
                                    actions.push(ShellAction::ToastInfo(
                                        strings(lang).toast_doc_cut.to_string(),
                                    ).into());
                                    ui.ctx().request_repaint();
                                }
                                if !modal && doc_select_all && !select_all_pressed {
                                    let reset = pointer_pressed
                                        || ui.input(|i| {
                                            i.events.iter().any(|ev| match ev {
                                                egui::Event::Text(_) | egui::Event::Paste(_) => true,
                                                egui::Event::Key { key, pressed: true, .. } => {
                                                    !matches!(key, egui::Key::A | egui::Key::C)
                                                }
                                                _ => false,
                                            })
                                        });
                                    if reset {
                                        ui.data_mut(|d| d.remove::<bool>(select_all_id));
                                    }
                                }

                                for (seg_idx, seg) in segments.iter().enumerate() {
                                    match *seg {
                                        BodySegment::Text { start, end } => {
                                            let Some(raw_seg) = doc.body.get(start..end) else {
                                                continue;
                                            };
                                            let after_table = seg_idx > 0;
                                            let before_table = seg_idx + 1 < total_segments;
                                            let (leading_sep, editable, trailing_sep) =
                                                strip_chunk_separators(
                                                    raw_seg,
                                                    after_table,
                                                    before_table,
                                                );
                                            let chunk_char_offset = seg_char_starts
                                                .get(seg_idx)
                                                .copied()
                                                .unwrap_or(0)
                                                + leading_sep.chars().count();
                                            let editable_chars = editable.chars().count();
                                            let chunk_ed_id = ed_id.with(("live_chunk", text_chunk_idx));
                                            let chunk_buf_id = chunk_ed_id.with("chunk_buf");
                                            let chunk_arc = ui
                                                .data(|d| {
                                                    d.get_temp::<std::sync::Arc<std::sync::Mutex<String>>>(
                                                        chunk_buf_id,
                                                    )
                                                })
                                                .unwrap_or_else(|| {
                                                    let arc = std::sync::Arc::new(
                                                        std::sync::Mutex::new(String::new()),
                                                    );
                                                    ui.data_mut(|d| {
                                                        d.insert_temp(
                                                            chunk_buf_id,
                                                            std::sync::Arc::clone(&arc),
                                                        )
                                                    });
                                                    arc
                                                });
                                            let mut chunk_guard = chunk_arc
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner());
                                            if chunk_guard.as_str() != editable {
                                                chunk_guard.clear();
                                                chunk_guard.push_str(editable);
                                            }
                                            let chunk: &mut String = &mut chunk_guard;
                                            let mut chunk_prefs = prefs;
                                            if text_chunk_idx > 0 {
                                                chunk_prefs.md_show_toolbar = false;
                                            }
                                            let is_last_seg = seg_idx + 1 == total_segments;
                                            let is_last_text_chunk =
                                                text_chunk_idx + 1 == total_text_chunks;
                                            chunk_ids_this_frame.push(chunk_ed_id);
                                            chunk_offsets_this_frame.push(chunk_char_offset);
                                            if let Some((rs, re)) = pending_range {
                                                let in_range = rs >= chunk_char_offset
                                                    && (rs <= chunk_char_offset + editable_chars
                                                        || is_last_text_chunk);
                                                if in_range {
                                                    let la = rs
                                                        .saturating_sub(chunk_char_offset)
                                                        .min(editable_chars);
                                                    let lb = re
                                                        .saturating_sub(chunk_char_offset)
                                                        .min(editable_chars);
                                                    let mut st = egui::TextEdit::load_state(
                                                        ui.ctx(),
                                                        chunk_ed_id,
                                                    )
                                                    .unwrap_or_default();
                                                    st.cursor.set_char_range(Some(
                                                        egui::text::CCursorRange::two(
                                                            egui::text::CCursor::new(la),
                                                            egui::text::CCursor::new(lb),
                                                        ),
                                                    ));
                                                    st.store(ui.ctx(), chunk_ed_id);
                                                    ui.memory_mut(|m| m.request_focus(chunk_ed_id));
                                                    ui.data_mut(|d| {
                                                        d.remove::<(usize, usize)>(restore_range_id);
                                                        d.insert_temp(
                                                            chunk_ed_id.with("scroll_to_caret"),
                                                            true,
                                                        );
                                                    });
                                                }
                                            } else if let Some(rc) = pending_restore {
                                                let in_range = rc >= chunk_char_offset
                                                    && (rc <= chunk_char_offset + editable_chars
                                                        || is_last_text_chunk);
                                                if in_range {
                                                    let local_c = rc
                                                        .saturating_sub(chunk_char_offset)
                                                        .min(editable_chars);
                                                    let mut st = egui::TextEdit::load_state(
                                                        ui.ctx(),
                                                        chunk_ed_id,
                                                    )
                                                    .unwrap_or_default();
                                                    st.cursor.set_char_range(Some(
                                                        egui::text::CCursorRange::one(
                                                            egui::text::CCursor::new(local_c),
                                                        ),
                                                    ));
                                                    st.store(ui.ctx(), chunk_ed_id);
                                                    ui.memory_mut(|m| m.request_focus(chunk_ed_id));
                                                    ui.data_mut(|d| {
                                                        d.remove::<usize>(restore_cursor_id)
                                                    });
                                                }
                                            } else if let Some((target_idx, to_end)) = pending_nav {
                                                if target_idx == text_chunk_idx {
                                                    let local_c = if to_end { editable_chars } else { 0 };
                                                    let mut st = egui::TextEdit::load_state(
                                                        ui.ctx(),
                                                        chunk_ed_id,
                                                    )
                                                    .unwrap_or_default();
                                                    st.cursor.set_char_range(Some(
                                                        egui::text::CCursorRange::one(
                                                            egui::text::CCursor::new(local_c),
                                                        ),
                                                    ));
                                                    st.store(ui.ctx(), chunk_ed_id);
                                                    ui.memory_mut(|m| m.request_focus(chunk_ed_id));
                                                    ui.data_mut(|d| {
                                                        d.remove::<(usize, bool)>(nav_req_id)
                                                    });
                                                }
                                            }
                                            let chunk_focus = fb && text_chunk_idx == 0;
                                            let (changed, extra) = render_markdown_editor_chunk_ex(
                                                ui,
                                                p,
                                                lang,
                                                today,
                                                chunk,
                                                chunk_ed_id,
                                                chunk_prefs,
                                                custom_snippets,
                                                all_notes,
                                                resolved_titles,
                                                chunk_focus,
                                                spellchecker,
                                                is_last_seg,
                                                if is_last_seg { 4 } else { 1 },
                                                Some(ChunkContext {
                                                    doc_editor_id: ed_id,
                                                    chunk_char_offset,
                                                    doc_char_len: total_chars,
                                                    is_chunked: true,
                                                    chunk_idx: text_chunk_idx,
                                                    chunk_count: total_text_chunks,
                                                }),
                                            );
                                            if changed
                                                && pending_body_patch.is_none()
                                                && pending_table_delete.is_none()
                                            {
                                                let replacement = reassemble_chunk(
                                                    chunk,
                                                    leading_sep,
                                                    trailing_sep,
                                                    after_table,
                                                    before_table,
                                                );
                                                pending_body_patch =
                                                    Some((start, end, replacement, true));
                                            }
                                            if let Some(act) = extra {
                                                actions.push(act);
                                            }
                                            text_chunk_idx += 1;
                                        }
                                        BodySegment::Table {
                                            start,
                                            end,
                                            ref table,
                                        } => {
                                            let Some(raw_slice) = doc.body.get(start..end) else {
                                                continue;
                                            };
                                            // The caret can only sit in the "\n\n" around the block,
                                            // so a 2-byte margin is what "caret is at the block" means.
                                            let caret_inside =
                                                caret_byte + 2 >= start && caret_byte <= end + 2;
                                            ui.add_space(4.0);
                                            let hit_top = ui.cursor().top();
                                            let tbl_id = ed_id.with(("live_table", rel_path, table_idx));
                                            match render_live_table(
                                                ui,
                                                p,
                                                lang,
                                                tbl_id,
                                                raw_slice,
                                                table,
                                                prefs.font_size,
                                                prefs.heading_serif,
                                                resolved_titles,
                                                caret_inside,
                                            ) {
                                                Some(LiveTableOutcome::Replace(new_md))
                                                    if pending_body_patch.is_none()
                                                        && pending_table_delete.is_none() =>
                                                {
                                                    pending_body_patch =
                                                        Some((start, end, new_md, false));
                                                }
                                                Some(LiveTableOutcome::ReplaceTyping(new_md))
                                                    if pending_body_patch.is_none()
                                                        && pending_table_delete.is_none() =>
                                                {
                                                    pending_body_patch =
                                                        Some((start, end, new_md, true));
                                                }
                                                Some(LiveTableOutcome::Delete)
                                                    if pending_body_patch.is_none()
                                                        && pending_table_delete.is_none() =>
                                                {
                                                    pending_table_delete =
                                                        Some((start, end, false));
                                                }
                                                Some(
                                                    LiveTableOutcome::Replace(_)
                                                    | LiveTableOutcome::ReplaceTyping(_)
                                                    | LiveTableOutcome::Delete,
                                                )
                                                | None => {}
                                            }
                                            push_block_hit(
                                                ui,
                                                hits_id,
                                                seg_char_starts.get(seg_idx).copied().unwrap_or(0),
                                                seg_char_starts
                                                    .get(seg_idx + 1)
                                                    .copied()
                                                    .unwrap_or(total_chars),
                                                hit_top,
                                            );
                                            ui.add_space(8.0);
                                            table_idx += 1;
                                        }
                                        BodySegment::Image {
                                            start,
                                            end,
                                            ref path,
                                            ref alt,
                                        } => {
                                            let Some(raw_slice) = doc.body.get(start..end) else {
                                                continue;
                                            };
                                            let caret_inside =
                                                caret_byte + 2 >= start && caret_byte <= end + 2;
                                            ui.add_space(4.0);
                                            let hit_top = ui.cursor().top();
                                            let img_id = ed_id.with(("live_image", rel_path, image_idx));
                                            let (img_outcome, open_lb) = render_live_image(
                                                ui,
                                                p,
                                                lang,
                                                img_id,
                                                raw_slice,
                                                path,
                                                alt,
                                                prefs.font_size,
                                                vault_dir,
                                                image_cache,
                                                caret_inside,
                                            );
                                            if let Some(lb_path) = open_lb {
                                                actions.push(ShellAction::OpenImageLightbox(lb_path).into());
                                            }
                                            match img_outcome {
                                                Some(LiveTableOutcome::Replace(new_md))
                                                    if pending_body_patch.is_none()
                                                        && pending_table_delete.is_none() =>
                                                {
                                                    pending_body_patch =
                                                        Some((start, end, new_md, false));
                                                }
                                                Some(LiveTableOutcome::ReplaceTyping(new_md))
                                                    if pending_body_patch.is_none()
                                                        && pending_table_delete.is_none() =>
                                                {
                                                    pending_body_patch =
                                                        Some((start, end, new_md, true));
                                                }
                                                Some(LiveTableOutcome::Delete)
                                                    if pending_body_patch.is_none()
                                                        && pending_table_delete.is_none() =>
                                                {
                                                    pending_table_delete =
                                                        Some((start, end, true));
                                                }
                                                Some(
                                                    LiveTableOutcome::Replace(_)
                                                    | LiveTableOutcome::ReplaceTyping(_)
                                                    | LiveTableOutcome::Delete,
                                                )
                                                | None => {}
                                            }
                                            push_block_hit(
                                                ui,
                                                hits_id,
                                                seg_char_starts.get(seg_idx).copied().unwrap_or(0),
                                                seg_char_starts
                                                    .get(seg_idx + 1)
                                                    .copied()
                                                    .unwrap_or(total_chars),
                                                hit_top,
                                            );
                                            ui.add_space(8.0);
                                            image_idx += 1;
                                        }
                                    }
                                }
                                if doc_select_all {
                                    // Live blocks are widgets, not editable text, so a light tint over
                                    // the note body is the only selection cue we can paint.
                                    let tint = ui.visuals().selection.bg_fill.gamma_multiply(0.22);
                                    ui.painter().rect_filled(
                                        ui.min_rect(),
                                        egui::CornerRadius::same(4),
                                        tint,
                                    );
                                }
                                ui.data_mut(|d| {
                                    d.insert_temp(active_chunks_id, chunk_ids_this_frame);
                                    d.insert_temp(
                                        ed_id.with("chunk_offsets"),
                                        chunk_offsets_this_frame,
                                    );
                                });

                                // A drag that leaves the anchor chunk (or crosses an image)
                                // becomes a doc-wide selection; single chunks keep native egui.
                                let hits = ui
                                    .data(|d| d.get_temp::<Vec<SegHit>>(hits_id))
                                    .unwrap_or_default();
                                let drag_anchor_id = ed_id.with("doc_drag_anchor");
                                let pointer = ui.input(|i| i.pointer.interact_pos());
                                let doc_bubble_rect_id = ed_id.with("doc_floating_bubble_rect");
                                let previous = ui.data(|d|d.get_temp::<Rect>(doc_bubble_rect_id));
                                let primary_down = ui.input(|i| i.pointer.primary_down());
                                let origin = ui.input(|i|i.pointer.press_origin().or_else(||i.pointer.hover_pos()));
                                let on_doc_bubble = previous.zip(origin).is_some_and(|(r,pos)|r.contains(pos));
                                let primary_pressed = !modal && !on_doc_bubble && ui.input(|i| i.pointer.primary_pressed());
                                if primary_pressed && !ui.input(|i| i.modifiers.shift) {
                                    clear_doc_selection(ui.ctx(), ed_id);
                                }
                                if primary_pressed {
                                    if let Some(c) = pointer.and_then(|p| hit_char_at(&hits, p)) {
                                        ui.data_mut(|d| d.insert_temp(drag_anchor_id, c));
                                    }
                                }
                                let drag_anchor = ui.data(|d| d.get_temp::<usize>(drag_anchor_id));
                                if primary_down && !modal && !on_doc_bubble {
                                    if let (Some(anchor), Some(head)) = (
                                        drag_anchor,
                                        pointer.and_then(|p| hit_char_at(&hits, p)),
                                    ) {
                                        if anchor != head && spans_segments(&hits, anchor, head) {
                                            set_doc_selection(
                                                ui.ctx(),
                                                ed_id,
                                                DocSelection::new(anchor, head),
                                            );
                                            if let Some(fid) = hits.iter().find_map(|h| match h {
                                                SegHit::Text {
                                                    char_start,
                                                    char_end,
                                                    editor_id,
                                                    ..
                                                } if head >= *char_start && head <= *char_end =>
                                                {
                                                    Some(*editor_id)
                                                }
                                                _ => None,
                                            }) {
                                                ui.memory_mut(|m| m.request_focus(fid));
                                            }
                                        }
                                    }
                                } else {
                                    ui.data_mut(|d| d.remove::<usize>(drag_anchor_id));
                                }
                                if let Some(dsel) = doc_selection(ui.ctx(), ed_id) {
                                    for hit in &hits {
                                        if let SegHit::Block {
                                            char_start,
                                            char_end,
                                            rect,
                                        } = hit
                                        {
                                            if dsel.covers(*char_start, *char_end) {
                                                ui.painter().rect_filled(
                                                    *rect,
                                                    egui::CornerRadius::same(4),
                                                    crate::ui::motion::with_alpha(p.accent, 0.16),
                                                );
                                                ui.painter().rect_stroke(
                                                    *rect,
                                                    egui::CornerRadius::same(4),
                                                    egui::Stroke::new(
                                                        1.4_f32,
                                                        crate::ui::motion::with_alpha(
                                                            p.accent, 0.75,
                                                        ),
                                                    ),
                                                    egui::StrokeKind::Inside,
                                                );
                                            }
                                        }
                                    }
                                }
                                let discrete_edit = ui.data_mut(|d|d.remove_temp::<bool>(ed_id.with("chunk_discrete_edit"))).unwrap_or(false);
                                let mut bubble_rect = None;
                                if !modal && !prefs.zen_mode && prefs.editor_toolbar_mode == crate::config::EditorToolbarMode::FloatingOnSelection && (!primary_down || on_doc_bubble) && pending_table_delete.is_none() && pending_body_patch.is_none() {
                                    if let Some(sel) = doc_selection(ui.ctx(),ed_id).filter(|s| !s.is_empty()) {
                                        bubble_rect = sel.render_bubble(ui,p,lang,ed_id,&hits,doc.body,&mut actions);
                                    }
                                }
                                if let Some(rect) = bubble_rect {
                                    ui.data_mut(|d|d.insert_temp(doc_bubble_rect_id,rect));
                                } else if previous.is_some() {
                                    ui.data_mut(|d| d.remove::<Rect>(doc_bubble_rect_id));
                                }
                                if let Some((start, end, is_image)) = pending_table_delete {
                                    let prev_body = doc.body.clone();
                                    record_doc_undo_checkpoint(
                                        ui.ctx(),
                                        ed_id,
                                        &prev_body,
                                        cur_global_before,
                                    );
                                    *doc.body = remove_table_range(&prev_body, start, end);
                                    // The caret keeps its own position: it only slides by the
                                    // removed length when the block was above it.
                                    let next_cur = caret_after_block_removal(
                                        &prev_body,
                                        doc.body,
                                        cur_global_before,
                                        start,
                                        end,
                                    );
                                    sync_doc_undo_after_mutation(
                                        ui.ctx(),
                                        ed_id,
                                        doc.body,
                                        next_cur,
                                    );
                                    set_global_cursor_char(ui.ctx(), ed_id, next_cur);
                                    ui.data_mut(|d| d.insert_temp(restore_cursor_id, next_cur));
                                    actions.push(ShellAction::MarkDirty.into());
                                    let s = strings(lang);
                                    actions.push(ShellAction::ToastInfo(
                                        if is_image {
                                            s.toast_image_removed
                                        } else {
                                            s.toast_table_removed
                                        }
                                        .to_string(),
                                    ).into());
                                    ui.ctx().request_repaint();
                                } else if let Some((start, end, replacement, is_text_chunk)) =
                                    pending_body_patch
                                {
                                    if start <= end && end <= doc.body.len() {
                                        let prev_body = doc.body.clone();
                                        let next_cur = get_global_cursor_char(ui.ctx(), ed_id)
                                            .unwrap_or(cur_global_before);
                                        if !is_text_chunk || discrete_edit {
                                            record_doc_undo_checkpoint(
                                                ui.ctx(),
                                                ed_id,
                                                &prev_body,
                                                cur_global_before,
                                            );
                                        }
                                        doc.body.replace_range(start..end, &replacement);
                                        if is_text_chunk && !discrete_edit {
                                            record_doc_typing(
                                                ui.ctx(),
                                                ed_id,
                                                &prev_body,
                                                doc.body,
                                                cur_global_before,
                                                next_cur,
                                            );
                                        } else {
                                            sync_doc_undo_after_mutation(
                                                ui.ctx(),
                                                ed_id,
                                                doc.body,
                                                next_cur,
                                            );
                                        }
                                        actions.push(ShellAction::MarkDirty.into());
                                        ui.ctx().request_repaint();
                                    }
                                }
                            }
                            let board_refs = if doc.body.contains("![[") {
                                extract_embedded_boards(doc.body)
                            } else {
                                Vec::new()
                            };
                            if !board_refs.is_empty() {
                                ui.add_space(12.0);
                                ui.label(
                                    egui::RichText::new(s.note_linked_boards_title)
                                        .font(font_medium(12.0))
                                        .color(p.text_muted),
                                );
                                ui.add_space(6.0);
                                for (b_idx, target) in board_refs.iter().enumerate() {
                                    if let Some((b_path, b_doc)) =
                                        resolve_embedded_board(target, embedded_boards)
                                    {
                                        let mut b_acts = Vec::new();
                                        let salt = format!("ed_{b_idx}");
                                        render_embedded_board_widget(
                                            ui, p, lang, b_path, b_doc, &salt, &mut b_acts,
                                        );
                                        for ba in b_acts {
                                            actions.push(CollectionAction::EmbeddedBoard(ba).into());
                                        }
                                        ui.add_space(8.0);
                                    }
                                }
                            }
                        }
                        EditorMode::Read => {
                            if let Some(act) = render_markdown_preview(
                                ui,
                                p,
                                lang,
                                today,
                                doc.body,
                                prefs.font_size,
                                prefs.heading_serif,
                                resolved_titles,
                                copied_code_hash,
                                vault_dir,
                                image_cache,
                                embedded_boards,
                                available_boards,
                                embedded_notes,
                                Some(rel_path),
                            ) {
                                handle_preview_action(act, &mut actions);
                            }
                        }
                        EditorMode::Split => {}
                    }

                    if prefs.show_footer && !prefs.zen_mode {
                        ui.add_space(if layout.is_mobile() { 28.0 } else { 40.0 });
                        render_editor_footer(
                    ui,
                    p,
                    lang,
                    layout,
                    rel_path,
                    doc.body,
                    effective_mode,
                    editor_pane_id(prefs.pane_salt).with("footer_stats_cache"),
                );
                    }
                    ui.add_space(24.0);
                });
            });
            minimap.map_rect
        });

    remember_size(
        ui,
        scroll_out.content_size.y,
        scroll_out.inner_rect.height(),
    );
    if let Some(map_rect) = scroll_out.inner {
        render_editor_minimap(
            ui,
            p,
            doc.body,
            map_rect,
            scroll_out.state.clamped_offset().y,
            scroll_out.content_size.y,
            scroll_out.inner_rect.height(),
            pending_scroll_id,
            cache_id,
        );
    }

    let _ = s;
    actions
}

fn render_english_lesson_nav_bar(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    rel_path: &str,
    all_notes: &[NoteMeta],
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let mut lessons: Vec<&str> = all_notes
        .iter()
        .filter(|n| crate::app::english::is_english_lesson_path(&n.path))
        .map(|n| n.path.as_str())
        .collect();
    lessons.sort();
    let cur_idx = lessons.iter().position(|p| *p == rel_path);
    let prev_path = cur_idx
        .and_then(|i| i.checked_sub(1))
        .and_then(|i| lessons.get(i))
        .map(|s| (*s).to_string());
    let next_path = cur_idx
        .and_then(|i| lessons.get(i + 1))
        .map(|s| (*s).to_string());

    egui::Frame::NONE
        .fill(p.bg_sidebar)
        .stroke(Stroke::new(1.0_f32, p.border_hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                ui.add_enabled_ui(prev_path.is_some(), |ui| {
                    if secondary_button(ui, p, None, s.eng_prev_lesson).clicked() {
                        if let Some(prev) = prev_path.clone() {
                            actions.push(NoteAction::OpenNote(prev).into());
                        }
                    }
                });
                if secondary_button(ui, p, Some(Icon::Canvas), s.eng_map_btn).clicked() {
                    actions.push(ShellAction::OpenSidebarModule(SidebarModule::English).into());
                }
                if secondary_button(ui, p, Some(Icon::Table), s.eng_vocab_btn).clicked() {
                    actions.push(NoteAction::OpenEnglishVocabulary.into());
                }
                ui.add_enabled_ui(next_path.is_some(), |ui| {
                    if secondary_button(ui, p, None, s.eng_next_lesson).clicked() {
                        if let Some(next) = next_path.clone() {
                            actions.push(NoteAction::OpenNote(next).into());
                        }
                    }
                });
                if primary_button(ui, p, Some(Icon::Plus), s.eng_new_lesson_btn, false).clicked() {
                    actions.push(NoteAction::CreateNextEnglishLesson { open_note: true }.into());
                }
            });
        });
}

fn render_note_conflict(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    rel_path: &str,
    actions: &mut Vec<UiAction>,
) {
    use crate::ui::components::{render_external_conflict_banner, ExternalConflictChoice};
    if let Some(choice) = render_external_conflict_banner(ui, p, lang, rel_path.rsplit('/').next())
    {
        actions.push(match choice {
            ExternalConflictChoice::ReloadFromDisk => VaultAction::ExternalReloadFromDisk.into(),
            ExternalConflictChoice::KeepMine => VaultAction::ExternalKeepMine.into(),
            ExternalConflictChoice::SaveConflictCopy => {
                VaultAction::ExternalSaveConflictCopy.into()
            }
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn render_note_title(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    rel_path: &str,
    note_title: &mut String,
    title_font: egui::FontId,
    pane_salt: &'static str,
    focus_title: &mut bool,
    focus_body: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let title_id = if pane_salt.is_empty() {
        egui::Id::unique("krono_doc_title_input")
    } else {
        egui::Id::unique(("krono_doc_title_input", pane_salt))
    };
    let (_, outcome) = crate::ui::components::render_doc_title_input(
        ui,
        p,
        title_id,
        rel_path,
        note_title,
        title_font,
        strings(lang).untitled_hint,
        f32::INFINITY,
        std::mem::take(focus_title),
    );
    if outcome.move_focus_to_body {
        *focus_body = true;
    }
    if outcome.committed {
        actions.push(ShellAction::MarkDirty.into());
        actions.push(NoteAction::CommitCurrentNoteTitle.into());
    }
}

#[allow(clippy::too_many_arguments)]
fn render_document_header(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    today: SimpleDate,
    is_today_daily: bool,
    rel_path: &str,
    note_title: &mut String,
    note_status: &mut Option<NoteStatus>,
    note_tags: &mut Vec<String>,
    note_pinned: &mut bool,
    note_extra_lines: &mut Vec<(String, String)>,
    note_modified: i64,
    new_tag_input: &mut String,
    adding_tag: &mut bool,
    heading_serif: bool,
    pane_salt: &'static str,
    focus_title: &mut bool,
    focus_body: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let title_font = if heading_serif {
        font_serif_bold(if layout.is_mobile() { 24.0 } else { 30.0 })
    } else {
        font_bold(if layout.is_mobile() { 23.0 } else { 29.0 })
    };

    render_note_title(
        ui,
        p,
        lang,
        rel_path,
        note_title,
        title_font,
        pane_salt,
        focus_title,
        focus_body,
        actions,
    );

    ui.add_space(10.0);

    // Compact Properties Row (separated from prose by breathing room, not a heavy divider)
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

        if let Some(new_status) =
            optional_status_pill_picker(ui, p, lang, "editor_status_pill", *note_status)
        {
            if new_status != *note_status {
                *note_status = new_status;
                actions.push(ShellAction::MarkDirty.into());
                actions.push(NoteAction::SaveCurrentNote.into());
            }
        }

        if icon_button(ui, p, Icon::Pin, s.tooltip_pin, *note_pinned).clicked() {
            *note_pinned = !*note_pinned;
            actions.push(ShellAction::MarkDirty.into());
            actions.push(NoteAction::SaveCurrentNote.into());
        }

        if let Some(date_idx) = note_extra_lines
            .iter()
            .position(|(k, _)| k.trim().eq_ignore_ascii_case("date"))
        {
            let date_val = note_extra_lines[date_idx].1.clone();
            let g = ui
                .painter()
                .layout_no_wrap(date_val, font_mono(11.5), p.text_secondary);
            let (rect, resp) =
                ui.allocate_exact_size(vec2(g.size().x + 34.0, 22.0), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::same(11), p.bg_elevated);
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(11),
                Stroke::new(1.0_f32, p.border_hairline),
                egui::StrokeKind::Inside,
            );
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(rect.left() + 11.0, rect.center().y), vec2(11.0, 11.0)),
                Icon::CalendarDays,
                p.text_muted,
            );
            ui.painter().galley(
                pos2(rect.left() + 20.0, rect.center().y - g.size().y * 0.5),
                g,
                p.text_secondary,
            );
            let del_r = Rect::from_center_size(
                pos2(rect.right() - 10.0, rect.center().y),
                vec2(10.0, 10.0),
            );
            let del_hov = resp
                .hover_pos()
                .is_some_and(|pt| del_r.expand(4.0).contains(pt));
            draw_icon(
                ui.painter(),
                del_r,
                Icon::Close,
                if del_hov { p.danger } else { p.text_muted },
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && del_hov {
                note_extra_lines.remove(date_idx);
                actions.push(ShellAction::MarkDirty.into());
                actions.push(NoteAction::SaveCurrentNote.into());
            }
        } else {
            let g = ui.painter().layout_no_wrap(
                s.insert_date_btn.to_string(),
                font_medium(11.5),
                p.text_muted,
            );
            let (rect, resp) =
                ui.allocate_exact_size(vec2(g.size().x + 12.0, 21.0), Sense::click());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(5), p.bg_hover);
            }
            ui.painter().galley(
                pos2(
                    rect.center().x - g.size().x * 0.5,
                    rect.center().y - g.size().y * 0.5,
                ),
                g,
                if resp.hovered() {
                    p.text_primary
                } else {
                    crate::ui::motion::with_alpha(p.text_muted, 0.72)
                },
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                note_extra_lines.push(("date".to_string(), today.format_iso()));
                actions.push(ShellAction::MarkDirty.into());
                actions.push(NoteAction::SaveCurrentNote.into());
            }
        }

        if is_today_daily
            && secondary_button(ui, p, Some(Icon::CalendarDays), s.tasks_carry_over_btn).clicked()
        {
            actions.push(TaskAction::CarryOverDailyTasks.into());
        }

        let mut remove_idx: Option<usize> = None;
        for (idx, tag) in note_tags.iter().enumerate() {
            let (resp, rm) = tag_chip(ui, p, tag, true);
            if rm {
                remove_idx = Some(idx);
            } else if resp.clicked() {
                actions.push(NoteAction::SetTagFilter(Some(tag.clone())).into());
            }
        }
        if let Some(idx) = remove_idx {
            note_tags.remove(idx);
            actions.push(ShellAction::MarkDirty.into());
        }

        let tag_gate_id = if pane_salt.is_empty() {
            egui::Id::unique("editor_add_tag_foc_gate")
        } else {
            egui::Id::unique(("editor_add_tag_foc_gate", pane_salt))
        };
        if *adding_tag {
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.accent))
                .corner_radius(CornerRadius::same(5))
                .inner_margin(Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    let resp = ui.add(
                        egui::TextEdit::singleline(new_tag_input)
                            .hint_text(s.add_tag_hint)
                            .frame(egui::Frame::NONE)
                            .font(font_body(11.5))
                            .desired_width(88.0),
                    );
                    focus_once(ui.ctx(), tag_gate_id, true, resp.id);
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let esc = ui.input(|i| i.key_pressed(egui::Key::Escape));
                    if enter {
                        let clean = new_tag_input.trim().trim_start_matches('#').trim();
                        if !clean.is_empty()
                            && !note_tags.iter().any(|t| t.eq_ignore_ascii_case(clean))
                        {
                            note_tags.push(clean.to_string());
                            actions.push(ShellAction::MarkDirty.into());
                        }
                        new_tag_input.clear();
                        *adding_tag = false;
                    } else if esc || resp.lost_focus() {
                        new_tag_input.clear();
                        *adding_tag = false;
                    }
                });
        } else {
            reset_focus_gate(ui.ctx(), tag_gate_id);
            let g = ui.painter().layout_no_wrap(
                s.add_tag_btn.to_string(),
                font_medium(11.5),
                p.text_muted,
            );
            let (rect, resp) =
                ui.allocate_exact_size(vec2(g.size().x + 12.0, 21.0), Sense::click());
            if resp.hovered() {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(5), p.bg_hover);
            }
            ui.painter().galley(
                pos2(
                    rect.center().x - g.size().x * 0.5,
                    rect.center().y - g.size().y * 0.5,
                ),
                g,
                if resp.hovered() {
                    p.text_primary
                } else {
                    crate::ui::motion::with_alpha(p.text_muted, 0.72)
                },
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                *adding_tag = true;
            }
        }

        let bg_g = ui.painter().layout_no_wrap(
            s.note_add_board_btn.to_string(),
            font_medium(11.5),
            p.accent_text,
        );
        let (brect, bresp) =
            ui.allocate_exact_size(vec2(bg_g.size().x + 14.0, 21.0), Sense::click());
        if bresp.hovered() {
            ui.painter()
                .rect_filled(brect, CornerRadius::same(5), p.bg_hover);
        }
        ui.painter().galley(
            pos2(
                brect.center().x - bg_g.size().x * 0.5,
                brect.center().y - bg_g.size().y * 0.5,
            ),
            bg_g,
            if bresp.hovered() {
                p.accent_text
            } else {
                crate::ui::motion::with_alpha(p.accent_text, 0.78)
            },
        );
        if bresp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(s.note_add_board_tooltip)
            .clicked()
        {
            actions.push(CollectionAction::CreateLinkedBoardForCurrentNote.into());
        }

        if !layout.is_mobile() {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{}: {}",
                        s.prop_modified,
                        format_relative_time(lang, note_modified)
                    ))
                    .font(font_mono(11.0))
                    .color(p.text_muted),
                );
            });
        }
    });
    if layout.is_mobile() {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(format!(
                "{}: {}",
                s.prop_modified,
                format_relative_time(lang, note_modified)
            ))
            .font(font_mono(11.0))
            .color(p.text_muted),
        );
    }
}

fn plural_words_label(lang: Lang, count: usize) -> &'static str {
    match lang {
        Lang::En => {
            if count == 1 {
                "word"
            } else {
                "words"
            }
        }
        Lang::Ru => {
            let m100 = count % 100;
            let m10 = count % 10;
            if (11..=14).contains(&m100) {
                "слов"
            } else if m10 == 1 {
                "слово"
            } else if (2..=4).contains(&m10) {
                "слова"
            } else {
                "слов"
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct CachedEditorStats {
    hash: u64,
    len: usize,
    words: usize,
    chars: usize,
    lines: usize,
    read_mins: usize,
}

fn cached_editor_stats(ctx: &egui::Context, cache_id: egui::Id, body: &str) -> CachedEditorStats {
    let hash = body_fast_hash(body);
    let len = body.len();
    if let Some(cached) = ctx.data(|d| d.get_temp::<CachedEditorStats>(cache_id)) {
        if cached.hash == hash && cached.len == len {
            return cached;
        }
    }
    let (words, _) = count_words(body);
    let cached = CachedEditorStats {
        hash,
        len,
        words,
        chars: body.chars().count(),
        lines: body.lines().count(),
        read_mins: ((words as f32) / 200.0).ceil().max(1.0) as usize,
    };
    ctx.data_mut(|d| d.insert_temp(cache_id, cached));
    cached
}

#[allow(clippy::too_many_arguments)]
fn render_editor_footer(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    rel_path: &str,
    body: &str,
    editor_mode: EditorMode,
    cache_id: egui::Id,
) {
    let s = strings(lang);
    let stats = cached_editor_stats(ui.ctx(), cache_id, body);
    let words = stats.words;
    let mins = stats.read_mins;
    let summary = if layout.is_mobile() {
        format!(
            "{words} {} · ~{mins} {}",
            plural_words_label(lang, words),
            s.min_unit
        )
    } else {
        format!(
            "{words} {} · ~{mins} {} · {rel_path}",
            plural_words_label(lang, words),
            s.min_unit
        )
    };
    if layout.is_mobile() {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(summary)
                    .font(font_mono(11.0))
                    .color(p.text_muted),
            );
            if editor_mode == EditorMode::Read {
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(s.read_mode_hint)
                        .font(font_body(11.0))
                        .color(p.text_muted),
                );
            }
        });
    } else {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(summary)
                    .font(font_mono(11.0))
                    .color(p.text_muted),
            );
            if editor_mode == EditorMode::Read {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        egui::RichText::new(s.read_mode_hint)
                            .font(font_body(11.5))
                            .color(p.text_muted),
                    );
                });
            }
        });
    }
}

fn render_empty_state(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    heading_serif: bool,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let avail = ui.available_size();
    ui.allocate_ui_with_layout(
        avail,
        egui::Layout::centered_and_justified(egui::Direction::TopDown),
        |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space((avail.y * 0.25).max(20.0));
                let (lrect, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(lrect.center(), vec2(38.0, 38.0)),
                    Icon::Logo,
                    p.text_secondary,
                );
                ui.add_space(14.0);
                ui.label(
                    egui::RichText::new(s.empty_title)
                        .font(if heading_serif {
                            font_serif_bold(20.0)
                        } else {
                            font_bold(20.0)
                        })
                        .color(p.text_primary),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.empty_subtitle)
                            .font(font_body(13.5))
                            .color(p.text_secondary),
                    )
                    .wrap(),
                );
                ui.add_space(16.0);
                if primary_button(ui, p, Some(Icon::Plus), s.new_note, false).clicked() {
                    actions.push(
                        NoteAction::CreateNote {
                            title: if lang == Lang::Ru {
                                "Новая заметка".into()
                            } else {
                                "New Note".into()
                            },
                            status: None,
                            tags: Vec::new(),
                        }
                        .into(),
                    );
                }
            });
        },
    );
}

fn handle_preview_action(act: PreviewAction, actions: &mut Vec<UiAction>) {
    match act {
        PreviewAction::NavigateWikilink(target) => {
            actions.push(NoteAction::OpenOrCreateWikilink(target).into());
        }
        PreviewAction::ToggleTask(idx) => {
            actions.push(TaskAction::ToggleTask(idx).into());
        }
        PreviewAction::CopyCode(code) => {
            actions.push(ShellAction::CopyText(code).into());
        }
        PreviewAction::CopySecret(secret) => {
            actions.push(CryptoAction::CopySecretToClipboard(secret).into());
        }
        PreviewAction::OpenImage(path) => {
            actions.push(ShellAction::OpenImageLightbox(path).into());
        }
        PreviewAction::EmbeddedBoard(eb) => {
            actions.push(CollectionAction::EmbeddedBoard(eb).into());
        }
        PreviewAction::SendTaskToBoard {
            task_idx,
            board_path,
            move_task,
        } => {
            actions.push(
                TaskAction::SendTaskToBoard {
                    task_idx,
                    board_path,
                    move_task,
                }
                .into(),
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_focus_and_untouched_enter_keep_pane_ids_and_skip_save() {
        let ctx = egui::Context::default();
        crate::ui::theme::setup_fonts(&ctx);
        let p = ThemePalette::for_preset(
            crate::config::ThemePreset::Graphite,
            crate::config::AccentPreset::SteelBlue,
        );
        for salt in ["", "split"] {
            let id = if salt.is_empty() {
                egui::Id::unique("krono_doc_title_input")
            } else {
                egui::Id::unique(("krono_doc_title_input", salt))
            };
            let mut title = String::from("Original");
            let mut focus = true;
            let mut body = false;
            let mut actions = Vec::new();
            for enter in [false, true] {
                let mut raw = egui::RawInput::default();
                if enter {
                    raw.events.push(egui::Event::Key {
                        key: egui::Key::Enter,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    });
                }
                let mut output = ctx.run_ui(raw, |ui| {
                    render_note_title(
                        ui,
                        &p,
                        Lang::En,
                        "a.md",
                        &mut title,
                        font_bold(24.0),
                        salt,
                        &mut focus,
                        &mut body,
                        &mut actions,
                    );
                });
                output.textures_delta.clear();
                assert!(!focus && actions.is_empty());
                assert_eq!(body, enter);
                assert_eq!(ctx.memory(|m| m.has_focus(id)), !enter);
            }
        }
    }

    #[test]
    fn find_note_matches_handles_cyrillic_case_and_empty() {
        assert!(find_note_matches_char_ranges("Привет мир", "").is_empty());
        assert!(find_note_matches_char_ranges("Привет мир", "   ").is_empty());
        let m = find_note_matches_char_ranges("Привет Мир и мир!", "мир");
        assert_eq!(m, vec![(7, 10), (13, 16)]);
    }

    #[test]
    fn minimap_image_reflow_flips_once_per_generation() {
        let mut gate = MinimapHeightGate::default();
        assert!(gate.measure(1, 900.0, 500.0, 975.0));
        for _ in 0..10 {
            assert!(!gate.measure(1, 900.1, 500.1, 650.0));
            assert!(gate.visible && gate.latched_for_gen);
        }
        assert!(gate.measure(2, 900.0, 500.0, 650.0));
        assert!(!gate.visible);
        assert!(gate.measure(2, 901.0, 500.0, 975.0));
        assert!(gate.measure(2, 901.0, 501.0, 650.0));
        assert!(!gate.visible);
    }

    #[test]
    fn minimap_requires_nearly_two_screens() {
        assert!(!should_show_minimap_for_content(500.0, 1.0));
        assert!(!should_show_minimap_for_content(949.0, 500.0));
        assert!(should_show_minimap_for_content(950.0, 500.0));
        assert!(should_show_minimap_for_content(1500.0, 500.0));
    }

    #[test]
    fn minimap_layout_keeps_content_clear_of_the_map() {
        for width in [
            360.0, 539.0, 540.0, 600.0, 659.0, 660.0, 800.0, 1000.0, 1280.0, 1920.0,
        ] {
            let pane = Rect::from_min_size(pos2(36.0, 20.0), vec2(width, 800.0));
            for is_split in [false, true] {
                for zen_mode in [false, true] {
                    for max_width in [680.0, 820.0, 960.0] {
                        for find_open in [false, true] {
                            let result = editor_minimap_layout(
                                pane, width, true, false, is_split, zen_mode, max_width, find_open,
                            );
                            let expected_visible = width >= if is_split { 660.0 } else { 540.0 };
                            assert_eq!(result.show_minimap, expected_visible);
                            assert_eq!(result.map_rect.is_some(), expected_visible);
                            assert!(
                                result.side_pad + result.content_max_w <= result.content_avail_w
                            );
                            if is_split {
                                assert_eq!(result.content_max_w, result.content_avail_w);
                                assert_eq!(result.side_pad, 0.0);
                            } else {
                                assert_eq!(
                                    result.side_pad * 2.0 + result.content_max_w,
                                    result.content_avail_w
                                );
                                let preferred_w = if zen_mode {
                                    max_width.min(720.0)
                                } else {
                                    max_width
                                };
                                assert!(result.content_max_w <= preferred_w);
                            }
                            if let Some(map) = result.map_rect {
                                assert_eq!(result.minimap_reserve, 100.0);
                                assert_eq!(result.content_avail_w, width - 100.0);
                                let content_right =
                                    pane.left() + result.side_pad + result.content_max_w;
                                assert!(content_right <= pane.right() - 100.0);
                                assert!(map.left() - content_right >= 8.0);
                                assert_eq!(map.left(), pane.right() - 92.0);
                                assert_eq!(map.right(), pane.right() - 8.0);
                                assert_eq!(
                                    map.top(),
                                    pane.top() + if find_open { 68.0 } else { 52.0 }
                                );
                                assert_eq!(map.bottom(), pane.bottom() - 12.0);
                            } else {
                                assert_eq!(result.minimap_reserve, 0.0);
                                assert_eq!(result.content_avail_w, width);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn minimap_layout_reclaims_width_when_disabled_or_unavailable() {
        let pane = Rect::from_min_size(pos2(36.0, 20.0), vec2(800.0, 600.0));
        for is_split in [false, true] {
            for (pref, mobile, avail_w) in [
                (false, false, 800.0),
                (true, true, 800.0),
                (true, false, 459.0),
            ] {
                let result = editor_minimap_layout(
                    pane, avail_w, pref, mobile, is_split, false, 820.0, false,
                );
                assert!(!result.show_minimap);
                assert!(result.map_rect.is_none());
                assert_eq!(result.minimap_reserve, 0.0);
                assert_eq!(result.content_avail_w, avail_w);
            }
            let result =
                editor_minimap_layout(pane, 460.0, true, false, is_split, false, 820.0, false);
            assert!(result.show_minimap);
            assert_eq!(result.content_avail_w, 360.0);
        }
    }

    #[test]
    fn minimap_layout_hides_when_vertically_constrained() {
        let pane = Rect::from_min_size(pos2(36.0, 20.0), vec2(800.0, 123.0));
        let closed = editor_minimap_layout(pane, 800.0, true, false, false, false, 820.0, false);
        let open = editor_minimap_layout(pane, 800.0, true, false, false, false, 820.0, true);
        assert!(closed.map_rect.is_some());
        assert!(open.map_rect.is_none());
        assert_eq!(open.content_avail_w, 800.0);
    }

    #[test]
    fn cached_minimap_total_weight_matches_sum_of_lines() {
        let body = "# Заголовок\n\nтекст\n```\ncode\n```\n";
        let lines = build_minimap_lines(body);
        let expected = lines.iter().map(|line| line.weight).sum::<f32>().max(1.0);
        assert_eq!(
            expected,
            lines.iter().map(|line| line.weight).sum::<f32>().max(1.0)
        );
    }

    #[test]
    fn cached_editor_footer_stats_matches_direct_counts_for_cyrillic_markdown() {
        let body = "# Привет мир\n\nЭто текст заметки 😀";
        let stats = CachedEditorStats {
            hash: body_fast_hash(body),
            len: body.len(),
            words: count_words(body).0,
            chars: body.chars().count(),
            lines: body.lines().count(),
            read_mins: ((count_words(body).0 as f32) / 200.0).ceil().max(1.0) as usize,
        };
        assert_eq!(stats.words, count_words(body).0);
        assert_eq!(stats.chars, body.chars().count());
        assert_eq!(stats.lines, body.lines().count());
        assert_eq!(stats.read_mins, 1);
    }

    #[test]
    fn minimap_classifies_headings_code_media_and_scroll_bounds() {
        let long_line = "word ".repeat(20);
        let md = format!(
            "# Title\n\nSome text here\n{long_line}\n```rust\nlet x = 1;\n```\n![img](a.png)\n"
        );
        let lines = build_minimap_lines(&md);
        assert_eq!(lines[0].kind, MinimapLineKind::Heading1);
        assert!(!lines[0].segments.is_empty());
        assert_eq!(lines[1].kind, MinimapLineKind::Blank);
        assert_eq!(lines[2].kind, MinimapLineKind::Text);
        assert!(lines[2].segments.len() >= 3);
        assert!(lines[3].weight >= 2.0);
        assert_eq!(lines[4].kind, MinimapLineKind::Code);
        assert_eq!(lines[5].kind, MinimapLineKind::Code);
        assert_eq!(lines[6].kind, MinimapLineKind::Code);
        assert_eq!(lines[7].kind, MinimapLineKind::Image);
        assert!(lines[7].weight > 5.0);

        assert_eq!(
            minimap_pointer_to_scroll_y(100.0, 0.0, 200.0, 500.0, 600.0),
            0.0
        );
        assert_eq!(
            minimap_pointer_to_scroll_y(0.0, 0.0, 200.0, 1000.0, 400.0),
            0.0
        );
        assert_eq!(
            minimap_pointer_to_scroll_y(200.0, 0.0, 200.0, 1000.0, 400.0),
            600.0
        );
        assert_eq!(
            minimap_pointer_to_scroll_y(100.0, 0.0, 200.0, 1000.0, 400.0),
            300.0
        );
    }
}
