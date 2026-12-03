use crate::i18n::{strings, Lang};
use crate::ui::code_highlight::highlight_code_layout;
use crate::ui::components::hairline_h;
use crate::ui::embedded_board::{render_embedded_board_widget, EmbeddedBoardAction};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::motion::{anim_bool_eased, ease_out_back, lerp_color, with_alpha};
use crate::ui::theme::{
    font_body, font_bold, font_medium, font_mono, font_semibold, font_serif_bold,
    font_serif_semibold, ThemePalette,
};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, CursorIcon, Margin, PopupCloseBehavior, Rect, Sense,
    Stroke, TextFormat, Ui,
};
use egui::text::LayoutJob;
use krono_core::{
    collection::CollectionDoc,
    daily::SimpleDate,
    markdown::{
        check_transclusion_guard, parse_inline_task_meta, parse_standalone_embed, TaskPriority,
        TransclusionGuard,
    },
    path::{vault_file_stem, VaultFileKind},
};
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

#[derive(Clone, Debug)]
pub enum PreviewAction {
    NavigateWikilink(String),
    ToggleTask(usize),
    CopyCode(String),
    CopySecret(String),
    OpenImage(String),
    EmbeddedBoard(EmbeddedBoardAction),
    SendTaskToBoard {
        task_idx: usize,
        board_path: String,
        move_task: bool,
    },
}

#[derive(Clone)]
enum Span {
    Text {
        text: String,
        bold: bool,
        italic: bool,
        strike: bool,
        code: bool,
        url: Option<String>,
    },
    WikiLink {
        target: String,
        display: String,
    },
    LineBreak,
}

#[derive(Debug)]
enum Block {
    Heading {
        level: u8,
        spans: Vec<Span>,
    },
    Paragraph(Vec<Span>),
    Quote(Vec<Span>),
    ListItem {
        ordered_num: Option<u64>,
        task: Option<(usize, bool)>,
        depth: usize,
        spans: Vec<Span>,
    },
    Code {
        lang: String,
        code: String,
    },
    Table {
        headers: Vec<Vec<Span>>,
        alignments: Vec<Alignment>,
        rows: Vec<Vec<Vec<Span>>>,
    },
    Image {
        path: String,
        alt: String,
    },
    EmbeddedBoard {
        target: String,
    },
    EmbeddedNote {
        target: String,
        alias: Option<String>,
    },
    Rule,
}

#[derive(Clone, Debug)]
pub struct EmbeddedNoteData {
    pub path: String,
    pub title: String,
    pub body: String,
}

pub fn resolve_embedded_note<'a>(
    target: &str,
    notes: &'a HashMap<String, EmbeddedNoteData>,
) -> Option<&'a EmbeddedNoteData> {
    let t = target.trim().replace('\\', "/").to_lowercase();
    if t.is_empty() {
        return None;
    }
    let with_md = if t.ends_with(".md") {
        t.clone()
    } else {
        format!("{t}.md")
    };
    if let Some(hit) = notes.get(&t).or_else(|| notes.get(&with_md)) {
        return Some(hit);
    }
    let stem_t = vault_file_stem(&t).to_lowercase();
    notes.values().find(|n| {
        let low = n.path.to_lowercase();
        low == t
            || low == with_md
            || low.ends_with(&format!("/{with_md}"))
            || vault_file_stem(&low).to_lowercase() == stem_t
            || n.title.trim().to_lowercase() == stem_t
    })
}

impl std::fmt::Debug for Span {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Text { text, .. } => f.debug_tuple("Text").field(text).finish(),
            Self::WikiLink { target, display } => f
                .debug_tuple("WikiLink")
                .field(target)
                .field(display)
                .finish(),
            Self::LineBreak => write!(f, "LineBreak"),
        }
    }
}

pub fn resolve_embedded_board<'a>(
    target: &str,
    boards: &'a HashMap<String, CollectionDoc>,
) -> Option<(&'a String, &'a CollectionDoc)> {
    let t = target.trim().replace('\\', "/").to_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some(hit) = boards.iter().find(|(k, _)| k.to_lowercase() == t) {
        return Some(hit);
    }
    let stem_t = vault_file_stem(&t).to_lowercase();
    boards.iter().find(|(k, doc)| {
        k.to_lowercase().ends_with(&format!("/{t}"))
            || vault_file_stem(k).to_lowercase() == stem_t
            || doc.title.trim().to_lowercase() == stem_t
    })
}

#[derive(Clone, Debug)]
struct PreviewFindCtx {
    query: String,
    active_idx: usize,
    scroll_pending: bool,
    cur_idx: usize,
    scrolled: bool,
}

std::thread_local! {
    static PREVIEW_FIND_CTX: std::cell::RefCell<Option<PreviewFindCtx>> =
        const { std::cell::RefCell::new(None) };
}

#[allow(clippy::too_many_arguments)]
pub fn render_markdown_preview(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    today: SimpleDate,
    body: &str,
    font_size: f32,
    heading_serif: bool,
    resolved_titles: &HashSet<String>,
    copied_code_hash: Option<u64>,
    vault_dir: &Path,
    image_cache: &mut ImageTextureCache,
    embedded_boards: &HashMap<String, CollectionDoc>,
    available_boards: &[(String, String)],
    embedded_notes: &HashMap<String, EmbeddedNoteData>,
    root_note_path: Option<&str>,
) -> Option<PreviewAction> {
    let mut visited = HashSet::new();
    if let Some(rp) = root_note_path {
        visited.insert(rp.to_lowercase());
    }
    let find_ctx = root_note_path
        .and_then(|rp| crate::ui::editor_view::active_in_note_find_query_for_path(ui.ctx(), rp))
        .map(|(query, active_idx, scroll_pending)| PreviewFindCtx {
            query,
            active_idx,
            scroll_pending,
            cur_idx: 0,
            scrolled: false,
        });
    let has_find = find_ctx.is_some();
    PREVIEW_FIND_CTX.with(|cell| *cell.borrow_mut() = find_ctx);
    let out = render_markdown_preview_inner(
        ui,
        p,
        lang,
        today,
        body,
        font_size,
        heading_serif,
        resolved_titles,
        copied_code_hash,
        vault_dir,
        image_cache,
        embedded_boards,
        available_boards,
        embedded_notes,
        &mut visited,
        0,
    );
    let did_scroll =
        PREVIEW_FIND_CTX.with(|cell| cell.borrow_mut().take().is_some_and(|st| st.scrolled));
    if has_find && did_scroll {
        if let Some(rp) = root_note_path {
            crate::ui::editor_view::clear_in_note_find_scroll_for_path(ui.ctx(), rp);
        }
    }
    out
}

/// Computes block visibility and folded child counts for `H1..=H3` heading folding.
pub fn compute_folded_block_mask(
    heading_levels: &[Option<u8>],
    folded_indices: &HashSet<usize>,
) -> (Vec<bool>, Vec<usize>) {
    let n = heading_levels.len();
    let mut hidden = vec![false; n];
    let mut counts = vec![0usize; n];
    let mut active_fold: Option<(usize, u8)> = None;

    for (idx, lvl_opt) in heading_levels.iter().enumerate() {
        if let Some((fold_idx, fold_lvl)) = active_fold {
            if let Some(lvl) = lvl_opt {
                if *lvl <= fold_lvl {
                    active_fold = None;
                } else {
                    hidden[idx] = true;
                    counts[fold_idx] += 1;
                    continue;
                }
            } else {
                hidden[idx] = true;
                counts[fold_idx] += 1;
                continue;
            }
        }
        if let Some(lvl) = lvl_opt {
            if *lvl <= 3 && folded_indices.contains(&idx) {
                active_fold = Some((idx, *lvl));
            }
        }
    }

    (hidden, counts)
}

