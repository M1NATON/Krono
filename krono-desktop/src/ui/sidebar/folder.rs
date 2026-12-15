use super::tree::{is_folder_move_allowed, FolderDragState, FolderRowGeom, ItemDragState};
use crate::i18n::{strings, Lang};
use crate::ui::components::{context_menu_row, hairline_h};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, lerp_color, with_alpha};
use crate::ui::theme::{font_medium, ThemePalette};
use crate::ui::{CreateItemKind, UiAction, VaultAction};
use eframe::egui;
use eframe::egui::{pos2, vec2, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};

#[allow(clippy::too_many_arguments)]
pub(super) fn render_flat_folder_row(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    folder_path: &str,
    parent_prefix: &str,
    display_folder_name: &str,
    depth: usize,
    is_open: bool,
    is_pinned: bool,
    is_daily_root: bool,
    is_daily_boards: bool,
    is_daily_inner: bool,
    compact_touch: bool,
    vault_folders: &[String],
    active_item_drag: Option<&ItemDragState>,
    drop_target: &mut Option<String>,
    kb_sel: Option<(&str, bool)>,
    folder_geoms: &mut Vec<FolderRowGeom>,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let indent = (depth as f32) * 14.0;
    let glass = crate::ui::empty_state::get_frame_bg_art(ui.ctx()).glass_ui;
    let folder_h = if compact_touch { 38.0 } else { 30.0 };
    let folder_drag_id = egui::Id::unique("krono_folder_drag");
    let active_drag = ui
        .ctx()
        .data(|d| d.get_temp::<FolderDragState>(folder_drag_id))
        .filter(|st| st.active);

    let w = ui.available_width().max(60.0);
    let sense = if is_daily_inner || compact_touch {
        Sense::click()
    } else {
        Sense::click_and_drag()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(w, folder_h), sense);
    folder_geoms.push(FolderRowGeom {
        parent_prefix: parent_prefix.to_string(),
        folder_path: folder_path.to_string(),
        is_pinned,
        is_daily_inner,
        is_open,
        rect,
    });
    if !is_daily_inner && resp.drag_started() {
        if let Some(pos) = ui.ctx().pointer_interact_pos() {
            let st = FolderDragState {
                parent_prefix: parent_prefix.to_string(),
                folder_path: folder_path.to_string(),
                label: display_folder_name.to_string(),
                is_daily_root,
                is_pinned,
                start_pos: pos,
                drop_target: None,
                active: false,
            };
            ui.ctx().data_mut(|d| d.insert_temp(folder_drag_id, st));
        }
    }
    let is_dragging_this = active_drag
        .as_ref()
        .is_some_and(|st| st.folder_path == folder_path);

    let open_t = anim_bool_eased(
        ui.ctx(),
        ui.make_persistent_id(("fld_open", folder_path)),
        is_open,
        0.12,
    );
    let hov = if is_dragging_this {
        0.0
    } else {
        anim_bool_eased(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.10)
    };
    if hov > 0.01 {
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(7),
            with_alpha(p.surface_hover(glass), hov),
        );
    }
    let chev_center = pos2(rect.left() + 8.0 + indent, rect.center().y);
    let angle = open_t * std::f32::consts::FRAC_PI_2;
    let (sin_a, cos_a) = angle.sin_cos();
    let rot_pt = |lx: f32, ly: f32| -> egui::Pos2 {
        pos2(
            chev_center.x + lx * cos_a - ly * sin_a,
            chev_center.y + lx * sin_a + ly * cos_a,
        )
    };
    let chev_col = if is_dragging_this {
        with_alpha(p.text_muted, 0.38)
    } else {
        lerp_color(p.text_secondary, p.text_primary, hov)
    };
    ui.painter().add(egui::Shape::line(
        vec![rot_pt(-1.8, -3.2), rot_pt(1.8, 0.0), rot_pt(-1.8, 3.2)],
        Stroke::new(1.4_f32, chev_col),
    ));
    let f_rect = Rect::from_center_size(
        pos2(rect.left() + 23.0 + indent, rect.center().y),
        vec2(14.0, 14.0),
    );
    let f_icon = if is_daily_root {
        Icon::CalendarDays
    } else if is_daily_boards {
        Icon::Board
    } else if open_t >= 0.45 {
        Icon::FolderOpen
    } else {
        Icon::Folder
    };
    draw_icon(
        ui.painter(),
        f_rect,
        f_icon,
        if is_daily_root || is_daily_boards {
            p.accent_text
        } else {
            p.text_secondary
        },
    );
    let txt_col = lerp_color(p.text_secondary, p.text_primary, hov);
    let g =
        ui.painter()
            .layout_no_wrap(display_folder_name.to_string(), font_medium(12.5), txt_col);
    ui.painter().galley(
        pos2(
            rect.left() + 35.0 + indent,
            rect.center().y - g.size().y * 0.5,
        ),
        g,
        txt_col,
    );
    if is_pinned {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(11.0, 11.0)),
            Icon::Pin,
            p.accent_text,
        );
    }
    if !is_daily_inner {
        if let Some(drag) = active_item_drag {
            let src_parent = drag.path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
            if src_parent != folder_path {
                let hovered_drop = ui
                    .ctx()
                    .pointer_interact_pos()
                    .or_else(|| ui.ctx().pointer_hover_pos())
                    .is_some_and(|pos| rect.contains(pos));
                if hovered_drop {
                    *drop_target = Some(folder_path.to_string());
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(6),
                        with_alpha(p.accent, 0.16),
                    );
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(6),
                        Stroke::new(1.5_f32, p.accent),
                        egui::StrokeKind::Inside,
                    );
                }
            }
        }
    }
    if let Some((sel_k, moved)) = kb_sel {
        if sel_k == folder_path {
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.5_f32, p.accent),
                egui::StrokeKind::Inside,
            );
            if moved {
                resp.scroll_to_me(Some(egui::Align::Center));
            }
        }
    }
    let resp = resp.on_hover_cursor(if is_dragging_this {
        CursorIcon::Grabbing
    } else {
        CursorIcon::PointingHand
    });
    if resp.clicked() {
        actions.push(VaultAction::ToggleFolder(folder_path.to_string()).into());
    }
    if !is_daily_inner {
        let folder_ctx = folder_path.to_string();
        resp.context_menu(|ui| {
            ui.set_min_width(172.0);
            let pin_lbl = if is_pinned {
                s.folder_ctx_unpin
            } else {
                s.folder_ctx_pin
            };
            let pin_ic = if is_pinned { Icon::PinOff } else { Icon::Pin };
            if context_menu_row(ui, p, pin_ic, pin_lbl, false).clicked() {
                actions.push(VaultAction::TogglePinFolder(folder_ctx.clone()).into());
                ui.close();
            }
            if !is_daily_root {
                ui.add_space(3.0);
                hairline_h(ui, p);
                ui.add_space(3.0);
                if context_menu_row(ui, p, Icon::Document, s.folder_ctx_new_note, false).clicked() {
                    actions.push(
                        VaultAction::CreateInFolder {
                            folder: folder_ctx.clone(),
                            kind: CreateItemKind::Note,
                        }
                        .into(),
                    );
                    ui.close();
                }
                if context_menu_row(ui, p, Icon::Board, s.folder_ctx_new_board, false).clicked() {
                    actions.push(
                        VaultAction::CreateInFolder {
                            folder: folder_ctx.clone(),
                            kind: CreateItemKind::Board,
                        }
                        .into(),
                    );
                    ui.close();
                }
                if context_menu_row(ui, p, Icon::Table, s.folder_ctx_new_table, false).clicked() {
                    actions.push(
                        VaultAction::CreateInFolder {
                            folder: folder_ctx.clone(),
                            kind: CreateItemKind::Table,
                        }
                        .into(),
                    );
                    ui.close();
                }
                if context_menu_row(ui, p, Icon::Canvas, s.folder_ctx_new_canvas, false).clicked() {
                    actions.push(
                        VaultAction::CreateInFolder {
                            folder: folder_ctx.clone(),
                            kind: CreateItemKind::Canvas,
                        }
                        .into(),
                    );
                    ui.close();
                }
                ui.add_space(3.0);
                hairline_h(ui, p);
                ui.add_space(3.0);
                if context_menu_row(ui, p, Icon::Folder, s.folder_ctx_new_subfolder, false)
                    .clicked()
                {
                    actions.push(VaultAction::StartCreateSubfolder(folder_ctx.clone()).into());
                    ui.close();
                }
                let can_move_to_root = is_folder_move_allowed(folder_path, "");
                let move_targets: Vec<&String> = vault_folders
                    .iter()
                    .filter(|dest| is_folder_move_allowed(folder_path, dest))
                    .collect();
                if can_move_to_root || !move_targets.is_empty() {
                    ui.menu_button(s.folder_ctx_move_to, |ui| {
                        ui.set_min_width(172.0);
                        if can_move_to_root
                            && context_menu_row(
                                ui,
                                p,
                                Icon::Folder,
                                s.folder_ctx_move_to_root,
                                false,
                            )
                            .clicked()
                        {
                            actions.push(
                                VaultAction::MoveFolderToFolder {
                                    src_folder: folder_ctx.clone(),
                                    dest_parent: String::new(),
                                }
                                .into(),
                            );
                            ui.close();
                        }
                        if can_move_to_root && !move_targets.is_empty() {
                            ui.add_space(3.0);
                            hairline_h(ui, p);
                            ui.add_space(3.0);
                        }
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for dest in &move_targets {
                                    if context_menu_row(ui, p, Icon::Folder, dest, false).clicked()
                                    {
                                        actions.push(
                                            VaultAction::MoveFolderToFolder {
                                                src_folder: folder_ctx.clone(),
                                                dest_parent: (*dest).clone(),
                                            }
                                            .into(),
                                        );
                                        ui.close();
                                    }
                                }
                            });
                    });
                }
                ui.add_space(3.0);
                hairline_h(ui, p);
                ui.add_space(3.0);
                if context_menu_row(ui, p, Icon::Trash, s.folder_ctx_delete, true).clicked() {
                    actions.push(VaultAction::DeleteFolder(folder_ctx).into());
                    ui.close();
                }
            }
        });
    }
    if depth > 0 {
        let guide_x = (rect.left() + 8.0 + ((depth - 1) as f32) * 14.0).round();
        ui.painter().line_segment(
            [pos2(guide_x, rect.top()), pos2(guide_x, rect.bottom())],
            Stroke::new(1.0_f32, p.border_hairline),
        );
    }
}
