use super::folder::render_flat_folder_row;
use super::rows::{render_entry_row_with_menu, render_entry_row_with_menu_kb};
use super::tree::{
    build_flat_sidebar_tree, is_folder_move_allowed, resolve_folder_drop_target, sidebar_cache_key,
    CachedSidebarTree, FlatSidebarRow, FolderDragState, FolderDropZone, FolderRowGeom,
    ItemDragState, SidebarKbRow,
};
use crate::i18n::{strings, Lang};
use crate::storage::index::CollectionMeta;
use crate::ui::components::{context_menu_row, section_heading, tag_chip};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_medium, font_mono, ThemePalette};
use crate::ui::{
    CanvasAction, CollectionAction, CreateItemKind, FocusZone, NoteAction, PagesKindFilter,
    PagesSortOrder, PagesTreeUiState, ShellAction, SidebarModulesState, UiAction, VaultAction,
    ViewMode,
};
use eframe::egui;
use eframe::egui::{pos2, vec2, Color32, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};
use krono_core::note::NoteMeta;
use krono_core::path::VaultFileKind;
use std::collections::HashSet;
use std::sync::Arc;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_pages_and_tags_tree_inner(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    notes: &[NoteMeta],
    collections: &[CollectionMeta],
    vault_folders: &[String],
    tag_counts: &[(String, usize)],
    selected_path: Option<&str>,
    selected_collection_path: Option<&str>,
    selected_canvas_path: Option<&str>,
    active_tags: &[String],
    expanded_folders: &HashSet<String>,
    pinned_folders: &[String],
    folder_order: &[String],
    view_mode: ViewMode,
    show_tags_cloud: bool,
    compact_touch: bool,
    show_inline_header: bool,
    modules: Option<&SidebarModulesState>,
    pages_ui: &mut PagesTreeUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    render_pages_tree_impl(
        ui,
        p,
        lang,
        notes,
        collections,
        vault_folders,
        tag_counts,
        selected_path,
        selected_collection_path,
        selected_canvas_path,
        active_tags,
        expanded_folders,
        pinned_folders,
        folder_order,
        view_mode,
        show_tags_cloud,
        compact_touch,
        show_inline_header,
        None,
        modules,
        pages_ui,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_pages_tree_virtualized(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    notes: &[NoteMeta],
    collections: &[CollectionMeta],
    vault_folders: &[String],
    tag_counts: &[(String, usize)],
    selected_path: Option<&str>,
    selected_collection_path: Option<&str>,
    selected_canvas_path: Option<&str>,
    active_tags: &[String],
    expanded_folders: &HashSet<String>,
    pinned_folders: &[String],
    folder_order: &[String],
    view_mode: ViewMode,
    max_scroll_h: f32,
    modules: Option<&SidebarModulesState>,
    pages_ui: &mut PagesTreeUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    render_pages_tree_impl(
        ui,
        p,
        lang,
        notes,
        collections,
        vault_folders,
        tag_counts,
        selected_path,
        selected_collection_path,
        selected_canvas_path,
        active_tags,
        expanded_folders,
        pinned_folders,
        folder_order,
        view_mode,
        false,
        false,
        false,
        Some(max_scroll_h),
        modules,
        pages_ui,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_pages_tree_impl(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    notes: &[NoteMeta],
    collections: &[CollectionMeta],
    vault_folders: &[String],
    tag_counts: &[(String, usize)],
    selected_path: Option<&str>,
    selected_collection_path: Option<&str>,
    selected_canvas_path: Option<&str>,
    active_tags: &[String],
    expanded_folders: &HashSet<String>,
    pinned_folders: &[String],
    folder_order: &[String],
    view_mode: ViewMode,
    show_tags_cloud: bool,
    compact_touch: bool,
    show_inline_header: bool,
    virtual_max_h: Option<f32>,
    modules: Option<&SidebarModulesState>,
    pages_ui: &mut PagesTreeUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let cache_key = sidebar_cache_key(
        pages_ui.vault_revision,
        *pages_ui.filter,
        *pages_ui.sort,
        *pages_ui.tag_mode,
        *pages_ui.show_system_folders,
        lang,
        active_tags,
        expanded_folders,
        pinned_folders,
        folder_order,
        modules,
        notes.len(),
        collections.len(),
        vault_folders.len(),
    );
    let cache_id = egui::Id::unique("krono_sidebar_flat_cache");
    let cached: Arc<CachedSidebarTree> = match ui
        .ctx()
        .data(|d| d.get_temp::<Arc<CachedSidebarTree>>(cache_id))
    {
        Some(existing) if existing.key == cache_key => existing,
        _ => {
            let built = Arc::new(build_flat_sidebar_tree(
                cache_key,
                notes,
                collections,
                vault_folders,
                active_tags,
                expanded_folders,
                pinned_folders,
                folder_order,
                *pages_ui.filter,
                *pages_ui.sort,
                *pages_ui.tag_mode,
                *pages_ui.show_system_folders,
                lang,
                modules,
            ));
            ui.ctx()
                .data_mut(|d| d.insert_temp(cache_id, Arc::clone(&built)));
            built
        }
    };

    if virtual_max_h.is_none() && !cached.pinned.is_empty() {
        ui.horizontal(|ui| {
            section_heading(ui, p, s.pinned_section);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(cached.pinned.len().to_string())
                        .font(font_mono(11.0))
                        .color(p.text_muted),
                );
            });
        });
        ui.add_space(4.0);
        for &entry_ref in &cached.pinned {
            let entry = entry_ref.resolve(notes, collections);
            render_entry_row_with_menu(
                ui,
                p,
                lang,
                entry,
                ("pin_row", entry.path()),
                true,
                entry.is_selected(
                    view_mode,
                    selected_path,
                    selected_collection_path,
                    selected_canvas_path,
                ),
                0.0,
                compact_touch,
                actions,
            );
        }
        ui.add_space(12.0);
    }

    let notes_n = cached.notes_n;
    let boards_n = cached.boards_n;
    let tables_n = cached.tables_n;
    let canvases_n = cached.canvases_n;
    let filtered_count = cached.filtered_count;
    let total_all = cached.total_all;
    let counts_breakdown = format!(
        "{}: {notes_n} · {}: {boards_n} · {}: {tables_n} · {}: {canvases_n}",
        s.stat_notes_count, s.stat_boards_count, s.stat_tables_count, s.stat_canvases_count,
    );

    if show_inline_header {
        ui.horizontal(|ui| {
            section_heading(ui, p, s.pages_section);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                ui.add_space(4.0);

                let filter_active =
                    *pages_ui.filter_open || *pages_ui.filter != PagesKindFilter::All;
                let (fr, fresp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
                if filter_active || fresp.hovered() {
                    ui.painter().rect_filled(
                        fr,
                        CornerRadius::same(5),
                        if *pages_ui.filter != PagesKindFilter::All {
                            p.accent_soft
                        } else {
                            p.bg_hover
                        },
                    );
                }
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(fr.center(), vec2(12.0, 12.0)),
                    Icon::Filter,
                    if filter_active {
                        p.accent_text
                    } else {
                        p.text_muted
                    },
                );
                if fresp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(s.pages_filter_tooltip)
                    .clicked()
                {
                    *pages_ui.filter_open = !*pages_ui.filter_open;
                }

                let sort_lbl = match *pages_ui.sort {
                    PagesSortOrder::NameAsc => s.sort_az_short,
                    PagesSortOrder::ModifiedDesc => s.sort_recent_short,
                    PagesSortOrder::NameDesc => s.sort_za_short,
                };
                let sort_fg = if *pages_ui.sort != PagesSortOrder::NameAsc {
                    p.accent_text
                } else {
                    p.text_muted
                };
                let sg =
                    ui.painter()
                        .layout_no_wrap(sort_lbl.to_string(), font_mono(10.0), sort_fg);
                let (sr, sresp) =
                    ui.allocate_exact_size(vec2(sg.size().x + 22.0, 19.0), Sense::click());
                if sresp.hovered() || *pages_ui.sort != PagesSortOrder::NameAsc {
                    ui.painter().rect_filled(
                        sr,
                        CornerRadius::same(5),
                        if *pages_ui.sort != PagesSortOrder::NameAsc {
                            p.accent_soft
                        } else {
                            p.bg_hover
                        },
                    );
                }
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(pos2(sr.left() + 9.0, sr.center().y), vec2(11.0, 11.0)),
                    Icon::Sort,
                    sort_fg,
                );
                ui.painter().galley(
                    pos2(sr.left() + 17.0, sr.center().y - sg.size().y * 0.5),
                    sg,
                    sort_fg,
                );
                if sresp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(s.pages_sort_tooltip)
                    .clicked()
                {
                    *pages_ui.sort = match *pages_ui.sort {
                        PagesSortOrder::NameAsc => PagesSortOrder::ModifiedDesc,
                        PagesSortOrder::ModifiedDesc => PagesSortOrder::NameDesc,
                        PagesSortOrder::NameDesc => PagesSortOrder::NameAsc,
                    };
                }

                if !expanded_folders.is_empty() {
                    let (cr, cresp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    if cresp.hovered() {
                        ui.painter()
                            .rect_filled(cr, CornerRadius::same(4), p.bg_hover);
                    }
                    let cc = cr.center();
                    let col = if cresp.hovered() {
                        p.text_primary
                    } else {
                        p.text_muted
                    };
                    ui.painter().line_segment(
                        [pos2(cc.x - 3.5, cc.y - 3.5), pos2(cc.x, cc.y - 0.8)],
                        Stroke::new(1.3_f32, col),
                    );
                    ui.painter().line_segment(
                        [pos2(cc.x + 3.5, cc.y - 3.5), pos2(cc.x, cc.y - 0.8)],
                        Stroke::new(1.3_f32, col),
                    );
                    ui.painter().line_segment(
                        [pos2(cc.x - 3.5, cc.y + 3.5), pos2(cc.x, cc.y + 0.8)],
                        Stroke::new(1.3_f32, col),
                    );
                    ui.painter().line_segment(
                        [pos2(cc.x + 3.5, cc.y + 3.5), pos2(cc.x, cc.y + 0.8)],
                        Stroke::new(1.3_f32, col),
                    );
                    let col_tip = if lang == Lang::Ru {
                        "Свернуть все папки"
                    } else {
                        "Collapse all folders"
                    };
                    if cresp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(col_tip)
                        .clicked()
                    {
                        actions.push(VaultAction::CollapseAllFolders.into());
                    }
                }

                ui.label(
                    egui::RichText::new(filtered_count.to_string())
                        .font(font_mono(11.0))
                        .color(p.text_muted),
                )
                .on_hover_text(&counts_breakdown);

                let (pr, presp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                if presp.hovered() {
                    ui.painter()
                        .rect_filled(pr, CornerRadius::same(4), p.bg_hover);
                }
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(pr.center(), vec2(12.0, 12.0)),
                    Icon::Plus,
                    if presp.hovered() {
                        p.accent_text
                    } else {
                        p.text_secondary
                    },
                );
                if presp
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(s.action_new_note)
                    .clicked()
                {
                    actions.push(ShellAction::OpenCreateModal(Some(CreateItemKind::Note)).into());
                }
            });
        });
    }

    if *pages_ui.filter_open || *pages_ui.filter != PagesKindFilter::All {
        ui.add_space(4.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (kind, lbl, cnt) in [
                (PagesKindFilter::All, s.filter_all, total_all),
                (PagesKindFilter::Notes, s.filter_notes, notes_n),
                (PagesKindFilter::Boards, s.filter_boards, boards_n),
                (PagesKindFilter::Tables, s.filter_tables, tables_n),
                (PagesKindFilter::Canvases, s.filter_canvases, canvases_n),
            ] {
                let sel = *pages_ui.filter == kind;
                let fg = if sel { p.accent_text } else { p.text_secondary };
                let g = ui
                    .painter()
                    .layout_no_wrap(format!("{lbl} {cnt}"), font_medium(10.5), fg);
                let (r, resp) =
                    ui.allocate_exact_size(vec2(g.size().x + 11.0, 19.0), Sense::click());
                ui.painter().rect_filled(
                    r,
                    CornerRadius::same(5),
                    if sel {
                        p.accent_soft
                    } else if resp.hovered() {
                        p.bg_hover
                    } else {
                        p.bg_elevated
                    },
                );
                if sel {
                    ui.painter().rect_stroke(
                        r,
                        CornerRadius::same(5),
                        Stroke::new(1.0_f32, p.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.painter().galley(
                    pos2(
                        r.center().x - g.size().x * 0.5,
                        r.center().y - g.size().y * 0.5,
                    ),
                    g,
                    fg,
                );
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    *pages_ui.filter = kind;
                }
            }
        });
    }
    ui.add_space(4.0);

    let item_drag_id = egui::Id::unique("krono_item_drag");
    let mut item_drag = ui.ctx().data(|d| d.get_temp::<ItemDragState>(item_drag_id));
    let ptr_pos = ui
        .ctx()
        .pointer_interact_pos()
        .or_else(|| ui.ctx().pointer_hover_pos());
    let primary_down = ui.input(|i| i.pointer.primary_down());
    if let Some(st) = item_drag.as_mut() {
        if primary_down {
            if let Some(pos) = ptr_pos {
                if !st.active && (pos - st.start_pos).length() >= 5.0 {
                    st.active = true;
                }
            }
        }
    }
    let active_item_drag = item_drag.as_ref().filter(|st| st.active).cloned();
    let mut drop_target: Option<String> = None;

    let mut kb_moved = false;
    let kb_active = !compact_touch
        && pages_ui.kb_nav.focus_zone == FocusZone::Sidebar
        && !ui.ctx().egui_wants_keyboard_input();
    let kb_rows_id = egui::Id::unique("krono_sidebar_kb_rows");
    if kb_active {
        let prev_rows: Vec<SidebarKbRow> = ui
            .ctx()
            .data(|d| d.get_temp(kb_rows_id))
            .unwrap_or_default();
        if !prev_rows.is_empty() {
            let mut cur_idx = pages_ui
                .kb_nav
                .sidebar_selected_key
                .as_deref()
                .and_then(|k| prev_rows.iter().position(|r| r.key() == k))
                .or_else(|| {
                    let active_file = match view_mode {
                        ViewMode::Collection => selected_collection_path,
                        ViewMode::Canvas => selected_canvas_path,
                        _ => selected_path,
                    };
                    active_file.and_then(|af| prev_rows.iter().position(|r| r.key() == af))
                })
                .unwrap_or(0);

            if ui.input(|i| i.key_pressed(egui::Key::ArrowDown)) {
                cur_idx = (cur_idx + 1).min(prev_rows.len() - 1);
                kb_moved = true;
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowUp)) {
                cur_idx = cur_idx.saturating_sub(1);
                kb_moved = true;
            }
            pages_ui.kb_nav.sidebar_selected_key = Some(prev_rows[cur_idx].key().to_string());

            let cur_row = &prev_rows[cur_idx];
            if ui.input(|i| i.key_pressed(egui::Key::ArrowRight)) {
                if let SidebarKbRow::Folder { path, is_open } = cur_row {
                    if !*is_open {
                        actions.push(VaultAction::ToggleFolder(path.clone()).into());
                    }
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::ArrowLeft)) {
                match cur_row {
                    SidebarKbRow::Folder { path, is_open } if *is_open => {
                        actions.push(VaultAction::ToggleFolder(path.clone()).into());
                    }
                    _ => {
                        if let Some((parent, _)) = cur_row.key().rsplit_once('/') {
                            pages_ui.kb_nav.sidebar_selected_key = Some(parent.to_string());
                            kb_moved = true;
                        }
                    }
                }
            } else if ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                match cur_row {
                    SidebarKbRow::Folder { path, .. } => {
                        actions.push(VaultAction::ToggleFolder(path.clone()).into());
                    }
                    SidebarKbRow::Note(p) => {
                        actions.push(NoteAction::OpenNote(p.clone()).into());
                        pages_ui.kb_nav.focus_zone = FocusZone::Editor;
                    }
                    SidebarKbRow::Collection(p) => {
                        actions.push(CollectionAction::OpenCollection(p.clone()).into());
                        pages_ui.kb_nav.focus_zone = FocusZone::Editor;
                    }
                    SidebarKbRow::Canvas(p) => {
                        actions.push(CanvasAction::OpenCanvas(p.clone()).into());
                        pages_ui.kb_nav.focus_zone = FocusZone::Editor;
                    }
                }
            }
        }
    }

    let kb_sel = if kb_active {
        pages_ui
            .kb_nav
            .sidebar_selected_key
            .as_deref()
            .map(|k| (k, kb_moved))
    } else {
        None
    };

    let mut folder_geoms: Vec<FolderRowGeom> = Vec::new();
    let render_flat_row = |ui: &mut Ui,
                           row: &FlatSidebarRow,
                           drop_target: &mut Option<String>,
                           folder_geoms: &mut Vec<FolderRowGeom>,
                           actions: &mut Vec<UiAction>| {
        match row {
            FlatSidebarRow::Folder {
                folder_path,
                parent_prefix,
                display_name,
                depth,
                is_open,
                is_pinned,
                is_daily_root,
                is_daily_boards,
                is_daily_inner,
            } => {
                render_flat_folder_row(
                    ui,
                    p,
                    lang,
                    folder_path,
                    parent_prefix,
                    display_name,
                    *depth,
                    *is_open,
                    *is_pinned,
                    *is_daily_root,
                    *is_daily_boards,
                    *is_daily_inner,
                    compact_touch,
                    active_item_drag.as_ref(),
                    drop_target,
                    kb_sel,
                    folder_geoms,
                    actions,
                );
            }
            FlatSidebarRow::Entry { entry, depth } => {
                let resolved = entry.resolve(notes, collections);
                let is_selected = resolved.is_selected(
                    view_mode,
                    selected_path,
                    selected_collection_path,
                    selected_canvas_path,
                );
                let entry_kb_sel = kb_sel.and_then(|(k, moved)| {
                    if k == resolved.path() {
                        Some(moved)
                    } else {
                        None
                    }
                });
                render_entry_row_with_menu_kb(
                    ui,
                    p,
                    lang,
                    resolved,
                    ("tree_row", resolved.path()),
                    false,
                    is_selected,
                    entry_kb_sel,
                    (*depth as f32) * 14.0,
                    compact_touch,
                    actions,
                );
            }
        }
    };

    if let Some(max_scroll_h) = virtual_max_h {
        let row_h = if compact_touch { 38.0 } else { 28.0 };
        let pinned_prefix = if cached.pinned.is_empty() {
            0
        } else {
            cached.pinned.len() + 2
        };
        let total_rows = pinned_prefix + cached.rows.len();

        let mut sa = egui::ScrollArea::vertical()
            .id_salt("sidebar_tree_scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .max_height(max_scroll_h);
        if kb_moved {
            if let Some(sel_k) = kb_sel.map(|(k, _)| k) {
                if let Some(tree_pos) = cached.kb_rows.iter().position(|r| r.key() == sel_k) {
                    let target_y = ((pinned_prefix + tree_pos) as f32) * row_h;
                    let target_offset = (target_y - max_scroll_h * 0.5).max(0.0);
                    sa = sa.vertical_scroll_offset(target_offset);
                }
            }
        }

        sa.show_rows(ui, row_h, total_rows, |ui, row_range| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for idx in row_range {
                if idx < pinned_prefix {
                    if idx == 0 {
                        ui.allocate_ui_with_layout(
                            vec2(ui.available_width().max(80.0), row_h),
                            egui::Layout::left_to_right(egui::Align::Center),
                            |ui| {
                                section_heading(ui, p, s.pinned_section);
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        ui.add_space(6.0);
                                        ui.label(
                                            egui::RichText::new(cached.pinned.len().to_string())
                                                .font(font_mono(11.0))
                                                .color(p.text_muted),
                                        );
                                    },
                                );
                            },
                        );
                    } else if idx <= cached.pinned.len() {
                        let entry = cached.pinned[idx - 1].resolve(notes, collections);
                        render_entry_row_with_menu(
                            ui,
                            p,
                            lang,
                            entry,
                            ("pin_row", entry.path()),
                            true,
                            entry.is_selected(
                                view_mode,
                                selected_path,
                                selected_collection_path,
                                selected_canvas_path,
                            ),
                            0.0,
                            compact_touch,
                            actions,
                        );
                    } else {
                        ui.allocate_exact_size(
                            vec2(ui.available_width().max(60.0), row_h),
                            Sense::hover(),
                        );
                    }
                } else {
                    let row = &cached.rows[idx - pinned_prefix];
                    render_flat_row(ui, row, &mut drop_target, &mut folder_geoms, actions);
                }
            }
        });
    } else {
        for row in &cached.rows {
            render_flat_row(ui, row, &mut drop_target, &mut folder_geoms, actions);
        }
    }
    if !compact_touch {
        ui.ctx()
            .data_mut(|d| d.insert_temp(kb_rows_id, cached.kb_rows.clone()));
    }

    let folder_drag_id = egui::Id::unique("krono_folder_drag");
    if let Some(mut st) = ui
        .ctx()
        .data(|d| d.get_temp::<FolderDragState>(folder_drag_id))
    {
        if primary_down {
            if let Some(pos) = ptr_pos {
                if !st.active
                    && (pos - st.start_pos).length() >= crate::ui::board_dnd::DRAG_THRESHOLD_PX
                {
                    st.active = true;
                }
                if st.active {
                    ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                    ui.ctx().request_repaint();

                    let mut next_target: Option<(String, FolderDropZone, bool, Rect)> = None;
                    if st.folder_path.contains('/') {
                        let root_w = ui.available_width().max(80.0);
                        let (root_rect, _) =
                            ui.allocate_exact_size(vec2(root_w, 26.0), Sense::hover());
                        let root_hovered = root_rect.contains(pos);
                        ui.painter().rect_filled(
                            root_rect,
                            CornerRadius::same(6),
                            if root_hovered {
                                with_alpha(p.accent, 0.16)
                            } else {
                                with_alpha(p.bg_elevated, 0.65)
                            },
                        );
                        ui.painter().rect_stroke(
                            root_rect,
                            CornerRadius::same(6),
                            Stroke::new(
                                if root_hovered { 1.4_f32 } else { 1.0_f32 },
                                if root_hovered {
                                    p.accent
                                } else {
                                    p.border_hairline
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        let root_lbl = if lang == Lang::Ru {
                            "В корень хранилища"
                        } else {
                            "Move to vault root"
                        };
                        let rg = ui.painter().layout_no_wrap(
                            root_lbl.to_string(),
                            font_medium(11.5),
                            if root_hovered {
                                p.accent_text
                            } else {
                                p.text_muted
                            },
                        );
                        ui.painter().galley(
                            pos2(
                                root_rect.center().x - rg.size().x * 0.5,
                                root_rect.center().y - rg.size().y * 0.5,
                            ),
                            rg,
                            if root_hovered {
                                p.accent_text
                            } else {
                                p.text_muted
                            },
                        );
                        if root_hovered {
                            next_target =
                                Some((String::new(), FolderDropZone::Inside, true, root_rect));
                        }
                    }

                    if next_target.is_none() {
                        next_target = resolve_folder_drop_target(
                            pos.y,
                            &st.folder_path,
                            &st.parent_prefix,
                            st.is_pinned,
                            &folder_geoms,
                        );
                    }

                    if let Some((ref t_path, zone, t_open, t_rect)) = next_target {
                        st.drop_target = Some((t_path.clone(), zone));
                        if zone == FolderDropZone::Inside
                            && !t_open
                            && !t_path.is_empty()
                            && is_folder_move_allowed(&st.folder_path, t_path)
                        {
                            let now = std::time::Instant::now();
                            match &st.hover_expand {
                                Some((prev_p, started)) if prev_p == t_path => {
                                    if now.duration_since(*started).as_millis() >= 550 {
                                        actions
                                            .push(VaultAction::ToggleFolder(t_path.clone()).into());
                                        st.hover_expand = None;
                                    }
                                }
                                _ => {
                                    st.hover_expand = Some((t_path.clone(), now));
                                }
                            }
                        } else {
                            st.hover_expand = None;
                        }

                        match zone {
                            FolderDropZone::Before => {
                                let y = t_rect.top();
                                ui.painter().line_segment(
                                    [pos2(t_rect.left() + 6.0, y), pos2(t_rect.right() - 4.0, y)],
                                    Stroke::new(2.0_f32, p.accent),
                                );
                                ui.painter().circle_filled(
                                    pos2(t_rect.left() + 6.0, y),
                                    3.0,
                                    p.accent,
                                );
                            }
                            FolderDropZone::After => {
                                let y = t_rect.bottom();
                                ui.painter().line_segment(
                                    [pos2(t_rect.left() + 6.0, y), pos2(t_rect.right() - 4.0, y)],
                                    Stroke::new(2.0_f32, p.accent),
                                );
                                ui.painter().circle_filled(
                                    pos2(t_rect.left() + 6.0, y),
                                    3.0,
                                    p.accent,
                                );
                            }
                            FolderDropZone::Inside => {
                                if !t_path.is_empty() {
                                    ui.painter().rect_filled(
                                        t_rect,
                                        CornerRadius::same(6),
                                        with_alpha(p.accent, 0.14),
                                    );
                                    ui.painter().rect_stroke(
                                        t_rect,
                                        CornerRadius::same(6),
                                        Stroke::new(1.0_f32, p.accent),
                                        egui::StrokeKind::Inside,
                                    );
                                }
                            }
                        }
                    } else {
                        st.drop_target = None;
                        st.hover_expand = None;
                    }

                    let gg = ui.ctx().fonts_mut(|f| {
                        f.layout_no_wrap(st.label.clone(), font_medium(12.0), p.text_primary)
                    });
                    let ghost_w = (gg.size().x + 36.0).clamp(100.0, 220.0);
                    let ghost_r = Rect::from_min_size(pos + vec2(12.0, -12.0), vec2(ghost_w, 26.0));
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
                            pos2(ghost_r.left() + 14.0, ghost_r.center().y),
                            vec2(13.0, 13.0),
                        ),
                        if st.is_daily_root {
                            Icon::CalendarDays
                        } else {
                            Icon::Folder
                        },
                        p.accent_text,
                    );
                    gp.galley(
                        pos2(
                            ghost_r.left() + 26.0,
                            ghost_r.center().y - gg.size().y * 0.5,
                        ),
                        gg,
                        p.text_primary,
                    );
                }
            }
            ui.ctx().data_mut(|d| d.insert_temp(folder_drag_id, st));
        } else {
            if st.active {
                if let Some((target_folder, zone)) = st.drop_target.take() {
                    match zone {
                        FolderDropZone::Before | FolderDropZone::After => {
                            actions.push(
                                VaultAction::ReorderFolderRelative {
                                    parent_prefix: st.parent_prefix,
                                    folder_path: st.folder_path,
                                    target_folder,
                                    place_after: zone == FolderDropZone::After,
                                }
                                .into(),
                            );
                        }
                        FolderDropZone::Inside => {
                            actions.push(
                                VaultAction::MoveFolderToFolder {
                                    src_folder: st.folder_path,
                                    dest_parent: target_folder,
                                }
                                .into(),
                            );
                        }
                    }
                }
            }
            ui.ctx()
                .data_mut(|d| d.remove::<FolderDragState>(folder_drag_id));
        }
    }

    if let Some(st) = item_drag {
        if st.active && st.path.contains('/') {
            let root_w = ui.available_width().max(80.0);
            let (root_rect, _) = ui.allocate_exact_size(vec2(root_w, 26.0), Sense::hover());
            let root_hovered = ptr_pos.is_some_and(|pos| root_rect.contains(pos));
            if root_hovered {
                drop_target = Some(String::new());
            }
            ui.painter().rect_filled(
                root_rect,
                CornerRadius::same(6),
                if root_hovered {
                    with_alpha(p.accent, 0.16)
                } else {
                    with_alpha(p.bg_elevated, 0.65)
                },
            );
            ui.painter().rect_stroke(
                root_rect,
                CornerRadius::same(6),
                Stroke::new(
                    if root_hovered { 1.4_f32 } else { 1.0_f32 },
                    if root_hovered {
                        p.accent
                    } else {
                        p.border_hairline
                    },
                ),
                egui::StrokeKind::Inside,
            );
            let root_lbl = if lang == Lang::Ru {
                "В корень хранилища"
            } else {
                "Move to vault root"
            };
            let rg = ui.painter().layout_no_wrap(
                root_lbl.to_string(),
                font_medium(11.5),
                if root_hovered {
                    p.accent_text
                } else {
                    p.text_muted
                },
            );
            ui.painter().galley(
                pos2(
                    root_rect.center().x - rg.size().x * 0.5,
                    root_rect.center().y - rg.size().y * 0.5,
                ),
                rg,
                if root_hovered {
                    p.accent_text
                } else {
                    p.text_muted
                },
            );
        }
        if primary_down {
            if st.active {
                ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
                ui.ctx().request_repaint();
                crate::ui::set_active_workspace_drag(
                    ui.ctx(),
                    crate::ui::WorkspaceDragPayload {
                        path: st.path.clone(),
                        kind: VaultFileKind::from_path(&st.path).unwrap_or(VaultFileKind::Markdown),
                    },
                );
                if let Some(pos) = ptr_pos {
                    let gp = ui.ctx().layer_painter(egui::LayerId::new(
                        egui::Order::Tooltip,
                        egui::Id::unique("krono_item_drag_ghost"),
                    ));
                    let gg = ui.ctx().fonts_mut(|f| {
                        f.layout_no_wrap(st.label.clone(), font_medium(12.0), p.text_primary)
                    });
                    let ghost_w = (gg.size().x + 36.0).clamp(100.0, 220.0);
                    let ghost_r = Rect::from_min_size(pos + vec2(10.0, -12.0), vec2(ghost_w, 26.0));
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
                            pos2(ghost_r.left() + 14.0, ghost_r.center().y),
                            vec2(13.0, 13.0),
                        ),
                        st.icon,
                        p.accent_text,
                    );
                    gp.galley(
                        pos2(
                            ghost_r.left() + 26.0,
                            ghost_r.center().y - gg.size().y * 0.5,
                        ),
                        gg,
                        p.text_primary,
                    );
                }
            }
            ui.ctx().data_mut(|d| d.insert_temp(item_drag_id, st));
        } else {
            if st.active {
                if let Some(target_folder) = drop_target {
                    actions.push(
                        VaultAction::MoveItemToFolder {
                            path: st.path,
                            target_folder,
                        }
                        .into(),
                    );
                } else if let Some(pos) = ptr_pos {
                    let kind =
                        VaultFileKind::from_path(&st.path).unwrap_or(VaultFileKind::Markdown);
                    crate::ui::publish_workspace_drop(
                        ui.ctx(),
                        crate::ui::WorkspaceDragPayload {
                            path: st.path,
                            kind,
                        },
                        pos,
                    );
                }
            }
            ui.ctx()
                .data_mut(|d| d.remove::<ItemDragState>(item_drag_id));
        }
    }

    if show_tags_cloud && !tag_counts.is_empty() {
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            section_heading(ui, p, s.tags_section);
            if !active_tags.is_empty() {
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(6.0);
                    let resp = ui.add(
                        egui::Label::new(
                            egui::RichText::new(s.all_tags_clear)
                                .font(font_medium(11.5))
                                .color(p.accent_text),
                        )
                        .sense(Sense::click()),
                    );
                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        actions.push(NoteAction::ClearTagFilters.into());
                    }
                });
            }
        });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for (tag, _count) in tag_counts {
                let selected = active_tags.iter().any(|at| at.eq_ignore_ascii_case(tag));
                let (resp, _) = tag_chip(ui, p, tag, false);
                if selected {
                    ui.painter().rect_stroke(
                        resp.rect,
                        CornerRadius::same(5),
                        Stroke::new(1.5_f32, p.accent),
                        egui::StrokeKind::Inside,
                    );
                }
                if resp.clicked() {
                    actions.push(NoteAction::ToggleTagFilter(tag.clone()).into());
                }
                let tag_ctx = tag.clone();
                resp.context_menu(|ui| {
                    if context_menu_row(ui, p, Icon::Sparkles, s.tag_rename_ctx, false).clicked() {
                        actions.push(VaultAction::OpenTagRename(Some(tag_ctx)).into());
                        ui.close();
                    }
                });
            }
        });
    }
}