#[allow(clippy::too_many_arguments)]
fn render_markdown_preview_inner(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    today: SimpleDate,
    body: &str,
    font_size: f32,
    heading_serif: bool,
    resolved_titles: &HashSet<String>,
    copied_code_hash: Option<u64>,
    vault_dir: &Path,
    image_cache: &mut ImageTextureCache,
    embedded_boards: &HashMap<String, CollectionDoc>,
    available_boards: &[(String, String)],
    embedded_notes: &HashMap<String, EmbeddedNoteData>,
    visited: &mut HashSet<String>,
    depth: usize,
) -> Option<PreviewAction> {
    let s = strings(lang);
    let blocks = parse_blocks_cached(body);
    let mut action: Option<PreviewAction> = None;
    let body_sz = font_size.clamp(7.5, 20.0);

    let heading_levels: Vec<Option<u8>> = blocks
        .iter()
        .map(|b| match b {
            Block::Heading { level, .. } => Some(*level),
            _ => None,
        })
        .collect();
    let mut seen_heading_counts: HashMap<String, usize> = HashMap::new();
    let mut heading_keys: Vec<Option<String>> = vec![None; blocks.len()];
    let mut heading_plains: Vec<Option<String>> = vec![None; blocks.len()];
    for (idx, b) in blocks.iter().enumerate() {
        if let Block::Heading { level, spans } = b {
            let mut plain = String::new();
            for sp in spans {
                match sp {
                    Span::Text { text, .. } => plain.push_str(text),
                    Span::WikiLink { display, .. } => plain.push_str(display),
                    Span::LineBreak => plain.push(' '),
                }
            }
            let norm = plain.trim().to_lowercase();
            let occ = seen_heading_counts.entry(norm.clone()).or_insert(0);
            *occ += 1;
            heading_keys[idx] = Some(format!("{level}:{norm}:{}", *occ));
            heading_plains[idx] = Some(norm);
        }
    }

    let fold_state_id = ui.scope_id().with("md_preview_folded_headings");
    let mut folded_keys: HashSet<String> = ui
        .ctx()
        .data(|d| d.get_temp::<HashSet<String>>(fold_state_id))
        .unwrap_or_default();
    let mut fold_changed = false;

    if let Some(jump) = crate::ui::command_palette::peek_heading_jump(ui.ctx()) {
        let jump_low = jump.text.trim().to_lowercase();
        if let Some(target_idx) = heading_plains
            .iter()
            .position(|p| p.as_deref() == Some(jump_low.as_str()))
        {
            if let Some(target_lvl) = heading_levels[target_idx] {
                for i in (0..target_idx).rev() {
                    if let Some(lvl) = heading_levels[i] {
                        if lvl < target_lvl {
                            if let Some(ref k) = heading_keys[i] {
                                if folded_keys.remove(k) {
                                    fold_changed = true;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    let folded_indices: HashSet<usize> = heading_keys
        .iter()
        .enumerate()
        .filter_map(|(idx, k)| k.as_ref().filter(|s| folded_keys.contains(*s)).map(|_| idx))
        .collect();
    let (hidden_blocks, hidden_counts) =
        compute_folded_block_mask(&heading_levels, &folded_indices);

    for (b_idx, block) in blocks.iter().enumerate() {
        if hidden_blocks[b_idx] {
            continue;
        }
        match block {
            Block::Heading { level, spans } => {
                if b_idx > 0 {
                    ui.add_space(match level {
                        1 => (body_sz * 0.85).max(5.0),
                        2 => (body_sz * 0.65).max(4.0),
                        _ => (body_sz * 0.4).max(3.0),
                    });
                }
                let heading_top = ui.cursor().top();
                let size = match level {
                    1 => body_sz * 1.55,
                    2 => body_sz * 1.28,
                    3 => body_sz * 1.12,
                    _ => body_sz * 1.03,
                };
                if *level <= 3 {
                    let is_folded = heading_keys[b_idx]
                        .as_ref()
                        .is_some_and(|k| folded_keys.contains(k));
                    let mut toggle_fold = false;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 4.0;
                        let (ir, iresp) = ui.allocate_exact_size(
                            vec2(16.0, (size * 1.22).max(18.0)),
                            Sense::click(),
                        );
                        draw_icon(
                            ui.painter(),
                            Rect::from_center_size(ir.center(), vec2(11.0, 11.0)),
                            if is_folded {
                                Icon::ChevronRight
                            } else {
                                Icon::ChevronDown
                            },
                            if iresp.hovered() {
                                p.accent_text
                            } else {
                                p.text_muted
                            },
                        );
                        if iresp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(match lang {
                                Lang::Ru => "Свернуть / Развернуть раздел",
                                Lang::En => "Collapse / Expand section",
                            })
                            .clicked()
                        {
                            toggle_fold = true;
                        }
                        render_spans(
                            ui,
                            p,
                            spans,
                            size,
                            *level,
                            heading_serif,
                            false,
                            p.text_primary,
                            resolved_titles,
                            &mut action,
                        );
                        if is_folded && hidden_counts[b_idx] > 0 {
                            let tip = if matches!(lang, Lang::Ru) {
                                format!("Показать скрытые блоки ({})", hidden_counts[b_idx])
                            } else {
                                format!("Show {} hidden blocks", hidden_counts[b_idx])
                            };
                            let badge = ui.add(
                                egui::Button::new(
                                    egui::RichText::new(format!("· {}", hidden_counts[b_idx]))
                                        .font(font_body(11.0))
                                        .color(with_alpha(p.text_muted, 0.72)),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(4))
                                .min_size(vec2(0.0, 16.0)),
                            );
                            if badge
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(tip)
                                .clicked()
                            {
                                toggle_fold = true;
                            }
                        }
                    });
                    if toggle_fold {
                        if let Some(ref k) = heading_keys[b_idx] {
                            if !folded_keys.remove(k) {
                                folded_keys.insert(k.clone());
                            }
                            fold_changed = true;
                        }
                    }
                } else {
                    render_spans(
                        ui,
                        p,
                        spans,
                        size,
                        *level,
                        heading_serif,
                        false,
                        p.text_primary,
                        resolved_titles,
                        &mut action,
                    );
                }
                if let Some(jump) = crate::ui::command_palette::peek_heading_jump(ui.ctx()) {
                    let mut plain = String::new();
                    for sp in spans {
                        match sp {
                            Span::Text { text, .. } => plain.push_str(text),
                            Span::WikiLink { display, .. } => plain.push_str(display),
                            Span::LineBreak => plain.push(' '),
                        }
                    }
                    if plain.trim().to_lowercase() == jump.text.trim().to_lowercase() {
                        let target_r = Rect::from_min_size(
                            pos2(ui.cursor().left(), heading_top),
                            vec2(ui.available_width().max(60.0), 32.0),
                        );
                        ui.scroll_to_rect(target_r, Some(egui::Align::TOP));
                        crate::ui::command_palette::clear_heading_jump(ui.ctx());
                    }
                }
                ui.add_space(4.0);
            }
            Block::Paragraph(spans) => {
                render_spans(
                    ui,
                    p,
                    spans,
                    body_sz,
                    0,
                    heading_serif,
                    false,
                    p.text_primary,
                    resolved_titles,
                    &mut action,
                );
                ui.add_space(8.0);
            }
            Block::Quote(spans) => {
                let quote_max_w = (ui.available_width() - 30.0).max(80.0);
                let mut frame = egui::Frame::NONE
                    .fill(p.bg_elevated)
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin {
                        left: 16,
                        right: 14,
                        top: 9,
                        bottom: 9,
                    })
                    .begin(ui);
                frame.content_ui.set_width(quote_max_w);
                frame.content_ui.set_max_width(quote_max_w);
                render_spans(
                    &mut frame.content_ui,
                    p,
                    spans,
                    (body_sz - 0.5).max(13.0),
                    0,
                    heading_serif,
                    true,
                    p.text_secondary,
                    resolved_titles,
                    &mut action,
                );
                let resp = frame.end(ui);
                let bar = Rect::from_min_max(
                    pos2(resp.rect.left(), resp.rect.top() + 3.0),
                    pos2(resp.rect.left() + 3.0, resp.rect.bottom() - 3.0),
                );
                ui.painter()
                    .rect_filled(bar, CornerRadius::same(2), p.accent);
                ui.add_space(8.0);
            }
            Block::ListItem {
                ordered_num,
                task,
                depth,
                spans,
            } => {
                let indent = (*depth as f32) * 18.0;
                ui.horizontal_top(|ui| {
                    ui.add_space(indent);
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if let Some((task_idx, checked)) = *task {
                        let (chk_rect, chk_resp) =
                            ui.allocate_exact_size(vec2(17.0, 21.0), Sense::click());
                        let box_rect = Rect::from_center_size(chk_rect.center(), vec2(15.0, 15.0));
                        let chk_t = anim_bool_eased(
                            ui.ctx(),
                            ui.make_persistent_id(("md_task_chk", task_idx)),
                            checked,
                            0.15,
                        );
                        let hov_t = anim_bool_eased(
                            ui.ctx(),
                            ui.make_persistent_id(("md_task_hov", task_idx)),
                            chk_resp.hovered(),
                            0.10,
                        );
                        let unchecked_bg = lerp_color(p.bg_input, p.bg_hover, hov_t);
                        let fill_col = lerp_color(unchecked_bg, p.accent, chk_t);
                        ui.painter()
                            .rect_filled(box_rect, CornerRadius::same(4), fill_col);
                        if chk_t < 0.99 {
                            let border_base = lerp_color(p.border_strong, p.accent, hov_t * 0.85);
                            ui.painter().rect_stroke(
                                box_rect,
                                CornerRadius::same(4),
                                Stroke::new(1.2_f32, with_alpha(border_base, 1.0 - chk_t)),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if chk_t > 0.05 {
                            let pop = ease_out_back(chk_t).max(0.1);
                            draw_icon(
                                ui.painter(),
                                Rect::from_center_size(
                                    box_rect.center(),
                                    vec2(11.0 * pop, 11.0 * pop),
                                ),
                                Icon::Check,
                                with_alpha(p.accent_on_fill, chk_t),
                            );
                        }
                        if chk_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            action = Some(PreviewAction::ToggleTask(task_idx));
                        }
                        let raw_task = spans_plain_text(spans);
                        let parsed_meta = parse_inline_task_meta(&raw_task, today);
                        let text_col = if checked {
                            p.text_muted
                        } else {
                            p.text_primary
                        };
                        let mut adjusted_spans = strip_task_meta_tokens_from_spans(spans, today);
                        if checked {
                            for sp in &mut adjusted_spans {
                                if let Span::Text { strike, .. } = sp {
                                    *strike = true;
                                }
                            }
                        }
                        let send_btn_w = 24.0;
                        let text_w = (ui.available_width() - send_btn_w - 6.0).max(80.0);
                        ui.vertical(|ui| {
                            ui.set_width(text_w);
                            ui.set_max_width(text_w);
                            render_spans(
                                ui,
                                p,
                                &adjusted_spans,
                                body_sz,
                                0,
                                heading_serif,
                                false,
                                text_col,
                                resolved_titles,
                                &mut action,
                            );
                            if parsed_meta.due_date.is_some() || parsed_meta.priority.is_some() {
                                ui.add_space(2.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
                                    if let Some(ref due) = parsed_meta.due_date {
                                        let due_d = SimpleDate::parse_iso(due);
                                        let overdue = !checked && due_d.is_some_and(|d| d < today);
                                        let is_today = due_d == Some(today);
                                        let (bg, fg) = if overdue {
                                            (p.danger_soft, p.danger)
                                        } else if is_today {
                                            (p.warning_soft, p.warning)
                                        } else {
                                            (p.accent_soft, p.accent_text)
                                        };
                                        render_task_badge(
                                            ui,
                                            Some(Icon::CalendarDays),
                                            due,
                                            bg,
                                            fg,
                                        );
                                    }
                                    if let Some(prio) = parsed_meta.priority {
                                        let (lbl, bg, fg) = match prio {
                                            TaskPriority::High => {
                                                ("!High", p.danger_soft, p.danger)
                                            }
                                            TaskPriority::Medium => {
                                                ("!Med", p.warning_soft, p.warning)
                                            }
                                            TaskPriority::Low => {
                                                ("!Low", p.bg_elevated, p.text_muted)
                                            }
                                        };
                                        render_task_badge(ui, None, lbl, bg, fg);
                                    }
                                });
                            }
                        });

                        let (b_rect, b_resp) =
                            ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                        let b_hov = b_resp.hovered();
                        if b_hov {
                            ui.painter()
                                .rect_filled(b_rect, CornerRadius::same(5), p.bg_hover);
                        }
                        draw_icon(
                            ui.painter(),
                            Rect::from_center_size(b_rect.center(), vec2(12.5, 12.5)),
                            Icon::Board,
                            if b_hov { p.accent_text } else { p.text_muted },
                        );
                        let pop_id = ui.make_persistent_id(("task_to_board_pop", task_idx));
                        let b_resp = b_resp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(s.task_send_board_tip);
                        egui::Popup::from_toggle_button_response(&b_resp)
                            .id(pop_id)
                            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
                            .show(|ui| {
                                ui.set_min_width(230.0);
                                if available_boards.is_empty() {
                                    ui.label(
                                        egui::RichText::new(s.task_no_boards)
                                            .font(font_body(12.0))
                                            .color(p.text_muted),
                                    );
                                } else {
                                    for (bpath, btitle) in available_boards {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 5.0;
                                            let title_show = if btitle.trim().is_empty() {
                                                vault_file_stem(bpath)
                                            } else {
                                                btitle.trim()
                                            };
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(title_show)
                                                        .font(font_medium(12.0))
                                                        .color(p.text_primary),
                                                )
                                                .truncate(),
                                            );
                                            ui.with_layout(
                                                egui::Layout::right_to_left(egui::Align::Center),
                                                |ui| {
                                                    if task_pop_btn(
                                                        ui,
                                                        p,
                                                        s.task_move_to_board,
                                                        true,
                                                    )
                                                    .clicked()
                                                    {
                                                        action =
                                                            Some(PreviewAction::SendTaskToBoard {
                                                                task_idx,
                                                                board_path: bpath.clone(),
                                                                move_task: true,
                                                            });
                                                        ui.close();
                                                    }
                                                    if task_pop_btn(
                                                        ui,
                                                        p,
                                                        s.task_copy_to_board,
                                                        false,
                                                    )
                                                    .clicked()
                                                    {
                                                        action =
                                                            Some(PreviewAction::SendTaskToBoard {
                                                                task_idx,
                                                                board_path: bpath.clone(),
                                                                move_task: false,
                                                            });
                                                        ui.close();
                                                    }
                                                },
                                            );
                                        });
                                        ui.add_space(2.0);
                                    }
                                }
                            });
                    } else {
                        let marker = match ordered_num {
                            Some(n) => format!("{n}."),
                            None => "•".to_string(),
                        };
                        let (m_rect, _) = ui.allocate_exact_size(vec2(16.0, 21.0), Sense::hover());
                        let g = ui.painter().layout_no_wrap(
                            marker,
                            font_semibold((body_sz - 0.5).max(13.0)),
                            p.accent_text,
                        );
                        ui.painter().galley(
                            pos2(m_rect.left() + 2.0, m_rect.top() + 2.0),
                            g,
                            p.accent_text,
                        );
                        let text_w = ui.available_width().max(80.0);
                        ui.vertical(|ui| {
                            ui.set_width(text_w);
                            ui.set_max_width(text_w);
                            render_spans(
                                ui,
                                p,
                                spans,
                                body_sz,
                                0,
                                heading_serif,
                                false,
                                p.text_primary,
                                resolved_titles,
                                &mut action,
                            );
                        });
                    }
                });
                ui.add_space(4.0);
            }
            Block::Code {
                lang: code_lang,
                code,
            } => {
                if code_lang.trim().eq_ignore_ascii_case("secret") {
                    let block = krono_core::crypto::parse_secret_block(code);
                    let s = strings(lang);
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.accent))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::Lock, p.accent_text);
                                let hdr = block.title.as_deref().unwrap_or(s.secret_card_title);
                                ui.label(
                                    egui::RichText::new(hdr)
                                        .font(font_semibold(13.0))
                                        .color(p.text_primary),
                                );
                            });
                            ui.add_space(6.0);
                            for (e_idx, entry) in block.entries.iter().enumerate() {
                                let reveal_id =
                                    ui.make_persistent_id(("secret_reveal", depth, b_idx, e_idx));
                                let revealed = ui
                                    .ctx()
                                    .data(|d| d.get_temp::<bool>(reveal_id).unwrap_or(false));
                                ui.horizontal(|ui| {
                                    ui.label(
                                        egui::RichText::new(format!("{}:", entry.label))
                                            .font(font_medium(12.0))
                                            .color(p.text_muted),
                                    );
                                    let shown_val = if entry.sensitive && !revealed {
                                        "••••••••".to_string()
                                    } else {
                                        entry.value.clone()
                                    };
                                    ui.label(
                                        egui::RichText::new(shown_val)
                                            .font(font_mono(12.0))
                                            .color(p.text_primary),
                                    );
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if crate::ui::components::icon_button(
                                                ui,
                                                p,
                                                Icon::Copy,
                                                s.copy_btn,
                                                false,
                                            )
                                            .clicked()
                                            {
                                                action = Some(PreviewAction::CopySecret(
                                                    entry.value.clone(),
                                                ));
                                            }
                                            if entry.sensitive {
                                                let eye_icon =
                                                    if revealed { Icon::EyeOff } else { Icon::Eye };
                                                let eye_tip = if revealed {
                                                    s.secret_hide
                                                } else {
                                                    s.secret_show
                                                };
                                                if crate::ui::components::icon_button(
                                                    ui, p, eye_icon, eye_tip, revealed,
                                                )
                                                .clicked()
                                                {
                                                    ui.ctx().data_mut(|d| {
                                                        d.insert_temp(reveal_id, !revealed)
                                                    });
                                                }
                                            }
                                        },
                                    );
                                });
                            }
                        });
                    ui.add_space(4.0);
                    continue;
                }
                let s = strings(lang);
                let code_hash = hash_str(code);
                let just_copied = copied_code_hash == Some(code_hash);
                egui::Frame::NONE
                    .fill(p.bg_code)
                    .stroke(Stroke::new(1.0_f32, p.border_hairline))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::symmetric(14, 10))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            let header_lbl = if code_lang.is_empty() {
                                "code"
                            } else {
                                code_lang.as_str()
                            };
                            ui.label(
                                egui::RichText::new(header_lbl)
                                    .font(font_mono(11.5))
                                    .color(p.text_muted),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let btn_lbl = if just_copied {
                                        s.copied_btn
                                    } else {
                                        s.copy_btn
                                    };
                                    let fg = if just_copied {
                                        p.success
                                    } else {
                                        p.text_secondary
                                    };
                                    let g = ui.painter().layout_no_wrap(
                                        btn_lbl.to_string(),
                                        font_medium(11.5),
                                        fg,
                                    );
                                    let (brect, bresp) = ui.allocate_exact_size(
                                        vec2(g.size().x + 24.0, 22.0),
                                        Sense::click(),
                                    );
                                    if bresp.hovered() {
                                        ui.painter().rect_filled(
                                            brect,
                                            CornerRadius::same(5),
                                            p.bg_hover,
                                        );
                                    }
                                    let ir = Rect::from_center_size(
                                        pos2(brect.left() + 10.0, brect.center().y),
                                        vec2(12.0, 12.0),
                                    );
                                    draw_icon(
                                        ui.painter(),
                                        ir,
                                        if just_copied { Icon::Check } else { Icon::Copy },
                                        fg,
                                    );
                                    ui.painter().galley(
                                        pos2(
                                            brect.left() + 19.0,
                                            brect.center().y - g.size().y * 0.5,
                                        ),
                                        g,
                                        fg,
                                    );
                                    if bresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                        action = Some(PreviewAction::CopyCode(code.clone()));
                                    }
                                },
                            );
                        });
                        ui.add_space(6.0);
                        egui::ScrollArea::horizontal()
                            .id_salt(("code_block", depth, b_idx))
                            .show(ui, |ui| {
                                let code_sz = (body_sz - 1.5).clamp(9.0, 14.5);
                                let job = highlight_code_cached(
                                    code.trim_end_matches('\n'),
                                    code_lang,
                                    code_sz,
                                    p,
                                );
                                ui.label((*job).clone());
                            });
                    });
                ui.add_space(10.0);
            }
            Block::Table {
                headers,
                alignments,
                rows,
            } => {
                render_md_table(
                    ui,
                    p,
                    b_idx,
                    headers,
                    alignments,
                    rows,
                    body_sz,
                    heading_serif,
                    resolved_titles,
                    &mut action,
                );
                ui.add_space(10.0);
            }
            Block::Rule => {
                ui.add_space(6.0);
                hairline_h(ui, p);
                ui.add_space(10.0);
            }
            Block::Image { path, alt } => {
                let s = strings(lang);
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
                    let is_ru = matches!(lang, Lang::Ru);
                    resp.context_menu(|ui| {
                        if ui
                            .button(if is_ru {
                                "Открыть полностью"
                            } else {
                                "Open full size"
                            })
                            .clicked()
                        {
                            action = Some(PreviewAction::OpenImage(path.clone()));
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
                            let _ =
                                crate::ui::image_cache::copy_image_to_clipboard(vault_dir, path);
                            ui.close();
                        }
                    });
                    if resp.on_hover_cursor(CursorIcon::ZoomIn).clicked() {
                        action = Some(PreviewAction::OpenImage(path.clone()));
                    }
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
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border_hairline))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::Image, p.text_muted);
                                ui.label(
                                    egui::RichText::new(format!("{}: {path}", s.image_not_found))
                                        .font(font_mono(11.5))
                                        .color(p.text_muted),
                                );
                            });
                        });
                }
                ui.add_space(10.0);
            }
            Block::EmbeddedBoard { target } => {
                let s = strings(lang);
                if let Some((board_path, doc)) = resolve_embedded_board(target, embedded_boards) {
                    let mut board_acts = Vec::new();
                    let salt = format!("pv_{b_idx}");
                    render_embedded_board_widget(
                        ui,
                        p,
                        lang,
                        board_path,
                        doc,
                        &salt,
                        &mut board_acts,
                    );
                    if let Some(first) = board_acts.into_iter().next() {
                        action = Some(PreviewAction::EmbeddedBoard(first));
                    }
                } else {
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border_hairline))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::Board, p.text_muted);
                                ui.label(
                                    egui::RichText::new(format!(
                                        "{}: {target}",
                                        s.embedded_board_missing
                                    ))
                                    .font(font_mono(11.5))
                                    .color(p.text_muted),
                                );
                            });
                        });
                }
                ui.add_space(10.0);
            }
            Block::EmbeddedNote { target, alias } => {
                let s = strings(lang);
                if let Some(note) = resolve_embedded_note(target, embedded_notes) {
                    let display_title = alias.as_deref().unwrap_or(&note.title);
                    match check_transclusion_guard(&note.path, visited, depth) {
                        TransclusionGuard::Cycle => {
                            egui::Frame::NONE
                                .fill(p.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, p.warning))
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(10, 7))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui
                                            .allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                        draw_icon(ui.painter(), ir, Icon::Alert, p.warning);
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{}: {display_title}",
                                                s.embed_note_cycle
                                            ))
                                            .font(font_body(12.0))
                                            .color(p.text_secondary),
                                        );
                                    });
                                });
                        }
                        TransclusionGuard::MaxDepth => {
                            let link_resp = ui
                                .add(
                                    egui::Button::new(
                                        egui::RichText::new(format!(
                                            "{}: {display_title}",
                                            s.embed_note_open
                                        ))
                                        .font(font_medium(12.5))
                                        .color(p.accent_text),
                                    )
                                    .fill(p.bg_elevated)
                                    .stroke(Stroke::new(1.0_f32, p.border_hairline))
                                    .corner_radius(CornerRadius::same(7)),
                                )
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if link_resp.clicked() {
                                action = Some(PreviewAction::NavigateWikilink(note.path.clone()));
                            }
                        }
                        TransclusionGuard::Allowed => {
                            let key = note.path.to_lowercase();
                            visited.insert(key.clone());
                            let frame_resp = egui::Frame::NONE
                                .fill(p.bg_elevated)
                                .stroke(Stroke::new(1.0_f32, p.border_hairline))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin {
                                    left: 14,
                                    right: 12,
                                    top: 9,
                                    bottom: 10,
                                })
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui
                                            .allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                        draw_icon(ui.painter(), ir, Icon::Document, p.accent_text);
                                        let title_resp = ui
                                            .add(
                                                egui::Label::new(
                                                    egui::RichText::new(display_title)
                                                        .font(font_medium(13.0))
                                                        .color(p.accent_text),
                                                )
                                                .sense(Sense::click()),
                                            )
                                            .on_hover_cursor(CursorIcon::PointingHand);
                                        if title_resp.clicked() {
                                            action = Some(PreviewAction::NavigateWikilink(
                                                note.path.clone(),
                                            ));
                                        }
                                    });
                                    ui.add_space(5.0);
                                    hairline_h(ui, p);
                                    ui.add_space(6.0);
                                    if let Some(inner_act) = render_markdown_preview_inner(
                                        ui,
                                        p,
                                        lang,
                                        today,
                                        &note.body,
                                        (body_sz - 0.5).max(9.5),
                                        heading_serif,
                                        resolved_titles,
                                        copied_code_hash,
                                        vault_dir,
                                        image_cache,
                                        embedded_boards,
                                        available_boards,
                                        embedded_notes,
                                        visited,
                                        depth + 1,
                                    ) {
                                        action = Some(inner_act);
                                    }
                                });
                            let accent_bar = Rect::from_min_max(
                                pos2(
                                    frame_resp.response.rect.left(),
                                    frame_resp.response.rect.top() + 4.0,
                                ),
                                pos2(
                                    frame_resp.response.rect.left() + 3.0,
                                    frame_resp.response.rect.bottom() - 4.0,
                                ),
                            );
                            ui.painter()
                                .rect_filled(accent_bar, CornerRadius::same(2), p.accent);
                            visited.remove(&key);
                        }
                    }
                } else {
                    let resp = egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0_f32, p.border_hairline))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::Document, p.text_muted);
                                let lbl = ui
                                    .add(
                                        egui::Label::new(
                                            egui::RichText::new(format!(
                                                "{}: {target}",
                                                s.embed_note_missing
                                            ))
                                            .font(font_mono(11.5))
                                            .color(p.text_muted),
                                        )
                                        .sense(Sense::click()),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand);
                                if lbl.clicked() {
                                    action = Some(PreviewAction::NavigateWikilink(target.clone()));
                                }
                            });
                        });
                    let _ = resp;
                }
                ui.add_space(10.0);
            }
        }
    }

    if fold_changed {
        ui.ctx()
            .data_mut(|d| d.insert_temp(fold_state_id, folded_keys));
    }

    action
}

