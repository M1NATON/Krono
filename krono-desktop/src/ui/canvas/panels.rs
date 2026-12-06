use crate::i18n::{strings, Lang};
use crate::ui::components::{
    context_menu_row, focus_once, icon_button, primary_button, reset_focus_gate, secondary_button,
    styled_text_input,
};
use crate::ui::icons::Icon;
use crate::ui::theme::{font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::{CanvasAction, LayoutClass, NoteAction, UiAction};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, CornerRadius, CursorIcon, Layout, Margin, Pos2, Rect, Sense,
    Stroke, Ui, Vec2,
};
use krono_core::canvas::{canvas_folder_for_path, CanvasEdgeStyle, CanvasEnd, CanvasNodeKind};
use std::collections::HashSet;

use super::geometry::{
    choose_best_sides, edge_points_screen, node_world_rect, port_world_pos, snap, PALETTE_SWATCHES,
};
use super::state::CanvasEditorState;

pub(super) fn render_canvas_hud_panels(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    state: &mut CanvasEditorState,
    canvas_rect: Rect,
    actions: &mut Vec<UiAction>,
) -> bool {
    let ctx = ui.ctx().clone();
    let s = strings(lang);
    let mut dirty = false;

    // 5. External conflict banner (if open canvas changed on disk while dirty)
    if state.external_conflict {
        let banner_r = Rect::from_min_size(
            pos2(canvas_rect.left() + 14.0, canvas_rect.top() + 10.0),
            vec2((canvas_rect.width() - 28.0).max(200.0), 38.0),
        );
        let mut b_ui = ui.new_child(egui::UiBuilder::new().max_rect(banner_r));
        b_ui.set_clip_rect(ui.clip_rect().intersect(canvas_rect));
        egui::Frame::NONE
            .fill(p.warning_soft)
            .stroke(Stroke::new(1.0_f32, p.warning))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 6))
            .show(&mut b_ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(s.ext_conflict_msg)
                            .font(font_medium(12.0))
                            .color(p.text_primary),
                    );
                    if secondary_button(ui, p, None, s.ext_conflict_reload).clicked() {
                        actions.push(CanvasAction::CanvasExternalReload.into());
                    }
                    if secondary_button(ui, p, None, s.ext_conflict_keep).clicked() {
                        actions.push(CanvasAction::CanvasExternalKeepMine.into());
                    }
                    if secondary_button(ui, p, None, s.ext_conflict_copy).clicked() {
                        actions.push(CanvasAction::CanvasExternalSaveConflictCopy.into());
                    }
                });
            });
    }

    // 6. Floating Top-Center Canvas Toolbar
    let has_sel_node = !state.selected_node_ids_vec().is_empty();
    let has_sel_edge = state.selected_edge_id.is_some();
    let compact_tb = layout.is_mobile() || canvas_rect.width() < 620.0;
    let tb_max_w = (canvas_rect.width() - 24.0).max(220.0);
    let tb_w = tb_max_w.min(760.0);
    let tb_rect = Rect::from_center_size(
        pos2(canvas_rect.center().x, canvas_rect.bottom() - 36.0),
        vec2(tb_w, 68.0),
    );
    let mut tb_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(tb_rect)
            .layout(Layout::top_down(Align::Center)),
    );
    tb_ui.set_clip_rect(ui.clip_rect().intersect(canvas_rect));
    tb_ui.spacing_mut().item_spacing.x = 5.0;

    let tb_frame_resp = egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .shadow(p.shadow_elevated)
        .inner_margin(Margin::symmetric(8, 5))
        .show(&mut tb_ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                let center_world = state.viewport.pan;
                if compact_tb {
                    if icon_button(ui, p, Icon::StickyNote, s.canvas_add_text, false).clicked() {
                        state.push_undo();
                        let id = state.doc.add_text_node(
                            snap(center_world.x - 124.0, state.snap_to_grid),
                            snap(center_world.y - 66.0, state.snap_to_grid),
                            if lang == Lang::Ru {
                                "Новая карточка"
                            } else {
                                "New card"
                            },
                            Some("5"),
                        );
                        state.selected_node_id = Some(id.clone());
                        state.editing_node_id = Some(id);
                        dirty = true;
                    }
                    if icon_button(ui, p, Icon::FilePlus, s.canvas_add_file, false).clicked() {
                        state.file_picker_open = true;
                        state.file_picker_world = None;
                        state.file_picker_query.clear();
                    }
                    if icon_button(ui, p, Icon::Image, s.canvas_add_image, false).clicked() {
                        actions.push(CanvasAction::PickImageForCanvas.into());
                    }
                    if icon_button(ui, p, Icon::Group, s.canvas_add_group, false).clicked() {
                        state.push_undo();
                        let id = state.doc.add_group_node(
                            snap(center_world.x - 160.0, state.snap_to_grid),
                            snap(center_world.y - 110.0, state.snap_to_grid),
                            320.0,
                            220.0,
                            if lang == Lang::Ru {
                                "Секция"
                            } else {
                                "Section"
                            },
                            Some("6"),
                        );
                        state.selected_node_id = Some(id);
                        dirty = true;
                    }
                } else {
                    if secondary_button(ui, p, Some(Icon::StickyNote), s.canvas_add_text).clicked()
                    {
                        state.push_undo();
                        let id = state.doc.add_text_node(
                            snap(center_world.x - 124.0, state.snap_to_grid),
                            snap(center_world.y - 66.0, state.snap_to_grid),
                            if lang == Lang::Ru {
                                "Новая карточка"
                            } else {
                                "New card"
                            },
                            Some("5"),
                        );
                        state.selected_node_id = Some(id.clone());
                        state.editing_node_id = Some(id);
                        dirty = true;
                    }
                    if secondary_button(ui, p, Some(Icon::FilePlus), s.canvas_add_file).clicked() {
                        state.file_picker_open = true;
                        state.file_picker_world = None;
                        state.file_picker_query.clear();
                    }
                    if secondary_button(ui, p, Some(Icon::Image), s.canvas_add_image).clicked() {
                        actions.push(CanvasAction::PickImageForCanvas.into());
                    }
                    if secondary_button(ui, p, Some(Icon::Group), s.canvas_add_group).clicked() {
                        state.push_undo();
                        let id = state.doc.add_group_node(
                            snap(center_world.x - 160.0, state.snap_to_grid),
                            snap(center_world.y - 110.0, state.snap_to_grid),
                            320.0,
                            220.0,
                            if lang == Lang::Ru {
                                "Секция"
                            } else {
                                "Section"
                            },
                            Some("6"),
                        );
                        state.selected_node_id = Some(id);
                        dirty = true;
                    }
                }

                if icon_button(ui, p, Icon::Search, s.canvas_search_hint, state.search_open)
                    .clicked()
                {
                    state.search_open = !state.search_open;
                }
                if icon_button(
                    ui,
                    p,
                    Icon::SelectBox,
                    s.canvas_marquee_tool,
                    state.marquee_mode && !state.hand_mode,
                )
                .clicked()
                {
                    state.marquee_mode = !state.marquee_mode;
                    if state.marquee_mode {
                        state.hand_mode = false;
                    }
                }
                if icon_button(ui, p, Icon::Hand, s.canvas_hand, state.hand_mode).clicked() {
                    state.hand_mode = !state.hand_mode;
                    if state.hand_mode {
                        state.marquee_mode = false;
                    }
                }
                if state
                    .path
                    .as_deref()
                    .is_some_and(crate::app::english::is_english_canvas_path)
                {
                    if primary_button(ui, p, Some(Icon::Plus), s.eng_new_lesson_btn, false)
                        .clicked()
                    {
                        actions
                            .push(NoteAction::CreateNextEnglishLesson { open_note: false }.into());
                    }
                    if secondary_button(ui, p, Some(Icon::Table), s.eng_vocab_btn).clicked() {
                        actions.push(NoteAction::OpenEnglishVocabulary.into());
                    }
                }
                if icon_button(ui, p, Icon::Magnet, s.canvas_snap_grid, state.snap_to_grid)
                    .clicked()
                {
                    state.snap_to_grid = !state.snap_to_grid;
                }
                ui.add_enabled_ui(!state.undo_stack.is_empty(), |ui| {
                    if icon_button(ui, p, Icon::Undo, s.canvas_undo, false).clicked()
                        && state.undo()
                    {
                        dirty = true;
                    }
                });
                ui.add_enabled_ui(!state.redo_stack.is_empty(), |ui| {
                    if icon_button(ui, p, Icon::Redo, s.canvas_redo, false).clicked()
                        && state.redo()
                    {
                        dirty = true;
                    }
                });
                if icon_button(ui, p, Icon::Sparkles, s.canvas_tidy, false).clicked()
                    && state.auto_layout()
                {
                    dirty = true;
                }
                if !compact_tb
                    && icon_button(ui, p, Icon::Map, s.canvas_minimap, state.show_minimap).clicked()
                {
                    state.show_minimap = !state.show_minimap;
                }

                if !compact_tb {
                    ui.add_enabled_ui(state.selected_node_id.is_some(), |ui| {
                        if icon_button(ui, p, Icon::Copy, s.canvas_duplicate, false).clicked()
                            && state.duplicate_selected()
                        {
                            dirty = true;
                        }
                    });
                }

                if !compact_tb
                    && (has_sel_node || has_sel_edge)
                    && icon_button(ui, p, Icon::Trash, s.delete_btn, false).clicked()
                {
                    state.push_undo();
                    let sel_ids = state.selected_node_ids_vec();
                    if !sel_ids.is_empty() {
                        state.clear_selection();
                        for nid in sel_ids {
                            state.doc.remove_node(&nid);
                        }
                        dirty = true;
                    } else if let Some(eid) = state.selected_edge_id.take() {
                        state.doc.remove_edge(&eid);
                        dirty = true;
                    }
                }

                if compact_tb {
                    if icon_button(ui, p, Icon::FileOutput, s.canvas_export_md, false).clicked() {
                        actions.push(CanvasAction::ExportCanvasToMarkdown.into());
                    }
                } else if primary_button(ui, p, Some(Icon::FileOutput), s.canvas_export_md, false)
                    .clicked()
                {
                    actions.push(CanvasAction::ExportCanvasToMarkdown.into());
                }

                ui.add_space(2.0);
                if icon_button(ui, p, Icon::ZoomOut, "-", false).clicked() {
                    state
                        .viewport
                        .zoom_at(canvas_rect, canvas_rect.center(), 1.0 / 1.2, false);
                }
                let pct = format!("{}%", (state.viewport.target_zoom * 100.0).round() as i32);
                if ui
                    .add(
                        egui::Label::new(
                            egui::RichText::new(pct)
                                .font(font_mono(11.0))
                                .color(p.text_secondary),
                        )
                        .sense(Sense::click()),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    state.viewport.target_zoom = 1.0;
                }
                if icon_button(ui, p, Icon::ZoomIn, "+", false).clicked() {
                    state
                        .viewport
                        .zoom_at(canvas_rect, canvas_rect.center(), 1.2, false);
                }
                if icon_button(ui, p, Icon::Maximize, s.canvas_fit_all, false).clicked() {
                    state.needs_fit = true;
                }
            });
        });
    ctx.data_mut(|d| {
        d.insert_temp(
            egui::Id::unique("c_hud_block_tb"),
            tb_frame_resp.response.rect,
        )
    });

    // 6b. Compact/Mobile floating selection action pill below toolbar
    if compact_tb && (has_sel_node || has_sel_edge) {
        let sel_r = Rect::from_min_size(
            pos2(
                canvas_rect.left() + 12.0,
                (tb_frame_resp.response.rect.top() - 44.0).max(canvas_rect.top() + 8.0),
            ),
            vec2(tb_max_w, 38.0),
        );
        let mut sel_ui = ui.new_child(egui::UiBuilder::new().max_rect(sel_r));
        sel_ui.set_clip_rect(ui.clip_rect().intersect(canvas_rect));
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(9))
            .shadow(p.shadow_elevated)
            .inner_margin(Margin::symmetric(8, 4))
            .show(&mut sel_ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if let Some(sel_id) = state.selected_node_id.clone() {
                        let is_text =
                            state
                                .doc
                                .nodes
                                .iter()
                                .find(|n| n.id == sel_id)
                                .is_some_and(|n| {
                                    matches!(n.kind, CanvasNodeKind::Text | CanvasNodeKind::Group)
                                });
                        if is_text
                            && icon_button(ui, p, Icon::Edit, s.canvas_edit_card, false).clicked()
                        {
                            state.push_undo();
                            state.editing_node_id = Some(sel_id.clone());
                        }
                        if icon_button(ui, p, Icon::Copy, s.canvas_duplicate, false).clicked()
                            && state.duplicate_selected()
                        {
                            dirty = true;
                        }
                        for (code, tok) in PALETTE_SWATCHES {
                            let dot = p.token_colors(tok).1;
                            let is_cur = state
                                .doc
                                .nodes
                                .iter()
                                .find(|n| n.id == sel_id)
                                .and_then(|n| n.color.as_deref())
                                == Some(code);
                            let (sr, sresp) =
                                ui.allocate_exact_size(vec2(16.0, 22.0), Sense::click());
                            ui.painter().circle_filled(sr.center(), 5.0, dot);
                            if is_cur {
                                ui.painter().circle_stroke(
                                    sr.center(),
                                    6.8,
                                    Stroke::new(1.3_f32, p.text_primary),
                                );
                            }
                            if sresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                state.push_undo();
                                let sel_set: HashSet<String> =
                                    state.selected_node_ids_vec().into_iter().collect();
                                for n in &mut state.doc.nodes {
                                    if n.id == sel_id || sel_set.contains(&n.id) {
                                        n.color = Some(code.to_string());
                                        dirty = true;
                                    }
                                }
                            }
                        }
                    }
                    if icon_button(ui, p, Icon::Trash, s.delete_btn, false).clicked() {
                        state.push_undo();
                        let sel_ids = state.selected_node_ids_vec();
                        if !sel_ids.is_empty() {
                            state.clear_selection();
                            for nid in sel_ids {
                                state.doc.remove_node(&nid);
                            }
                            dirty = true;
                        } else if let Some(eid) = state.selected_edge_id.take() {
                            state.doc.remove_edge(&eid);
                            dirty = true;
                        }
                    }
                });
            });
    }

    // 7. Floating Bottom-Left Selected Edge Pill (Label, Styles, Flip Direction, Color Swatches)
    if let Some(eid) = state.selected_edge_id.clone() {
        let ep_w = (canvas_rect.width() - 210.0).clamp(220.0, 468.0);
        let mut ep_y = (canvas_rect.bottom() - 52.0).max(canvas_rect.top() + 54.0);
        let dock_r = tb_frame_resp.response.rect;
        if Rect::from_min_size(pos2(canvas_rect.left() + 14.0, ep_y), vec2(ep_w, 40.0))
            .intersects(dock_r.expand2(vec2(8.0, 8.0)))
        {
            ep_y = (dock_r.top() - 46.0).max(canvas_rect.top() + 8.0);
        }
        let ep_rect = Rect::from_min_size(pos2(canvas_rect.left() + 14.0, ep_y), vec2(ep_w, 40.0));
        let mut ep_ui = ui.new_child(egui::UiBuilder::new().max_rect(ep_rect));
        ep_ui.set_clip_rect(ui.clip_rect().intersect(canvas_rect));
        let ep_resp = egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(9))
            .shadow(p.shadow_elevated)
            .inner_margin(Margin::symmetric(8, 5))
            .show(&mut ep_ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let input_w = (ep_w - 252.0).max(86.0);
                    let r = styled_text_input(
                        ui,
                        p,
                        &mut state.edge_label_draft,
                        s.canvas_edge_label_hint,
                        false,
                        input_w,
                    );
                    if state.focus_edge_label_next {
                        r.request_focus();
                        state.focus_edge_label_next = false;
                    }
                    if r.changed() {
                        if let Some(e) = state.doc.edges.iter_mut().find(|e| e.id == eid) {
                            let tr = state.edge_label_draft.trim();
                            e.label = if tr.is_empty() {
                                None
                            } else {
                                Some(tr.to_string())
                            };
                            dirty = true;
                        }
                    }

                    if let Some(cur_edge) = state.doc.edges.iter().find(|e| e.id == eid).cloned() {
                        let is_one = cur_edge.from_end.unwrap_or(CanvasEnd::None)
                            == CanvasEnd::None
                            && cur_edge.to_end.unwrap_or(CanvasEnd::Arrow) == CanvasEnd::Arrow;
                        let is_both = cur_edge.from_end == Some(CanvasEnd::Arrow)
                            && cur_edge.to_end == Some(CanvasEnd::Arrow);
                        let is_none = cur_edge.from_end == Some(CanvasEnd::None)
                            && cur_edge.to_end == Some(CanvasEnd::None);

                        for (lbl, active, new_ends) in [
                            ("→", is_one, (None, Some(CanvasEnd::Arrow))),
                            (
                                "↔",
                                is_both,
                                (Some(CanvasEnd::Arrow), Some(CanvasEnd::Arrow)),
                            ),
                            ("—", is_none, (Some(CanvasEnd::None), Some(CanvasEnd::None))),
                        ] {
                            let (br, bresp) =
                                ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
                            ui.painter().rect_filled(
                                br,
                                CornerRadius::same(5),
                                if active {
                                    p.accent_soft
                                } else if bresp.hovered() {
                                    p.bg_hover
                                } else {
                                    p.bg_input
                                },
                            );
                            let fg = if active {
                                p.accent_text
                            } else {
                                p.text_secondary
                            };
                            let g =
                                ui.painter()
                                    .layout_no_wrap(lbl.to_string(), font_mono(11.5), fg);
                            ui.painter().galley(
                                pos2(
                                    br.center().x - g.size().x * 0.5,
                                    br.center().y - g.size().y * 0.5,
                                ),
                                g,
                                fg,
                            );
                            if bresp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(s.canvas_arrow_style)
                                .clicked()
                            {
                                state.push_undo();
                                if let Some(e) = state.doc.edges.iter_mut().find(|e| e.id == eid) {
                                    e.from_end = new_ends.0;
                                    e.to_end = new_ends.1;
                                    dirty = true;
                                }
                            }
                        }

                        if icon_button(ui, p, Icon::SwapArrows, s.canvas_flip_edge, false).clicked()
                        {
                            state.push_undo();
                            if let Some(e) = state.doc.edges.iter_mut().find(|e| e.id == eid) {
                                std::mem::swap(&mut e.from_node, &mut e.to_node);
                                std::mem::swap(&mut e.from_side, &mut e.to_side);
                                std::mem::swap(&mut e.from_end, &mut e.to_end);
                                dirty = true;
                            }
                        }

                        if ep_w >= 380.0 {
                            for (code, tok) in PALETTE_SWATCHES {
                                let dot = p.token_colors(tok).1;
                                let is_cur = cur_edge.color.as_deref() == Some(code);
                                let (sr, sresp) =
                                    ui.allocate_exact_size(vec2(13.0, 22.0), Sense::click());
                                ui.painter().circle_filled(sr.center(), 4.6, dot);
                                if is_cur {
                                    ui.painter().circle_stroke(
                                        sr.center(),
                                        6.3,
                                        Stroke::new(1.2_f32, p.text_primary),
                                    );
                                }
                                if sresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    state.push_undo();
                                    if let Some(e) =
                                        state.doc.edges.iter_mut().find(|e| e.id == eid)
                                    {
                                        e.color = Some(code.to_string());
                                        dirty = true;
                                    }
                                }
                            }
                        }
                    }

                    if icon_button(ui, p, Icon::Trash, s.delete_btn, false).clicked() {
                        state.push_undo();
                        state.doc.remove_edge(&eid);
                        state.selected_edge_id = None;
                        dirty = true;
                    }
                });
            });
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("c_hud_block_edge"), ep_resp.response.rect)
        });
    } else {
        let multi_ids = state.selected_node_ids_vec();
        if multi_ids.len() > 1 {
            let max_mp_w = if multi_ids.len() >= 3 { 660.0 } else { 520.0 };
            let mp_w = (canvas_rect.width() - 210.0).clamp(240.0, max_mp_w);
            let mp_rect = Rect::from_min_size(
                pos2(
                    canvas_rect.left() + 14.0,
                    (tb_frame_resp.response.rect.top() - 46.0).max(canvas_rect.top() + 54.0),
                ),
                vec2(mp_w, 40.0),
            );
            let mut mp_ui = ui.new_child(egui::UiBuilder::new().max_rect(mp_rect));
            mp_ui.set_clip_rect(ui.clip_rect().intersect(canvas_rect));
            let mp_resp = egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(9))
                .shadow(p.shadow_elevated)
                .inner_margin(Margin::symmetric(8, 5))
                .show(&mut mp_ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        ui.label(
                            egui::RichText::new(format!(
                                "{} {}",
                                multi_ids.len(),
                                s.canvas_selected_multi
                            ))
                            .font(font_semibold(12.0))
                            .color(p.accent_text),
                        );
                        if secondary_button(ui, p, None, s.canvas_align_left).clicked()
                            && state.align_selected_left()
                        {
                            dirty = true;
                        }
                        if secondary_button(ui, p, None, s.canvas_align_top).clicked()
                            && state.align_selected_top()
                        {
                            dirty = true;
                        }
                        if multi_ids.len() >= 3 {
                            let (dist_h_lbl, dist_h_tip, dist_v_lbl, dist_v_tip) = match lang {
                                Lang::Ru => (
                                    "Распр. ↔",
                                    "Равномерно распределить по горизонтали",
                                    "Распр. ↕",
                                    "Равномерно распределить по вертикали",
                                ),
                                Lang::En => (
                                    "Distribute ↔",
                                    "Distribute evenly horizontally",
                                    "Distribute ↕",
                                    "Distribute evenly vertically",
                                ),
                            };
                            if secondary_button(ui, p, None, dist_h_lbl)
                                .on_hover_text(dist_h_tip)
                                .clicked()
                                && state.distribute_selected_horizontal()
                            {
                                dirty = true;
                            }
                            if secondary_button(ui, p, None, dist_v_lbl)
                                .on_hover_text(dist_v_tip)
                                .clicked()
                                && state.distribute_selected_vertical()
                            {
                                dirty = true;
                            }
                        }
                        if mp_w >= 430.0 {
                            for (code, tok) in PALETTE_SWATCHES {
                                let dot = p.token_colors(tok).1;
                                let (sr, sresp) =
                                    ui.allocate_exact_size(vec2(13.0, 22.0), Sense::click());
                                ui.painter().circle_filled(sr.center(), 4.6, dot);
                                if sresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    state.push_undo();
                                    let sel_set: HashSet<&str> =
                                        multi_ids.iter().map(|s| s.as_str()).collect();
                                    for n in &mut state.doc.nodes {
                                        if sel_set.contains(n.id.as_str()) {
                                            n.color = Some(code.to_string());
                                            dirty = true;
                                        }
                                    }
                                }
                            }
                        }
                        if icon_button(ui, p, Icon::Copy, s.canvas_duplicate, false).clicked()
                            && state.duplicate_selected()
                        {
                            dirty = true;
                        }
                        if icon_button(ui, p, Icon::Trash, s.delete_btn, false).clicked() {
                            state.push_undo();
                            state.clear_selection();
                            for nid in &multi_ids {
                                state.doc.remove_node(nid);
                            }
                            dirty = true;
                        }
                    });
                });
            ctx.data_mut(|d| {
                d.insert_temp(egui::Id::unique("c_hud_block_edge"), mp_resp.response.rect)
            });
        } else {
            ctx.data_mut(|d| d.remove::<Rect>(egui::Id::unique("c_hud_block_edge")));
        }
    }

    // 7b. Floating Top-Right Canvas Node Search (Ctrl+F)
    let search_gate = egui::Id::unique("canvas_search_foc_gate");
    if state.search_open {
        let sw = 246.0_f32.min((canvas_rect.width() - 28.0).max(180.0));
        let srect = Rect::from_min_size(
            pos2(
                canvas_rect.right() - sw - 12.0,
                (tb_frame_resp.response.rect.top() - 268.0).max(canvas_rect.top() + 8.0),
            ),
            vec2(sw, 260.0),
        );
        let mut s_ui = ui.new_child(egui::UiBuilder::new().max_rect(srect));
        s_ui.set_clip_rect(ui.clip_rect().intersect(canvas_rect));
        let s_resp = egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(9))
            .shadow(p.shadow_elevated)
            .inner_margin(Margin::same(8))
            .show(&mut s_ui, |ui| {
                ui.set_width(sw - 16.0);
                ui.horizontal(|ui| {
                    let sr = styled_text_input(
                        ui,
                        p,
                        &mut state.search_query,
                        s.canvas_search_hint,
                        false,
                        sw - 48.0,
                    );
                    focus_once(ui.ctx(), search_gate, true, sr.id);
                    if icon_button(ui, p, Icon::Close, s.tooltip_close, false).clicked() {
                        state.search_open = false;
                    }
                });

                let q = state.search_query.trim().to_lowercase();
                let matches: Vec<(String, String, Pos2)> = state
                    .doc
                    .nodes
                    .iter()
                    .filter(|n| {
                        if q.is_empty() {
                            return true;
                        }
                        n.display_title().to_lowercase().contains(&q)
                            || n.text
                                .as_deref()
                                .is_some_and(|t| t.to_lowercase().contains(&q))
                            || n.file
                                .as_deref()
                                .is_some_and(|f| f.to_lowercase().contains(&q))
                    })
                    .take(6)
                    .map(|n| {
                        (
                            n.id.clone(),
                            n.display_title(),
                            pos2(n.x + n.width * 0.5, n.y + n.height * 0.5),
                        )
                    })
                    .collect();

                if !matches.is_empty() {
                    ui.add_space(6.0);
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    for (idx, (nid, title, center)) in matches.into_iter().enumerate() {
                        let sel = state.selected_node_id.as_deref() == Some(nid.as_str());
                        let row_resp = context_menu_row(ui, p, Icon::StickyNote, &title, false);
                        if sel {
                            ui.painter().rect_stroke(
                                row_resp.rect,
                                CornerRadius::same(5),
                                Stroke::new(1.0_f32, p.accent),
                                egui::StrokeKind::Inside,
                            );
                        }
                        if row_resp.clicked() || (enter && idx == 0) {
                            state.select_single_node(nid);
                            state.viewport.target_pan = center.to_vec2();
                            state.viewport.target_zoom = state.viewport.target_zoom.max(0.85);
                        }
                    }
                }
            });
        ctx.data_mut(|d| {
            d.insert_temp(egui::Id::unique("c_hud_block_search"), s_resp.response.rect)
        });
    } else {
        reset_focus_gate(&ctx, search_gate);
        ctx.data_mut(|d| d.remove::<Rect>(egui::Id::unique("c_hud_block_search")));
    }

    if render_selection_capsule(ui, p, lang, state, canvas_rect) {
        dirty = true;
    }
    render_resize_badge(ui, p, state, canvas_rect);

    dirty
}

