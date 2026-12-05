use super::rows::render_entry_row_with_menu_kb;
use super::tree::{
    estimate_folder_height, FolderDragState, FolderNode, ItemDragState, SidebarKbRow, TreeEntry,
};
use crate::i18n::{month_name, strings, Lang};
use crate::ui::components::{context_menu_row, hairline_h};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, lerp_color, with_alpha};
use crate::ui::theme::{font_medium, ThemePalette};
use crate::ui::{CreateItemKind, PagesSortOrder, UiAction, VaultAction, ViewMode};
use eframe::egui;
use eframe::egui::{pos2, vec2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};
use krono_core::daily::is_daily_hub_path;
use krono_core::path::VaultFileKind;
use std::collections::HashSet;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_folder_node(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    prefix: &str,
    node: &FolderNode<'_>,
    depth: usize,
    selected_path: Option<&str>,
    selected_collection_path: Option<&str>,
    selected_canvas_path: Option<&str>,
    view_mode: ViewMode,
    expanded_folders: &HashSet<String>,
    pinned_folders: &[String],
    folder_order: &[String],
    pages_sort: PagesSortOrder,
    compact_touch: bool,
    active_item_drag: Option<&ItemDragState>,
    drop_target: &mut Option<String>,
    kb_sel: Option<(&str, bool)>,
    kb_rows: &mut Vec<SidebarKbRow>,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let indent = (depth as f32) * 14.0;
    let folder_h = if compact_touch { 34.0 } else { 25.0 };
    let is_diary_root_lvl = prefix.eq_ignore_ascii_case("daily");
    let is_diary_boards_lvl =
        prefix.eq_ignore_ascii_case("daily/boards") || prefix.starts_with("daily/boards/");
    let in_daily_notes =
        is_diary_root_lvl || (prefix.starts_with("daily/") && !is_diary_boards_lvl);

    let mut subfolders: Vec<(&String, &FolderNode<'_>)> = node.subfolders.iter().collect();
    if is_diary_root_lvl {
        subfolders.sort_by(|(a, _), (b, _)| {
            let a_boards = a.eq_ignore_ascii_case("boards");
            let b_boards = b.eq_ignore_ascii_case("boards");
            a_boards.cmp(&b_boards).then_with(|| b.cmp(a))
        });
    } else if in_daily_notes || is_diary_boards_lvl {
        subfolders.reverse();
    } else {
        subfolders.sort_by(|(a, _), (b, _)| {
            let pa = if prefix.is_empty() {
                (*a).clone()
            } else {
                format!("{prefix}/{a}")
            };
            let pb = if prefix.is_empty() {
                (*b).clone()
            } else {
                format!("{prefix}/{b}")
            };
            let a_pin = pinned_folders.contains(&pa);
            let b_pin = pinned_folders.contains(&pb);
            let a_ord = folder_order
                .iter()
                .position(|x| x == &pa)
                .unwrap_or(usize::MAX);
            let b_ord = folder_order
                .iter()
                .position(|x| x == &pb)
                .unwrap_or(usize::MAX);
            b_pin
                .cmp(&a_pin)
                .then_with(|| a_ord.cmp(&b_ord))
                .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
        });
    }

    let folder_drag_id = egui::Id::unique("krono_folder_drag");
    let mut drag_state = ui
        .ctx()
        .data(|d| d.get_temp::<FolderDragState>(folder_drag_id));
    let mut sibling_rects: Vec<(usize, String, bool, Rect)> = Vec::new();
    let active_drag = drag_state
        .as_ref()
        .filter(|st| st.active && st.parent_prefix == prefix)
        .cloned();
    let src_group_pos = active_drag.as_ref().map(|st| {
        subfolders
            .iter()
            .take_while(|(fname, _)| {
                let fp = if prefix.is_empty() {
                    (*fname).clone()
                } else {
                    format!("{prefix}/{fname}")
                };
                fp != st.folder_path
            })
            .filter(|(fname, _)| {
                let fp = if prefix.is_empty() {
                    (*fname).clone()
                } else {
                    format!("{prefix}/{fname}")
                };
                let is_inner = is_diary_root_lvl && fname.eq_ignore_ascii_case("boards")
                    || in_daily_notes
                    || is_diary_boards_lvl;
                !is_inner && pinned_folders.contains(&fp) == st.is_pinned
            })
            .count()
    });
    let mut group_idx_counter = [0usize, 0usize];

    for (sib_idx, (folder_name, child)) in subfolders.into_iter().enumerate() {
        let folder_path = if prefix.is_empty() {
            folder_name.clone()
        } else {
            format!("{prefix}/{folder_name}")
        };
        let is_open = expanded_folders.contains(&folder_path);
        let is_daily_root = prefix.is_empty() && folder_name.eq_ignore_ascii_case("daily");
        let is_daily_boards = is_diary_root_lvl && folder_name.eq_ignore_ascii_case("boards");
        let is_daily_inner = is_daily_boards || in_daily_notes || is_diary_boards_lvl;
        let is_pinned = !is_daily_inner && pinned_folders.contains(&folder_path);
        let my_g_idx = if !is_daily_inner {
            let slot = usize::from(is_pinned);
            let cur = group_idx_counter[slot];
            group_idx_counter[slot] += 1;
            cur
        } else {
            0
        };
        let display_folder_name = if is_daily_root {
            s.diary_section.to_string()
        } else if is_daily_boards {
            s.diary_boards_folder.to_string()
        } else if prefix.starts_with("daily/") && folder_name.len() == 2 {
            if let Ok(m) = folder_name.parse::<u32>() {
                if (1..=12).contains(&m) {
                    format!("{folder_name} · {}", month_name(lang, m))
                } else {
                    folder_name.clone()
                }
            } else {
                folder_name.clone()
            }
        } else {
            folder_name.clone()
        };

        let w = ui.available_width().max(60.0);
        let sense = if is_daily_inner || compact_touch {
            Sense::click()
        } else {
            Sense::click_and_drag()
        };
        let (base_rect, resp) = ui.allocate_exact_size(vec2(w, folder_h), sense);
        if !is_daily_inner {
            sibling_rects.push((sib_idx, folder_path.clone(), is_pinned, base_rect));
            if resp.drag_started() {
                if let Some(pos) = ui.ctx().pointer_interact_pos() {
                    drag_state = Some(FolderDragState {
                        parent_prefix: prefix.to_string(),
                        folder_path: folder_path.clone(),
                        label: display_folder_name.clone(),
                        is_daily_root,
                        is_pinned,
                        start_pos: pos,
                        grab_offset_y: (pos.y - base_rect.top()).clamp(4.0, folder_h - 4.0),
                        row_rect: base_rect,
                        target_in_group: my_g_idx,
                        active: false,
                    });
                }
            }
        }
        let is_dragging_this = active_drag
            .as_ref()
            .is_some_and(|st| st.folder_path == folder_path);
        let target_shift_y = if let (Some(st), Some(src_g)) = (&active_drag, src_group_pos) {
            if !is_daily_inner && is_pinned == st.is_pinned && !is_dragging_this {
                let shift_amt = folder_h + ui.spacing().item_spacing.y;
                if st.target_in_group > src_g && my_g_idx > src_g && my_g_idx <= st.target_in_group
                {
                    -shift_amt
                } else if st.target_in_group < src_g
                    && my_g_idx >= st.target_in_group
                    && my_g_idx < src_g
                {
                    shift_amt
                } else {
                    0.0
                }
            } else {
                0.0
            }
        } else {
            0.0
        };
        let shift_y = crate::ui::motion::anim_value_smooth(
            ui.ctx(),
            ui.make_persistent_id(("fld_shift_y", &folder_path)),
            target_shift_y,
            0.11,
        );
        let rect = base_rect.translate(vec2(0.0, shift_y));

        let open_t = anim_bool_eased(
            ui.ctx(),
            ui.make_persistent_id(("fld_open", &folder_path)),
            is_open,
            0.12,
        );
        if !is_dragging_this {
            let hov = anim_bool_eased(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.10);
            if hov > 0.01 {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), with_alpha(p.bg_hover, hov));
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
            let chev_col = lerp_color(p.text_muted, p.text_secondary, hov);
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
            let g = ui
                .painter()
                .layout_no_wrap(display_folder_name, font_medium(12.5), txt_col);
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
                    Rect::from_center_size(
                        pos2(rect.right() - 10.0, rect.center().y),
                        vec2(11.0, 11.0),
                    ),
                    Icon::Pin,
                    p.accent_text,
                );
            }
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
                        *drop_target = Some(folder_path.clone());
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
        kb_rows.push(SidebarKbRow::Folder {
            path: folder_path.clone(),
            is_open,
        });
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
            actions.push(VaultAction::ToggleFolder(folder_path.clone()).into());
        }
        if !is_daily_inner {
            let folder_ctx = folder_path.clone();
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
                    if context_menu_row(ui, p, Icon::Document, s.folder_ctx_new_note, false)
                        .clicked()
                    {
                        actions.push(
                            VaultAction::CreateInFolder {
                                folder: folder_ctx.clone(),
                                kind: CreateItemKind::Note,
                            }
                            .into(),
                        );
                        ui.close();
                    }
                    if context_menu_row(ui, p, Icon::Board, s.folder_ctx_new_board, false).clicked()
                    {
                        actions.push(
                            VaultAction::CreateInFolder {
                                folder: folder_ctx.clone(),
                                kind: CreateItemKind::Board,
                            }
                            .into(),
                        );
                        ui.close();
                    }
                    if context_menu_row(ui, p, Icon::Table, s.folder_ctx_new_table, false).clicked()
                    {
                        actions.push(
                            VaultAction::CreateInFolder {
                                folder: folder_ctx.clone(),
                                kind: CreateItemKind::Table,
                            }
                            .into(),
                        );
                        ui.close();
                    }
                    if context_menu_row(ui, p, Icon::Canvas, s.folder_ctx_new_canvas, false)
                        .clicked()
                    {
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

        if open_t > 0.005 {
            let height_id = ui.make_persistent_id(("fld_h", &folder_path, compact_touch));
            let guide_x = (rect.left() + 8.0 + indent).round();

            if open_t >= 0.995 {
                let inner = ui.vertical(|ui| {
                    render_folder_node(
                        ui,
                        p,
                        lang,
                        &folder_path,
                        child,
                        depth + 1,
                        selected_path,
                        selected_collection_path,
                        selected_canvas_path,
                        view_mode,
                        expanded_folders,
                        pinned_folders,
                        folder_order,
                        pages_sort,
                        compact_touch,
                        active_item_drag,
                        drop_target,
                        kb_sel,
                        kb_rows,
                        actions,
                    );
                });
                let r = inner.response.rect;
                ui.data_mut(|d| d.insert_temp(height_id, r.height()));
                if r.height() >= 8.0 {
                    ui.painter().line_segment(
                        [
                            pos2(guide_x, r.top() + 2.0),
                            pos2(guide_x, r.bottom() - 4.0),
                        ],
                        Stroke::new(1.0_f32, p.border_hairline),
                    );
                }
            } else {
                let est_h = estimate_folder_height(
                    child,
                    &folder_path,
                    expanded_folders,
                    ui.spacing().item_spacing.y,
                    compact_touch,
                );
                let full_h = ui.data(|d| d.get_temp::<f32>(height_id)).unwrap_or(est_h);
                let visible_h = (full_h * open_t).round().max(0.0);
                if visible_h > 0.5 {
                    let (clip_rect, _) = ui.allocate_exact_size(vec2(w, visible_h), Sense::hover());
                    let content_rect =
                        Rect::from_min_size(clip_rect.min, vec2(w, full_h.max(visible_h) + 8.0));
                    let mut child_ui = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(content_rect)
                            .layout(egui::Layout::top_down(egui::Align::LEFT)),
                    );
                    child_ui.set_clip_rect(ui.clip_rect().intersect(clip_rect));
                    child_ui.multiply_opacity(open_t);
                    render_folder_node(
                        &mut child_ui,
                        p,
                        lang,
                        &folder_path,
                        child,
                        depth + 1,
                        selected_path,
                        selected_collection_path,
                        selected_canvas_path,
                        view_mode,
                        expanded_folders,
                        pinned_folders,
                        folder_order,
                        pages_sort,
                        compact_touch,
                        active_item_drag,
                        drop_target,
                        None,
                        &mut Vec::new(),
                        actions,
                    );
                    let measured_h = child_ui.min_rect().height();
                    if measured_h > 1.0 {
                        ui.data_mut(|d| d.insert_temp(height_id, measured_h));
                    }
                    if clip_rect.height() >= 8.0 {
                        ui.painter().line_segment(
                            [
                                pos2(guide_x, clip_rect.top() + 2.0),
                                pos2(guide_x, clip_rect.bottom() - 4.0),
                            ],
                            Stroke::new(1.0_f32, with_alpha(p.border_hairline, open_t)),
                        );
                    }
                }
            }
        }
    }

    if let Some(mut st) = drag_state.take() {
        if st.parent_prefix == prefix && !sibling_rects.is_empty() {
            let primary_down = ui.input(|i| i.pointer.primary_down());
            let ptr_pos = ui
                .ctx()
                .pointer_interact_pos()
                .or_else(|| ui.ctx().pointer_hover_pos());
            if primary_down {
                if let Some(pos) = ptr_pos {
                    if !st.active && (pos - st.start_pos).length() >= 5.0 {
                        st.active = true;
                    }
                    if st.active {
                        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                        ui.ctx().request_repaint();
                        let group: Vec<(usize, Rect)> = sibling_rects
                            .iter()
                            .filter(|&&(_, _, pin, _)| pin == st.is_pinned)
                            .map(|&(i, _, _, r)| (i, r))
                            .collect();
                        if !group.is_empty() {
                            let mut new_target = 0usize;
                            for (g_idx, &(_, r)) in group.iter().enumerate() {
                                let thresh = if g_idx < st.target_in_group {
                                    r.center().y - 8.0
                                } else {
                                    r.center().y + 8.0
                                };
                                if pos.y >= thresh {
                                    new_target = g_idx + 1;
                                }
                            }
                            st.target_in_group = new_target.min(group.len().saturating_sub(1));

                            // Target slot placeholder in the vacated gap
                            if let Some((_, target_r)) = group.get(st.target_in_group) {
                                let ph_y = crate::ui::motion::anim_value_smooth(
                                    ui.ctx(),
                                    egui::Id::unique("fld_ph_y"),
                                    target_r.top(),
                                    0.11,
                                );
                                let ph_r = Rect::from_min_size(
                                    pos2(st.row_rect.left(), ph_y),
                                    st.row_rect.size(),
                                );
                                ui.painter().rect_filled(
                                    ph_r,
                                    CornerRadius::same(6),
                                    with_alpha(p.accent, 0.10),
                                );
                                ui.painter().rect_stroke(
                                    ph_r,
                                    CornerRadius::same(6),
                                    Stroke::new(1.0_f32, with_alpha(p.accent, 0.45)),
                                    egui::StrokeKind::Inside,
                                );
                            }

                            // Floating lifted ghost folder row under cursor
                            let min_y = group
                                .first()
                                .map(|(_, r)| r.top())
                                .unwrap_or(st.row_rect.top());
                            let max_y = group
                                .last()
                                .map(|(_, r)| r.top())
                                .unwrap_or(st.row_rect.top());
                            let ghost_y =
                                (pos.y - st.grab_offset_y).clamp(min_y - 4.0, max_y + 4.0);
                            let ghost_r = Rect::from_min_size(
                                pos2(st.row_rect.left() + 2.0, ghost_y),
                                st.row_rect.size(),
                            );
                            let gp = ui.ctx().layer_painter(egui::LayerId::new(
                                egui::Order::Tooltip,
                                egui::Id::unique("krono_folder_drag_ghost"),
                            ));
                            gp.rect_filled(
                                ghost_r.translate(vec2(0.0, 3.0)),
                                CornerRadius::same(7),
                                Color32::from_rgba_unmultiplied(0, 0, 0, 55),
                            );
                            gp.rect_filled(ghost_r, CornerRadius::same(6), p.bg_elevated);
                            gp.rect_stroke(
                                ghost_r,
                                CornerRadius::same(6),
                                Stroke::new(1.2_f32, p.accent),
                                egui::StrokeKind::Inside,
                            );
                            draw_icon(
                                &gp,
                                Rect::from_center_size(
                                    pos2(ghost_r.left() + 23.0 + indent, ghost_r.center().y),
                                    vec2(14.0, 14.0),
                                ),
                                if st.is_daily_root {
                                    Icon::CalendarDays
                                } else {
                                    Icon::Folder
                                },
                                p.accent_text,
                            );
                            let gg = ui.ctx().fonts_mut(|f| {
                                f.layout_no_wrap(
                                    st.label.clone(),
                                    font_medium(12.5),
                                    p.text_primary,
                                )
                            });
                            gp.galley(
                                pos2(
                                    ghost_r.left() + 35.0 + indent,
                                    ghost_r.center().y - gg.size().y * 0.5,
                                ),
                                gg,
                                p.text_primary,
                            );
                        }
                    }
                }
                ui.ctx().data_mut(|d| d.insert_temp(folder_drag_id, st));
            } else {
                if st.active {
                    let group: Vec<(usize, Rect)> = sibling_rects
                        .iter()
                        .filter(|&&(_, _, pin, _)| pin == st.is_pinned)
                        .map(|&(i, _, _, r)| (i, r))
                        .collect();
                    if let Some(&(global_to_index, _)) = group.get(st.target_in_group) {
                        actions.push(
                            VaultAction::ReorderFolder {
                                parent_prefix: st.parent_prefix,
                                folder_path: st.folder_path,
                                to_index: global_to_index,
                            }
                            .into(),
                        );
                    }
                }
                ui.ctx()
                    .data_mut(|d| d.remove::<FolderDragState>(folder_drag_id));
            }
        }
    }

    let mut sorted_entries = node.entries.clone();
    if in_daily_notes {
        sorted_entries.sort_by(|a, b| {
            let ah = is_daily_hub_path(a.path());
            let bh = is_daily_hub_path(b.path());
            bh.cmp(&ah).then_with(|| b.path().cmp(a.path()))
        });
    } else {
        match pages_sort {
            PagesSortOrder::NameAsc => {
                sorted_entries.sort_by_key(|a| a.title().to_lowercase());
            }
            PagesSortOrder::ModifiedDesc => {
                sorted_entries.sort_by(|a, b| {
                    b.modified()
                        .cmp(&a.modified())
                        .then_with(|| a.title().to_lowercase().cmp(&b.title().to_lowercase()))
                });
            }
            PagesSortOrder::NameDesc => {
                sorted_entries.sort_by_key(|a| std::cmp::Reverse(a.title().to_lowercase()));
            }
        }
    }

    for entry in sorted_entries {
        let kb_row = match entry {
            TreeEntry::Note(n) => SidebarKbRow::Note(n.path.clone()),
            TreeEntry::Collection(c) if c.kind == VaultFileKind::Canvas => {
                SidebarKbRow::Canvas(c.path.clone())
            }
            TreeEntry::Collection(c) => SidebarKbRow::Collection(c.path.clone()),
        };
        kb_rows.push(kb_row);
        let is_selected = entry.is_selected(
            view_mode,
            selected_path,
            selected_collection_path,
            selected_canvas_path,
        );
        let entry_kb_sel = kb_sel.and_then(
            |(k, moved)| {
                if k == entry.path() {
                    Some(moved)
                } else {
                    None
                }
            },
        );
        render_entry_row_with_menu_kb(
            ui,
            p,
            lang,
            entry,
            ("tree_row", entry.path()),
            false,
            is_selected,
            entry_kb_sel,
            indent,
            compact_touch,
            actions,
        );
    }
}