#[allow(clippy::too_many_arguments)]
fn spans_char_len(spans: &[Span]) -> usize {
    spans
        .iter()
        .map(|sp| match sp {
            Span::Text { text, .. } => text.chars().count(),
            Span::WikiLink { display, .. } => display.chars().count(),
            Span::LineBreak => 0,
        })
        .sum()
}

fn is_html_br(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.eq_ignore_ascii_case("<br>")
        || trimmed.eq_ignore_ascii_case("<br/>")
        || trimmed.eq_ignore_ascii_case("<br />")
}

/// Renders a single markdown table cell string inline using the preview span renderer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_inline_markdown_cell(
    ui: &mut Ui,
    p: &ThemePalette,
    raw_cell: &str,
    font_size: f32,
    heading_level: u8,
    heading_serif: bool,
    default_color: Color32,
    resolved_titles: &HashSet<String>,
) {
    let mut spans = Vec::new();
    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut current_url: Option<String> = None;
    let parser = Parser::new_ext(raw_cell, Options::ENABLE_STRIKETHROUGH);
    for ev in parser {
        match ev {
            Event::Start(Tag::Strong) => bold = true,
            Event::End(TagEnd::Strong) => bold = false,
            Event::Start(Tag::Emphasis) => italic = true,
            Event::End(TagEnd::Emphasis) => italic = false,
            Event::Start(Tag::Strikethrough) => strike = true,
            Event::End(TagEnd::Strikethrough) => strike = false,
            Event::Start(Tag::Link { dest_url, .. }) => {
                current_url = Some(dest_url.to_string());
            }
            Event::End(TagEnd::Link) => current_url = None,
            Event::Text(t) => spans.push(Span::Text {
                text: t.to_string(),
                bold,
                italic,
                strike,
                code: false,
                url: current_url.clone(),
            }),
            Event::Code(t) => spans.push(Span::Text {
                text: t.to_string(),
                bold: false,
                italic: false,
                strike,
                code: true,
                url: None,
            }),
            Event::SoftBreak | Event::HardBreak => spans.push(Span::LineBreak),
            Event::InlineHtml(html) | Event::Html(html) if is_html_br(&html) => {
                spans.push(Span::LineBreak);
            }
            _ => {}
        }
    }
    let spans = split_wikilink_spans(spans);
    let mut dummy_action = None;
    render_spans(
        ui,
        p,
        &spans,
        font_size,
        heading_level,
        heading_serif,
        false,
        default_color,
        resolved_titles,
        &mut dummy_action,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_md_table(
    ui: &mut Ui,
    p: &ThemePalette,
    b_idx: usize,
    headers: &[Vec<Span>],
    alignments: &[Alignment],
    rows: &[Vec<Vec<Span>>],
    body_sz: f32,
    heading_serif: bool,
    resolved_titles: &HashSet<String>,
    action: &mut Option<PreviewAction>,
) {
    let col_count = headers
        .len()
        .max(rows.iter().map(|r| r.len()).max().unwrap_or(0))
        .max(1);
    let mut max_chars = vec![4usize; col_count];
    for (c, cell) in headers.iter().enumerate() {
        max_chars[c] = max_chars[c].max(spans_char_len(cell));
    }
    for row in rows {
        for (c, cell) in row.iter().enumerate() {
            if c < col_count {
                max_chars[c] = max_chars[c].max(spans_char_len(cell));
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
        // Weight by sqrt(clamped_chars) so long text columns get proportionally more space
        // without starving short metadata columns.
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

    let cell_align = |c: usize| -> egui::Align {
        match alignments.get(c).copied().unwrap_or(Alignment::None) {
            Alignment::Center => egui::Align::Center,
            Alignment::Right => egui::Align::Max,
            Alignment::Left | Alignment::None => egui::Align::Min,
        }
    };

    let mut draw_table = |ui: &mut Ui| {
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_width(table_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                if !headers.is_empty() {
                    let bg_slot = ui.painter().add(egui::Shape::Noop);
                    let row_resp = ui
                        .horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (c, &col_w) in col_widths.iter().enumerate() {
                                ui.allocate_ui_with_layout(
                                    vec2(col_w, 0.0),
                                    egui::Layout::top_down(cell_align(c)),
                                    |ui| {
                                        egui::Frame::NONE
                                            .inner_margin(Margin::symmetric(
                                                (pad_x).round().clamp(-128.0, 127.0) as i8,
                                                (pad_y).round().clamp(-128.0, 127.0) as i8,
                                            ))
                                            .show(ui, |ui| {
                                                let inner_w = (col_w - pad_x * 2.0).max(20.0);
                                                ui.set_width(inner_w);
                                                ui.set_max_width(inner_w);
                                                if let Some(cell) = headers.get(c) {
                                                    render_spans(
                                                        ui,
                                                        p,
                                                        cell,
                                                        (body_sz * 0.92).max(7.0),
                                                        3,
                                                        heading_serif,
                                                        false,
                                                        p.text_primary,
                                                        resolved_titles,
                                                        action,
                                                    );
                                                }
                                            });
                                    },
                                );
                            }
                        })
                        .response;
                    let r = Rect::from_min_size(
                        row_resp.rect.min,
                        vec2(table_w, row_resp.rect.height()),
                    );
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
                    ui.painter().line_segment(
                        [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                        Stroke::new(1.0_f32, p.border_subtle),
                    );
                    let mut x = r.left();
                    for &col_w in col_widths.iter().take(col_count.saturating_sub(1)) {
                        x += col_w;
                        ui.painter().line_segment(
                            [pos2(x, r.top()), pos2(x, r.bottom())],
                            Stroke::new(1.0_f32, p.border_subtle),
                        );
                    }
                }

                for (r_idx, row) in rows.iter().enumerate() {
                    let bg_slot = ui.painter().add(egui::Shape::Noop);
                    let row_resp = ui
                        .horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (c, &col_w) in col_widths.iter().enumerate() {
                                ui.allocate_ui_with_layout(
                                    vec2(col_w, 0.0),
                                    egui::Layout::top_down(cell_align(c)),
                                    |ui| {
                                        egui::Frame::NONE
                                            .inner_margin(Margin::symmetric(
                                                (pad_x).round().clamp(-128.0, 127.0) as i8,
                                                (pad_y).round().clamp(-128.0, 127.0) as i8,
                                            ))
                                            .show(ui, |ui| {
                                                let inner_w = (col_w - pad_x * 2.0).max(20.0);
                                                ui.set_width(inner_w);
                                                ui.set_max_width(inner_w);
                                                if let Some(cell) = row.get(c) {
                                                    render_spans(
                                                        ui,
                                                        p,
                                                        cell,
                                                        (body_sz * 0.95).max(7.0),
                                                        0,
                                                        heading_serif,
                                                        false,
                                                        p.text_secondary,
                                                        resolved_titles,
                                                        action,
                                                    );
                                                }
                                            });
                                    },
                                );
                            }
                        })
                        .response;
                    let r = Rect::from_min_size(
                        row_resp.rect.min,
                        vec2(table_w, row_resp.rect.height()),
                    );
                    if r_idx % 2 == 1 {
                        ui.painter().set(
                            bg_slot,
                            egui::Shape::rect_filled(
                                r,
                                CornerRadius::ZERO,
                                with_alpha(p.bg_hover, 0.25),
                            ),
                        );
                    }
                    if r_idx + 1 < rows.len() {
                        ui.painter().line_segment(
                            [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                            Stroke::new(1.0_f32, p.border_hairline),
                        );
                    }
                    let mut x = r.left();
                    for &col_w in col_widths.iter().take(col_count.saturating_sub(1)) {
                        x += col_w;
                        ui.painter().line_segment(
                            [pos2(x, r.top()), pos2(x, r.bottom())],
                            Stroke::new(1.0_f32, p.border_hairline),
                        );
                    }
                }
            });
    };

    if needs_h_scroll {
        egui::ScrollArea::horizontal()
            .id_salt(("md_table_scroll", b_idx))
            .show(ui, draw_table);
    } else {
        draw_table(ui);
    }
}

#[allow(clippy::too_many_arguments)] // Internal UI text-span renderer
fn render_spans(
    ui: &mut Ui,
    p: &ThemePalette,
    spans: &[Span],
    font_size: f32,
    heading_level: u8,
    heading_serif: bool,
    force_italic: bool,
    default_color: Color32,
    resolved_titles: &HashSet<String>,
    action: &mut Option<PreviewAction>,
) {
    let has_wikilinks = spans.iter().any(|s| matches!(s, Span::WikiLink { .. }));
    let wrap_w = ui.available_width().max(60.0);
    if !has_wikilinks {
        let has_url = spans
            .iter()
            .any(|s| matches!(s, Span::Text { url: Some(_), .. }));
        let (job, hit_active) = build_spans_job(
            spans,
            font_size,
            heading_level,
            heading_serif,
            force_italic,
            default_color,
            wrap_w,
            p,
        );
        let resp = if has_url {
            let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
            if resp.clicked() {
                if let Some(url) = spans.iter().find_map(|s| match s {
                    Span::Text { url: Some(u), .. } => Some(u.clone()),
                    _ => None,
                }) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
            resp
        } else {
            ui.add(egui::Label::new(job).wrap().selectable(true))
        };
        if hit_active {
            let should_scroll = PREVIEW_FIND_CTX.with(|cell| {
                cell.borrow_mut().as_mut().is_some_and(|st| {
                    if st.scroll_pending && !st.scrolled {
                        st.scrolled = true;
                        true
                    } else {
                        false
                    }
                })
            });
            if should_scroll {
                resp.scroll_to_me(Some(egui::Align::Center));
            }
        }
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.set_max_width(wrap_w);
        ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
        for sp in spans {
            match sp {
                Span::WikiLink { target, display } => {
                    let exists = resolved_titles.contains(&target.to_lowercase());
                    let fg = if exists {
                        p.accent_text
                    } else {
                        p.text_secondary
                    };
                    let bg = if exists { p.accent_soft } else { p.bg_hover };
                    let mut job = LayoutJob::single_section(
                        display.clone(),
                        TextFormat {
                            font_id: font_medium(font_size),
                            color: fg,
                            ..Default::default()
                        },
                    );
                    job.wrap = egui::text::TextWrapping {
                        max_width: (wrap_w - 12.0).max(40.0),
                        max_rows: 1,
                        break_anywhere: false,
                        overflow_character: Some('…'),
                    };
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(g.size().x + 8.0, font_size * 1.38),
                        Sense::click(),
                    );
                    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
                    if !exists {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0_f32, p.border_hairline),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.painter().galley(
                        pos2(rect.left() + 4.0, rect.center().y - g.size().y * 0.5),
                        g,
                        fg,
                    );
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() && exists {
                        crate::ui::wikilink_peek::report_wikilink_hover(ui.ctx(), target, rect);
                    }
                    if resp.clicked() {
                        *action = Some(PreviewAction::NavigateWikilink(target.clone()));
                    }
                }
                Span::LineBreak => {
                    ui.end_row();
                }
                Span::Text {
                    text,
                    bold,
                    italic,
                    strike,
                    code,
                    url,
                } => {
                    for chunk in split_into_selectable_phrases(text, 44) {
                        let piece = Span::Text {
                            text: chunk,
                            bold: *bold,
                            italic: *italic,
                            strike: *strike,
                            code: *code,
                            url: url.clone(),
                        };
                        let (job, hit_active) = build_spans_job(
                            &[piece],
                            font_size,
                            heading_level,
                            heading_serif,
                            force_italic,
                            default_color,
                            wrap_w,
                            p,
                        );
                        let resp = if let Some(u) = url {
                            let resp = ui
                                .add(egui::Label::new(job).wrap().sense(Sense::click()))
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if resp.clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(u.clone()));
                            }
                            resp
                        } else {
                            ui.add(egui::Label::new(job).wrap().selectable(true))
                        };
                        if hit_active {
                            let should_scroll = PREVIEW_FIND_CTX.with(|cell| {
                                cell.borrow_mut().as_mut().is_some_and(|st| {
                                    if st.scroll_pending && !st.scrolled {
                                        st.scrolled = true;
                                        true
                                    } else {
                                        false
                                    }
                                })
                            });
                            if should_scroll {
                                resp.scroll_to_me(Some(egui::Align::Center));
                            }
                        }
                    }
                }
            }
        }
    });
}