/// Compact object capsule above the selection: palette for nodes/groups, line style for edges.
fn render_selection_capsule(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CanvasEditorState,
    canvas_rect: Rect,
) -> bool {
    let s = strings(lang);
    let capsule_id = egui::Id::unique("c_hud_block_capsule");
    if state.file_picker_open
        || state.convert_card_modal.is_some()
        || state.editing_node_id.is_some()
    {
        ui.ctx().data_mut(|d| d.remove::<Rect>(capsule_id));
        return false;
    }

    let mut dirty = false;
    let mut anchor: Option<(Rect, bool, Option<String>)> = None;
    if let Some(eid) = state.selected_edge_id.clone() {
        if let Some(e) = state.doc.edges.iter().find(|e| e.id == eid) {
            if let (Some(f), Some(t)) = (
                state.doc.nodes.iter().find(|n| n.id == e.from_node),
                state.doc.nodes.iter().find(|n| n.id == e.to_node),
            ) {
                let (auto_fs, auto_ts) = choose_best_sides(f, t);
                let fs = e.from_side.unwrap_or(auto_fs);
                let ts = e.to_side.unwrap_or(auto_ts);
                let p0 = state
                    .viewport
                    .world_to_screen(canvas_rect, port_world_pos(f, fs));
                let p1 = state
                    .viewport
                    .world_to_screen(canvas_rect, port_world_pos(t, ts));
                let pts = edge_points_screen(p0, fs, p1, ts, e.style, state.viewport.zoom);
                let mid = pts[pts.len() / 2];
                anchor = Some((Rect::from_center_size(mid, vec2(1.0, 1.0)), true, Some(eid)));
            }
        }
    } else if let Some(nid) = state.selected_node_id.clone() {
        if let Some(n) = state.doc.nodes.iter().find(|n| n.id == nid) {
            let r = state
                .viewport
                .world_rect_to_screen(canvas_rect, node_world_rect(n));
            anchor = Some((r, false, None));
        }
    }

    let Some((rect, is_edge, edge_id)) = anchor else {
        ui.ctx().data_mut(|d| d.remove::<Rect>(capsule_id));
        return false;
    };

    let cap_w = if is_edge { 132.0 } else { 170.0 };
    let cap_h = 34.0;
    let x = (rect.center().x - cap_w * 0.5).clamp(
        canvas_rect.left() + 8.0,
        (canvas_rect.right() - cap_w - 8.0).max(canvas_rect.left() + 8.0),
    );
    let above = rect.top() - 46.0 - cap_h;
    let y = if above >= canvas_rect.top() + 8.0 {
        above
    } else {
        rect.bottom() + 46.0
    };
    if y + cap_h > canvas_rect.bottom() - 8.0 || x + cap_w > canvas_rect.right() {
        ui.ctx().data_mut(|d| d.remove::<Rect>(capsule_id));
        return false;
    }

    let cap_rect = Rect::from_min_size(pos2(x, y), vec2(cap_w, cap_h));
    let mut c_ui = ui.new_child(egui::UiBuilder::new().max_rect(cap_rect));
    c_ui.set_clip_rect(ui.clip_rect().intersect(canvas_rect));
    let resp = egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0_f32, p.border_subtle))
        .corner_radius(CornerRadius::same(9))
        .shadow(p.shadow_floating)
        .inner_margin(Margin::symmetric(7, 4))
        .show(&mut c_ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if is_edge {
                    if let Some(eid) = edge_id.clone() {
                        let cur_style = state
                            .doc
                            .edges
                            .iter()
                            .find(|e| e.id == eid)
                            .map(|e| e.style)
                            .unwrap_or_default();
                        for (style, glyph, tip) in [
                            (CanvasEdgeStyle::Straight, "—", s.canvas_line_straight),
                            (CanvasEdgeStyle::Curved, "~", s.canvas_line_curved),
                            (CanvasEdgeStyle::Orthogonal, "90°", s.canvas_line_orthogonal),
                        ] {
                            let active = cur_style == style;
                            let (br, bresp) =
                                ui.allocate_exact_size(vec2(28.0, 22.0), Sense::click());
                            ui.painter().rect_filled(
                                br,
                                CornerRadius::same(5),
                                if active {
                                    p.accent_soft
                                } else if bresp.hovered() {
                                    p.bg_hover
                                } else {
                                    p.bg_input
                                },
                            );
                            let fg = if active {
                                p.accent_text
                            } else {
                                p.text_secondary
                            };
                            let g =
                                ui.painter()
                                    .layout_no_wrap(glyph.to_string(), font_mono(11.0), fg);
                            ui.painter().galley(
                                pos2(
                                    br.center().x - g.size().x * 0.5,
                                    br.center().y - g.size().y * 0.5,
                                ),
                                g,
                                fg,
                            );
                            if bresp
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .on_hover_text(tip)
                                .clicked()
                            {
                                state.push_undo();
                                if let Some(e) = state.doc.edges.iter_mut().find(|e| e.id == eid) {
                                    e.style = style;
                                    dirty = true;
                                }
                            }
                        }
                        if icon_button(ui, p, Icon::Trash, s.delete_btn, false).clicked() {
                            state.push_undo();
                            state.doc.remove_edge(&eid);
                            state.selected_edge_id = None;
                            dirty = true;
                        }
                    }
                } else {
                    let sel_ids = state.selected_node_ids_vec();
                    let cur_color = state
                        .selected_node_id
                        .as_ref()
                        .and_then(|id| state.doc.nodes.iter().find(|n| &n.id == id))
                        .and_then(|n| n.color.clone());
                    for (code, tok) in PALETTE_SWATCHES {
                        let dot = p.token_colors(tok).1;
                        let (sr, sresp) = ui.allocate_exact_size(vec2(16.0, 22.0), Sense::click());
                        ui.painter().circle_filled(sr.center(), 5.2, dot);
                        if cur_color.as_deref() == Some(code) {
                            ui.painter().circle_stroke(
                                sr.center(),
                                7.0,
                                Stroke::new(1.3_f32, p.text_primary),
                            );
                        }
                        if sresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                            state.push_undo();
                            for n in &mut state.doc.nodes {
                                if sel_ids.contains(&n.id) {
                                    n.color = Some(code.to_string());
                                    dirty = true;
                                }
                            }
                        }
                    }
                    if icon_button(ui, p, Icon::Trash, s.delete_btn, false).clicked() {
                        state.push_undo();
                        state.clear_selection();
                        for nid in &sel_ids {
                            state.doc.remove_node(nid);
                        }
                        dirty = true;
                    }
                }
            });
        });
    ui.ctx()
        .data_mut(|d| d.insert_temp(capsule_id, resp.response.rect));
    dirty
}

