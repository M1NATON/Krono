use super::compute_folded_block_mask;
use super::parse::{highlight_code_cached, parse_blocks_cached};
use super::render::render_spans;
use super::resolve::{resolve_embedded_board, resolve_embedded_note};
use super::spans::spans_plain_text;
use super::table::render_md_table;
use super::tasks::{render_task_badge, strip_task_meta_tokens_from_spans, task_pop_btn};
use super::types::{hash_str, Block, EmbeddedNoteData, PreviewAction, Span};
use crate::i18n::{strings, Lang};
use crate::ui::components::hairline_h;
use crate::ui::embedded_board::render_embedded_board_widget;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::motion::{anim_bool_eased, ease_out_back, lerp_color, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use eframe::egui;
use eframe::egui::{
    pos2, vec2, Color32, CornerRadius, CursorIcon, Margin, PopupCloseBehavior, Rect, Sense, Stroke,
    Ui,
};
use krono_core::collection::CollectionDoc;
use krono_core::daily::SimpleDate;
use krono_core::markdown::{
    check_transclusion_guard, parse_inline_task_meta, TaskPriority, TransclusionGuard,
};
use krono_core::path::vault_file_stem;
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_markdown_preview_inner(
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