fn split_into_selectable_phrases(input: &str, max_chunk_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut word = String::new();
    for ch in input.chars() {
        word.push(ch);
        if ch.is_whitespace() {
            if !cur.is_empty() && cur.chars().count() + word.chars().count() > max_chunk_chars {
                out.push(std::mem::take(&mut cur));
            }
            cur.push_str(&word);
            word.clear();
        }
    }
    if !word.is_empty() {
        if !cur.is_empty() && cur.chars().count() + word.chars().count() > max_chunk_chars {
            out.push(std::mem::take(&mut cur));
        }
        cur.push_str(&word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

#[allow(clippy::too_many_arguments)]
fn build_spans_job(
    spans: &[Span],
    font_size: f32,
    heading_level: u8,
    heading_serif: bool,
    force_italic: bool,
    default_color: Color32,
    wrap_width: f32,
    p: &ThemePalette,
) -> (LayoutJob, bool) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let lh = Some((font_size * 1.56).round());
    let mut hit_active = false;

    for sp in spans {
        match sp {
            Span::Text {
                text,
                bold,
                italic,
                strike,
                code,
                url,
            } => {
                let font_id = if *code {
                    font_mono((font_size - 1.5).max(12.0))
                } else if heading_level == 1 {
                    if heading_serif {
                        font_serif_bold(font_size)
                    } else {
                        font_bold(font_size)
                    }
                } else if heading_level == 2 {
                    if heading_serif {
                        font_serif_semibold(font_size)
                    } else {
                        font_semibold(font_size)
                    }
                } else if heading_level >= 3 {
                    font_semibold(font_size)
                } else if *bold {
                    font_bold(font_size)
                } else {
                    font_body(font_size)
                };
                let color = if *code || url.is_some() {
                    p.accent_text
                } else {
                    default_color
                };
                let background = if *code {
                    p.bg_code
                } else {
                    Color32::TRANSPARENT
                };
                let underline = if url.is_some() {
                    Stroke::new(1.0_f32, p.accent_text)
                } else {
                    Stroke::NONE
                };
                let strikethrough = if *strike {
                    Stroke::new(1.0_f32, color)
                } else {
                    Stroke::NONE
                };
                let fmt = TextFormat {
                    font_id,
                    color,
                    background,
                    italics: *italic || force_italic,
                    underline,
                    strikethrough,
                    line_height: lh,
                    ..Default::default()
                };
                let find_query =
                    PREVIEW_FIND_CTX.with(|cell| cell.borrow().as_ref().map(|st| st.query.clone()));
                if let Some(q) = find_query {
                    let ranges = crate::ui::editor_view::find_note_matches_char_ranges(text, &q);
                    if ranges.is_empty() {
                        job.append(text, 0.0, fmt);
                    } else {
                        let char_bytes: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
                        let mut prev_b = 0usize;
                        for (cs, ce) in ranges {
                            let bs = char_bytes.get(cs).copied().unwrap_or(text.len());
                            let be = char_bytes.get(ce).copied().unwrap_or(text.len());
                            if bs > prev_b {
                                job.append(&text[prev_b..bs], 0.0, fmt.clone());
                            }
                            let is_active = PREVIEW_FIND_CTX.with(|cell| {
                                cell.borrow_mut().as_mut().is_some_and(|st| {
                                    let act = st.cur_idx == st.active_idx;
                                    st.cur_idx += 1;
                                    act
                                })
                            });
                            if is_active {
                                hit_active = true;
                            }
                            let mut hl_fmt = fmt.clone();
                            hl_fmt.background = if is_active {
                                with_alpha(p.warning, 0.42)
                            } else {
                                with_alpha(p.warning, 0.22)
                            };
                            job.append(&text[bs..be], 0.0, hl_fmt);
                            prev_b = be;
                        }
                        if prev_b < text.len() {
                            job.append(&text[prev_b..], 0.0, fmt);
                        }
                    }
                } else {
                    job.append(text, 0.0, fmt);
                }
            }
            Span::LineBreak => {
                job.append(
                    "\n",
                    0.0,
                    TextFormat {
                        font_id: font_body(font_size),
                        color: default_color,
                        line_height: lh,
                        ..Default::default()
                    },
                );
            }
            Span::WikiLink { .. } => {}
        }
    }
    (job, hit_active)
}

fn split_wikilink_spans(raw_spans: Vec<Span>) -> Vec<Span> {
    // Coalesce adjacent text spans emitted by pulldown-cmark (which splits `[` / `]` into
    // separate `Event::Text` items) before resolving `[[Target]]` / `[[Target|Alias]]`.
    let mut coalesced: Vec<Span> = Vec::with_capacity(raw_spans.len());
    for sp in raw_spans {
        match (coalesced.last_mut(), sp) {
            (
                Some(Span::Text {
                    text: prev,
                    bold: pb,
                    italic: pi,
                    strike: ps,
                    code: pc,
                    url: pu,
                }),
                Span::Text {
                    text: cur,
                    bold: cb,
                    italic: ci,
                    strike: cs,
                    code: cc,
                    url: cu,
                },
            ) if *pb == cb && *pi == ci && *ps == cs && *pc == cc && *pu == cu && !*pc => {
                prev.push_str(&cur);
            }
            (_, other) => coalesced.push(other),
        }
    }

    let mut out = Vec::with_capacity(coalesced.len());
    for sp in coalesced {
        match sp {
            Span::Text {
                text,
                bold,
                italic,
                strike,
                code,
                url,
            } if !code => {
                push_text_with_wikilinks(&mut out, &text, bold, italic, strike, &url);
            }
            other => out.push(other),
        }
    }
    out
}

/// Splits raw inline text on `[[Target]]` / `[[Target|Alias]]` tokens.
fn push_text_with_wikilinks(
    out: &mut Vec<Span>,
    raw: &str,
    bold: bool,
    italic: bool,
    strike: bool,
    url: &Option<String>,
) {
    let mut rest = raw;
    while let Some(start) = rest.find("[[") {
        let mut before = &rest[..start];
        let after = &rest[start + 2..];
        if let Some(end) = after.find("]]") {
            let inner = after[..end].trim();
            let parsed = if !inner.is_empty() {
                let (target, display) = match inner.split_once('|') {
                    Some((t, a)) => (t.trim(), a.trim()),
                    None => (inner, inner),
                };
                if !target.is_empty() {
                    Some((target, display))
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((target, display)) = parsed {
                if before.ends_with('!') {
                    before = &before[..before.len() - 1];
                }
                if !before.is_empty() {
                    out.push(Span::Text {
                        text: before.to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        url: url.clone(),
                    });
                }
                out.push(Span::WikiLink {
                    target: target.to_string(),
                    display: display.to_string(),
                });
            } else {
                let raw_end = start + 2 + end + 2;
                out.push(Span::Text {
                    text: rest[..raw_end].to_string(),
                    bold,
                    italic,
                    strike,
                    code: false,
                    url: url.clone(),
                });
            }
            rest = &after[end + 2..];
        } else {
            if !before.is_empty() {
                out.push(Span::Text {
                    text: before.to_string(),
                    bold,
                    italic,
                    strike,
                    code: false,
                    url: url.clone(),
                });
            }
            rest = &rest[start..];
            break;
        }
    }
    if !rest.is_empty() {
        out.push(Span::Text {
            text: rest.to_string(),
            bold,
            italic,
            strike,
            code: false,
            url: url.clone(),
        });
    }
}

fn fast_preview_hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

fn parse_blocks_cached(body: &str) -> std::sync::Arc<Vec<Block>> {
    use std::cell::RefCell;
    use std::sync::Arc;
    type Entry = (u64, usize, Arc<Vec<Block>>);
    thread_local! {
        static CACHE: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    }
    let key_h = fast_preview_hash(body);
    let key_len = body.len();
    CACHE.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some(pos) = list
            .iter()
            .position(|(h, l, _)| *h == key_h && *l == key_len)
        {
            let entry = list.remove(pos);
            let blocks = entry.2.clone();
            list.push(entry);
            return blocks;
        }
        let blocks = Arc::new(parse_blocks(body));
        if list.len() >= 16 {
            list.remove(0);
        }
        list.push((key_h, key_len, blocks.clone()));
        blocks
    })
}

fn highlight_code_cached(
    code: &str,
    code_lang: &str,
    code_sz: f32,
    p: &ThemePalette,
) -> std::sync::Arc<egui::text::LayoutJob> {
    use std::cell::RefCell;
    use std::hash::{Hash, Hasher};
    use std::sync::Arc;
    type Entry = (u64, usize, u32, bool, u64, Arc<egui::text::LayoutJob>);
    thread_local! {
        static CODE_CACHE: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    code.hash(&mut h);
    code_lang.hash(&mut h);
    let code_hash = h.finish();
    let mut ph = std::collections::hash_map::DefaultHasher::new();
    p.bg_code.to_array().hash(&mut ph);
    p.text_primary.to_array().hash(&mut ph);
    p.text_muted.to_array().hash(&mut ph);
    p.accent_text.to_array().hash(&mut ph);
    let pal_hash = ph.finish();
    let sz_bits = code_sz.to_bits();

    CODE_CACHE.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some(pos) = list.iter().position(|(ch, l, sb, d, p_h, _)| {
            *ch == code_hash
                && *l == code.len()
                && *sb == sz_bits
                && *d == p.is_dark
                && *p_h == pal_hash
        }) {
            let entry = list.remove(pos);
            let job = entry.5.clone();
            list.push(entry);
            return job;
        }
        let job = Arc::new(highlight_code_layout(code, code_lang, code_sz, p));
        if list.len() >= 32 {
            list.remove(0);
        }
        list.push((
            code_hash,
            code.len(),
            sz_bits,
            p.is_dark,
            pal_hash,
            job.clone(),
        ));
        job
    })
}

fn parse_blocks(body: &str) -> Vec<Block> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(body, opts);

    let mut blocks = Vec::new();
    let mut current_spans: Vec<Span> = Vec::new();
    let mut heading_level: Option<u8> = None;
    let mut quote_depth = 0usize;
    let mut list_stack: Vec<Option<u64>> = Vec::new();
    let mut in_item = false;
    let mut item_ordered_num: Option<u64> = None;
    let mut item_task: Option<(usize, bool)> = None;
    let mut task_counter = 0usize;

    let mut in_code_block = false;
    let mut item_depth: usize = 0;
    let mut code_lang = String::new();
    let mut code_buf = String::new();

    let mut in_table = false;
    let mut in_table_head = false;
    let mut table_headers: Vec<Vec<Span>> = Vec::new();
    let mut table_alignments: Vec<Alignment> = Vec::new();
    let mut table_rows: Vec<Vec<Vec<Span>>> = Vec::new();
    let mut current_row: Vec<Vec<Span>> = Vec::new();
    let mut in_cell = false;

    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut current_url: Option<String> = None;
    let mut in_image: Option<String> = None;
    let mut image_alt = String::new();

    for ev in parser {
        match ev {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    current_spans.clear();
                    heading_level = Some(match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        _ => 4,
                    });
                }
                Tag::Paragraph => {
                    if !in_item {
                        current_spans.clear();
                    }
                }
                Tag::Image { dest_url, .. } => {
                    in_image = Some(dest_url.to_string());
                    image_alt.clear();
                }
                Tag::BlockQuote(_) => {
                    quote_depth += 1;
                    current_spans.clear();
                }
                Tag::List(first) => {
                    if in_item && (!current_spans.is_empty() || item_task.is_some()) {
                        while matches!(current_spans.last(), Some(Span::LineBreak)) {
                            current_spans.pop();
                        }
                        blocks.push(Block::ListItem {
                            ordered_num: item_ordered_num.take(),
                            task: item_task.take(),
                            depth: list_stack.len().saturating_sub(1),
                            spans: split_wikilink_spans(std::mem::take(&mut current_spans)),
                        });
                    }
                    list_stack.push(first);
                }
                Tag::Item => {
                    item_depth += 1;
                    in_item = true;
                    item_task = None;
                    current_spans.clear();
                    item_ordered_num = match list_stack.last_mut() {
                        Some(Some(num)) => {
                            let val = *num;
                            *num += 1;
                            Some(val)
                        }
                        _ => None,
                    };
                }
                Tag::CodeBlock(kind) => {
                    in_code_block = true;
                    code_buf.clear();
                    code_lang = match kind {
                        CodeBlockKind::Fenced(l) => l.to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                }
                Tag::Table(aligns) => {
                    in_table = true;
                    table_headers.clear();
                    table_alignments = aligns;
                    table_rows.clear();
                }
                Tag::TableHead => {
                    in_table_head = true;
                    current_row.clear();
                }
                Tag::TableRow => {
                    current_row.clear();
                }
                Tag::TableCell => {
                    in_cell = true;
                    current_spans.clear();
                }
                Tag::Strong => bold = true,
                Tag::Emphasis => italic = true,
                Tag::Strikethrough => strike = true,
                Tag::Link { dest_url, .. } => {
                    current_url = Some(dest_url.to_string());
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    let lvl = heading_level.take().unwrap_or(2);
                    blocks.push(Block::Heading {
                        level: lvl,
                        spans: split_wikilink_spans(std::mem::take(&mut current_spans)),
                    });
                }
                TagEnd::Paragraph => {
                    if in_item {
                        if !current_spans.is_empty() {
                            current_spans.push(Span::LineBreak);
                        }
                    } else if quote_depth > 0 {
                        if !current_spans.is_empty() {
                            blocks.push(Block::Quote(split_wikilink_spans(std::mem::take(
                                &mut current_spans,
                            ))));
                        }
                    } else if !current_spans.is_empty() {
                        let raw_joined = extract_plain_paragraph_if_embed(&current_spans);
                        if let Some(block) = raw_joined.as_deref().and_then(try_parse_embed_line) {
                            current_spans.clear();
                            blocks.push(block);
                        } else {
                            blocks.push(Block::Paragraph(split_wikilink_spans(std::mem::take(
                                &mut current_spans,
                            ))));
                        }
                    }
                }
                TagEnd::Image => {
                    if let Some(path) = in_image.take() {
                        if !current_spans.is_empty() && quote_depth == 0 && !in_item {
                            blocks.push(Block::Paragraph(split_wikilink_spans(std::mem::take(
                                &mut current_spans,
                            ))));
                        }
                        blocks.push(Block::Image {
                            path: path.trim().replace('\\', "/"),
                            alt: std::mem::take(&mut image_alt),
                        });
                    }
                }
                TagEnd::BlockQuote(_) => {
                    quote_depth = quote_depth.saturating_sub(1);
                    if !current_spans.is_empty() {
                        blocks.push(Block::Quote(split_wikilink_spans(std::mem::take(
                            &mut current_spans,
                        ))));
                    }
                }
                TagEnd::List(_) => {
                    list_stack.pop();
                }
                TagEnd::Item => {
                    while matches!(current_spans.last(), Some(Span::LineBreak)) {
                        current_spans.pop();
                    }
                    if !current_spans.is_empty() || item_task.is_some() {
                        blocks.push(Block::ListItem {
                            ordered_num: item_ordered_num.take(),
                            task: item_task.take(),
                            depth: list_stack.len().saturating_sub(1),
                            spans: split_wikilink_spans(std::mem::take(&mut current_spans)),
                        });
                    } else {
                        item_ordered_num = None;
                        item_task = None;
                    }
                    item_depth = item_depth.saturating_sub(1);
                    in_item = item_depth > 0;
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    blocks.push(Block::Code {
                        lang: std::mem::take(&mut code_lang),
                        code: std::mem::take(&mut code_buf),
                    });
                }
                TagEnd::TableCell => {
                    in_cell = false;
                    current_row.push(split_wikilink_spans(std::mem::take(&mut current_spans)));
                }
                TagEnd::TableHead => {
                    in_table_head = false;
                    table_headers = std::mem::take(&mut current_row);
                }
                TagEnd::TableRow => {
                    if !in_table_head {
                        table_rows.push(std::mem::take(&mut current_row));
                    }
                }
                TagEnd::Table => {
                    in_table = false;
                    blocks.push(Block::Table {
                        headers: std::mem::take(&mut table_headers),
                        alignments: std::mem::take(&mut table_alignments),
                        rows: std::mem::take(&mut table_rows),
                    });
                }
                TagEnd::Strong => bold = false,
                TagEnd::Emphasis => italic = false,
                TagEnd::Strikethrough => strike = false,
                TagEnd::Link => current_url = None,
                _ => {}
            },
            Event::Text(t) => {
                if in_image.is_some() {
                    image_alt.push_str(&t);
                } else if in_code_block {
                    code_buf.push_str(&t);
                } else {
                    current_spans.push(Span::Text {
                        text: t.to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        url: current_url.clone(),
                    });
                }
            }
            Event::Code(t) => {
                current_spans.push(Span::Text {
                    text: t.to_string(),
                    bold: false,
                    italic: false,
                    strike,
                    code: true,
                    url: None,
                });
            }
            Event::SoftBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else if !in_cell {
                    current_spans.push(Span::Text {
                        text: " ".to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        url: current_url.clone(),
                    });
                }
            }
            Event::HardBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    current_spans.push(Span::LineBreak);
                }
            }
            Event::TaskListMarker(checked) => {
                item_task = Some((task_counter, checked));
                task_counter += 1;
            }
            Event::Rule => {
                if !in_table {
                    blocks.push(Block::Rule);
                }
            }
            Event::InlineHtml(html) | Event::Html(html)
                if !in_code_block && in_image.is_none() && is_html_br(&html) =>
            {
                current_spans.push(Span::LineBreak);
            }
            _ => {}
        }
    }

    blocks
}