/// `W × H` pill under the object while its resize handle is being dragged.
fn render_resize_badge(
    ui: &mut Ui,
    p: &ThemePalette,
    state: &CanvasEditorState,
    canvas_rect: Rect,
) {
    let Some(resz) = state.resizing_node.as_ref() else {
        return;
    };
    let Some(node) = state.doc.nodes.iter().find(|n| n.id == resz.node_id) else {
        return;
    };
    let srect = state
        .viewport
        .world_rect_to_screen(canvas_rect, node_world_rect(node));
    let label = format!(
        "{} × {}",
        node.width.round() as i32,
        node.height.round() as i32
    );
    let galley = ui.fonts_mut(|f| f.layout_no_wrap(label, font_mono(11.0), p.text_primary));
    let pill = Rect::from_center_size(
        pos2(
            srect.center().x,
            (srect.bottom() + 22.0).min(canvas_rect.bottom() - 16.0),
        ),
        vec2(galley.size().x + 16.0, galley.size().y + 8.0),
    );
    let clipped = ui.clip_rect().intersect(canvas_rect);
    if !clipped.intersects(pill) {
        return;
    }
    let painter = ui.painter().with_clip_rect(clipped);
    painter.rect_filled(pill, CornerRadius::same(7), p.bg_elevated);
    painter.rect_stroke(
        pill,
        CornerRadius::same(7),
        Stroke::new(1.0_f32, p.border_subtle),
        egui::StrokeKind::Inside,
    );
    painter.galley(
        pos2(
            pill.center().x - galley.size().x * 0.5,
            pill.center().y - galley.size().y * 0.5,
        ),
        galley,
        p.text_primary,
    );
}