fn extract_plain_paragraph_if_embed(spans: &[Span]) -> Option<String> {
    let mut joined = String::new();
    for sp in spans {
        match sp {
            Span::Text {
                text,
                bold: false,
                italic: false,
                strike: false,
                code: false,
                url: None,
            } => joined.push_str(text),
            _ => return None,
        }
    }
    Some(joined)
}

fn try_parse_embed_line(raw: &str) -> Option<Block> {
    let embed = parse_standalone_embed(raw)?;
    if embed.target.to_lowercase().ends_with(".board.json") {
        Some(Block::EmbeddedBoard {
            target: embed.target,
        })
    } else if VaultFileKind::from_path(&embed.target) == Some(VaultFileKind::Asset) {
        Some(Block::Image {
            path: embed.target,
            alt: embed.alias.unwrap_or_default(),
        })
    } else {
        Some(Block::EmbeddedNote {
            target: embed.target,
            alias: embed.alias,
        })
    }
}

fn match_task_prefix(trimmed: &str) -> Option<(String, &str)> {
    let bytes = trimmed.as_bytes();
    let (marker_end, rest_after_marker) =
        if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) && bytes.get(1) == Some(&b' ') {
            (2usize, &trimmed[2..])
        } else {
            let digits_len = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits_len > 0
                && matches!(bytes.get(digits_len), Some(b'.' | b')'))
                && bytes.get(digits_len + 1) == Some(&b' ')
            {
                let end = digits_len + 2;
                (end, &trimmed[end..])
            } else {
                return None;
            }
        };
    let marker = &trimmed[..marker_end];
    if let Some(rest) = rest_after_marker.strip_prefix("[ ] ") {
        Some((format!("{marker}[x] "), rest))
    } else if let Some(rest) = rest_after_marker
        .strip_prefix("[x] ")
        .or_else(|| rest_after_marker.strip_prefix("[X] "))
    {
        Some((format!("{marker}[ ] "), rest))
    } else {
        None
    }
}

/// Toggles the `target_idx`-th Markdown task checkbox outside fenced code blocks.
#[allow(dead_code)]
pub fn toggle_markdown_task(body: &str, target_idx: usize) -> Option<String> {
    let mut out = String::with_capacity(body.len());
    let mut in_fence: Option<char> = None;
    let mut current_idx = 0usize;
    let mut toggled = false;

    for segment in body.split_inclusive('\n') {
        let trimmed_start = segment.trim_start();
        if trimmed_start.starts_with("```") {
            if in_fence == Some('`') {
                in_fence = None;
            } else if in_fence.is_none() {
                in_fence = Some('`');
            }
            out.push_str(segment);
            continue;
        } else if trimmed_start.starts_with("~~~") {
            if in_fence == Some('~') {
                in_fence = None;
            } else if in_fence.is_none() {
                in_fence = Some('~');
            }
            out.push_str(segment);
            continue;
        }

        if in_fence.is_none() && !toggled {
            let indent = segment.len() - trimmed_start.len();
            let prefix = &segment[..indent];
            if let Some((to, rest)) = match_task_prefix(trimmed_start) {
                if current_idx == target_idx {
                    out.push_str(prefix);
                    out.push_str(&to);
                    out.push_str(rest);
                    toggled = true;
                    continue;
                }
                current_idx += 1;
            }
        }
        out.push_str(segment);
    }

    if toggled {
        Some(out)
    } else {
        None
    }
}