pub(super) fn render_convert_to_note_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CanvasEditorState,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    // 10. Convert Text Card to Note Modal
    let convert_gate_id = egui::Id::unique("canvas_convert_card_foc_gate");
    if let Some((node_id, mut title_draft)) = state.convert_card_modal.clone() {
        let mut keep_open = true;
        let mut confirm = false;
        let folder_preview = state
            .path
            .as_deref()
            .map(canvas_folder_for_path)
            .unwrap_or_else(|| "Canvas".to_string());
        egui::Window::new(s.canvas_convert_modal_title)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(vec2(360.0, 0.0))
            .frame(
                egui::Frame::window(&ctx.global_style())
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(12))
                    .shadow(p.shadow_floating)
                    .inner_margin(Margin::same(16)),
            )
            .show(ctx, |ui| {
                ui.label(
                    egui::RichText::new(format!(
                        "{}: {folder_preview}/",
                        s.canvas_convert_folder_hint
                    ))
                    .font(font_mono(11.5))
                    .color(p.text_muted),
                );
                ui.add_space(8.0);
                let resp = styled_text_input(ui, p, &mut title_draft, "note_title", false, 328.0);
                focus_once(ctx, convert_gate_id, true, resp.id);
                if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    confirm = true;
                }
                if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    keep_open = false;
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if secondary_button(ui, p, None, s.cancel_btn).clicked() {
                        keep_open = false;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if primary_button(
                            ui,
                            p,
                            Some(Icon::FileOutput),
                            s.canvas_convert_confirm,
                            false,
                        )
                        .clicked()
                        {
                            confirm = true;
                        }
                    });
                });
            });
        if confirm {
            actions.push(
                CanvasAction::ConvertCanvasCardToNote {
                    node_id,
                    custom_title: title_draft,
                }
                .into(),
            );
            state.convert_card_modal = None;
        } else if keep_open {
            state.convert_card_modal = Some((node_id, title_draft));
        } else {
            state.convert_card_modal = None;
        }
    } else {
        reset_focus_gate(ctx, convert_gate_id);
    }
}