fn spans_plain_text(spans: &[Span]) -> String {
    let mut out = String::new();
    for sp in spans {
        match sp {
            Span::Text { text, .. } => out.push_str(text),
            Span::WikiLink { display, .. } => out.push_str(display),
            Span::LineBreak => out.push(' '),
        }
    }
    out
}

fn strip_task_meta_tokens_from_spans(spans: &[Span], today: SimpleDate) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len());
    for sp in spans {
        match sp {
            Span::Text {
                text,
                bold,
                italic,
                strike,
                code,
                url,
            } if !*code && url.is_none() => {
                let mut rebuilt = String::new();
                for word in text.split_whitespace() {
                    let meta = parse_inline_task_meta(word, today);
                    if meta.due_date.is_some() || meta.priority.is_some() {
                        continue;
                    }
                    if !rebuilt.is_empty() {
                        rebuilt.push(' ');
                    }
                    rebuilt.push_str(word);
                }
                if text.starts_with(' ') && !rebuilt.is_empty() && !out.is_empty() {
                    rebuilt.insert(0, ' ');
                }
                if text.ends_with(' ') && !rebuilt.is_empty() {
                    rebuilt.push(' ');
                }
                if !rebuilt.is_empty() {
                    out.push(Span::Text {
                        text: rebuilt,
                        bold: *bold,
                        italic: *italic,
                        strike: *strike,
                        code: false,
                        url: None,
                    });
                }
            }
            other => out.push(other.clone()),
        }
    }
    out
}

fn render_task_badge(ui: &mut Ui, icon: Option<Icon>, label: &str, bg: Color32, fg: Color32) {
    let icon_w = if icon.is_some() { 14.0 } else { 0.0 };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.0), fg);
    let w = g.size().x + icon_w + 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 19.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    if let Some(ic) = icon {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(rect.left() + 10.5, rect.center().y), vec2(11.0, 11.0)),
            ic,
            fg,
        );
    }
    ui.painter().galley(
        pos2(
            rect.left() + 6.0 + icon_w,
            rect.center().y - g.size().y * 0.5,
        ),
        g,
        fg,
    );
}

fn task_pop_btn(ui: &mut Ui, p: &ThemePalette, label: &str, accent: bool) -> egui::Response {
    let fg = if accent {
        p.accent_text
    } else {
        p.text_secondary
    };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.5), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 22.0), Sense::click());
    let bg = if accent {
        if resp.hovered() {
            lerp_color(p.accent_soft, p.accent, 0.25)
        } else {
            p.accent_soft
        }
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_input
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter().galley(
        pos2(rect.left() + 7.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

pub fn hash_str(s: &str) -> u64 {
    let mut h: u64 = 14695981039346656037;
    for b in s.as_bytes() {
        h ^= *b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn toggles_nth_task_ignoring_code_blocks() {
        let md = "```md\n- [ ] fake inside code\n```\n- [ ] first\n- [x] second\n";
        let toggled = toggle_markdown_task(md, 1).unwrap();
        assert!(toggled.contains("- [ ] fake inside code"));
        assert!(toggled.contains("- [ ] first\n- [ ] second"));
    }

    #[test]
    fn parses_images_and_embedded_boards() {
        let md = "Intro\n\n![Shot](assets/shot.png)\n\n![[assets/photo.jpg|Photo]]\n\n![[projects/tasks.board.json]]\n";
        let blocks = parse_blocks(md);
        assert!(blocks.iter().any(|b| matches!(
            b,
            Block::Image { path, alt } if path == "assets/shot.png" && alt == "Shot"
        )));
        assert!(blocks.iter().any(|b| matches!(
            b,
            Block::Image { path, alt } if path == "assets/photo.jpg" && alt == "Photo"
        )));
        assert!(blocks.iter().any(|b| matches!(
            b,
            Block::EmbeddedBoard { target } if target == "projects/tasks.board.json"
        )));
    }

    #[test]
    fn parses_table_br_tags_and_alignments() {
        let md = "| Left | Center | Right |\n| :--- | :---: | ---: |\n| A | First line<br>**Second** line<br />Third | End |\n";
        let blocks = parse_blocks(md);
        let table = blocks.iter().find_map(|b| match b {
            Block::Table {
                headers,
                alignments,
                rows,
            } => Some((headers, alignments, rows)),
            _ => None,
        });
        let (headers, alignments, rows) = table.expect("expected parsed table");
        assert_eq!(headers.len(), 3);
        assert_eq!(
            alignments.as_slice(),
            &[Alignment::Left, Alignment::Center, Alignment::Right]
        );
        let mid_cell = &rows[0][1];
        let br_count = mid_cell
            .iter()
            .filter(|s| matches!(s, Span::LineBreak))
            .count();
        assert_eq!(
            br_count, 2,
            "expected <br> and <br /> to become Span::LineBreak"
        );
    }

    #[test]
    fn compute_folded_block_mask_hides_nested_subsections_until_same_or_higher_heading() {
        // [H1, P, H2, P, H1, P]
        let levels = [Some(1), None, Some(2), None, Some(1), None];
        let mut folded = HashSet::new();
        folded.insert(0);
        let (hidden, counts) = compute_folded_block_mask(&levels, &folded);
        assert_eq!(hidden, vec![false, true, true, true, false, false]);
        assert_eq!(counts[0], 3);
    }

    #[test]
    fn parses_nested_task_list_without_dropping_parent_item() {
        type ListItemSummary = (Option<(usize, bool)>, usize, String);
        let md = "- [ ] **Авторазметка** — родительский пункт\n  - Подпункт 1\n  - Подпункт 2\n- [x] Следующая задача\n";
        let blocks = parse_blocks(md);
        let items: Vec<ListItemSummary> = blocks
            .iter()
            .filter_map(|b| match b {
                Block::ListItem {
                    task, depth, spans, ..
                } => {
                    let txt: String = spans
                        .iter()
                        .filter_map(|sp| match sp {
                            Span::Text { text, .. } => Some(text.as_str()),
                            _ => None,
                        })
                        .collect();
                    Some((*task, *depth, txt))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            items.len(),
            4,
            "all 4 list items must be preserved: {items:?}"
        );
        assert_eq!(items[0].0, Some((0, false)));
        assert_eq!(items[0].1, 0);
        assert!(items[0].2.contains("Авторазметка"));
        assert_eq!(items[1].0, None);
        assert_eq!(items[1].1, 1);
        assert!(items[1].2.contains("Подпункт 1"));
        assert_eq!(items[2].1, 1);
        assert_eq!(items[3].0, Some((1, true)));
        assert_eq!(items[3].1, 0);
    }

    #[test]
    fn toggle_markdown_task_supports_plus_and_ordered_lists() {
        let md = "- [ ] a\n+ [ ] b\n1. [ ] c\n2) [x] d\n";
        let toggled_b = toggle_markdown_task(md, 1).unwrap();
        assert!(toggled_b.contains("+ [x] b"));
        let toggled_c = toggle_markdown_task(md, 2).unwrap();
        assert!(toggled_c.contains("1. [x] c"));
        let toggled_d = toggle_markdown_task(md, 3).unwrap();
        assert!(toggled_d.contains("2) [ ] d"));
    }

    #[test]
    fn push_text_with_wikilinks_handles_empty_and_inline_embed() {
        let mut out = Vec::new();
        push_text_with_wikilinks(
            &mut out,
            "see ![[]] and ![[Note|Alias]]",
            false,
            false,
            false,
            &None,
        );
        assert!(out
            .iter()
            .any(|s| matches!(s, Span::Text { text, .. } if text.contains("[[]]"))));
        assert!(out.iter().any(|s| matches!(s, Span::WikiLink { target, display } if target == "Note" && display == "Alias")));
        assert!(!out
            .iter()
            .any(|s| matches!(s, Span::Text { text, .. } if text.ends_with('!'))));
    }
}
