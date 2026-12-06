use crate::i18n::{strings, Lang};
use crate::ui::components::{
    compact_sync_icon_button, context_menu_row, draw_outer_bottom_border, ghost_sync_button,
    hairline_h, icon_button, paint_badge_dot, segmented_control,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, with_alpha};
use crate::ui::theme::{font_body, font_medium, ThemePalette};
use crate::ui::{
    CanvasAction, CollectionAction, EditorMode, LayoutClass, NavTarget, NoteAction, RecentTabItem,
    SettingsTab, ShellAction, SyncAction, SyncUiState, TopbarDocContext, UiAction, ViewMode,
};
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Layout, Margin, Rect, Sense,
};
use krono_core::{collection::CollectionViewKind, path::VaultFileKind};

#[allow(clippy::too_many_arguments)]
pub fn render_topbar(
    root_ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    mobile_showing_list: bool,
    sidebar_open: bool,
    inspector_open: bool,
    view_mode: ViewMode,
    editor_mode: &mut EditorMode,
    doc: TopbarDocContext<'_>,
    sync: SyncUiState<'_>,
    can_back: bool,
    can_forward: bool,
) -> Vec<UiAction> {
    let ctx = &root_ui.ctx().clone();
    let s = strings(lang);
    let mut actions = Vec::new();
    let is_mobile = layout.is_mobile();
    let height = if is_mobile { 46.0 } else { 42.0 };
    let h_margin: f32 = if is_mobile { 10.0 } else { 16.0 };

    let panel_resp = egui::Panel::top("krono_topbar")
        .show_separator_line(false)
        .exact_size(height)
        .frame(
            egui::Frame::NONE
                .fill(p.bg_canvas)
                .inner_margin(Margin::symmetric(
                    (h_margin).round().clamp(-128.0, 127.0) as i8,
                    6,
                )),
        )
        .show(root_ui, |ui| {
            let inner = ui.max_rect();
            let outer_rect = Rect::from_min_max(
                pos2(inner.left() - h_margin, inner.top() - 6.0),
                pos2(inner.right() + h_margin, inner.bottom() + 6.0),
            );
            crate::ui::empty_state::paint_chrome_glass_overlay(ui, p, outer_rect, true);
            if is_mobile {
                render_mobile_topbar(
                    ctx,
                    ui,
                    p,
                    lang,
                    s,
                    mobile_showing_list,
                    inspector_open,
                    view_mode,
                    editor_mode,
                    doc,
                    sync,
                    &mut actions,
                );
                return;
            }

            let screen_w = ctx.viewport_rect().width();
            let compact = layout == LayoutClass::Compact;
            let show_sidebar_btn = !sidebar_open || compact;
            let active_dirty = match view_mode {
                ViewMode::Collection => {
                    doc.collection_dirty && doc.active_collection_path.is_some()
                }
                ViewMode::Canvas => doc.canvas_dirty && doc.active_canvas_path.is_some(),
                ViewMode::Editor => doc.note_dirty && doc.selected_note_path.is_some(),
                _ => false,
            };
            let compact_sync = compact || screen_w < 1180.0;
            let sync_w = if compact_sync {
                34.0
            } else if sync.configured && sync.pending_changes > 0 {
                128.0
            } else {
                104.0
            };
            let right_reserve = match view_mode {
                ViewMode::Editor => {
                    let base = 104.0 + sync_w + 24.0;
                    let save_w = if active_dirty { 92.0 } else { 0.0 };
                    let mode_w = if doc.selected_note_path.is_some() {
                        if layout.is_desktop() {
                            256.0
                        } else {
                            168.0
                        }
                    } else {
                        0.0
                    };
                    base + save_w + mode_w
                }
                ViewMode::Collection => {
                    let base = 36.0 + sync_w + 24.0;
                    let save_w = if active_dirty { 92.0 } else { 0.0 };
                    base + save_w + 184.0
                }
                ViewMode::Canvas => {
                    let save_w = if active_dirty { 92.0 } else { 0.0 };
                    sync_w + 24.0 + save_w
                }
                _ => sync_w + 24.0,
            };
            let left_max_w = (ui.available_width() - right_reserve).max(90.0);
            let show_folder_crumb = !compact && screen_w >= 840.0 && left_max_w >= 240.0;

            ui.horizontal_centered(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(left_max_w, 30.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.set_max_width(left_max_w);
                        let clip = ui.max_rect().intersect(ui.clip_rect());
                        ui.set_clip_rect(clip);
                        if show_sidebar_btn {
                            if icon_button(
                                ui,
                                p,
                                Icon::SidebarToggle,
                                s.tooltip_expand_sidebar,
                                false,
                            )
                            .clicked()
                            {
                                actions.push(ShellAction::ToggleSidebar.into());
                            }
                            ui.add_space(4.0);
                        }

                        if !compact {
                            if nav_arrow_button(ui, p, Icon::ChevronLeft, s.nav_back_tip, can_back)
                                .clicked()
                            {
                                actions.push(ShellAction::NavBack.into());
                            }
                            if nav_arrow_button(
                                ui,
                                p,
                                Icon::ChevronRight,
                                s.nav_forward_tip,
                                can_forward,
                            )
                            .clicked()
                            {
                                actions.push(ShellAction::NavForward.into());
                            }
                            ui.add_space(6.0);
                        }

                        match view_mode {
                            ViewMode::Editor => {
                                if let Some(path) = doc.selected_note_path {
                                    if show_folder_crumb {
                                        render_folder_breadcrumbs(
                                            ui,
                                            p,
                                            lang,
                                            path,
                                            doc.notes,
                                            doc.collections,
                                            &mut actions,
                                        );
                                    }
                                    let title_show = if doc.note_title.trim().is_empty() {
                                        s.untitled_hint
                                    } else {
                                        doc.note_title.trim()
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(title_show)
                                                .font(font_medium(13.0))
                                                .color(p.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    if active_dirty {
                                        ui.add_space(6.0);
                                        let (dr, dresp) =
                                            ui.allocate_exact_size(vec2(6.0, 12.0), Sense::hover());
                                        paint_badge_dot(ui.painter(), dr.center(), p.warning);
                                        dresp.on_hover_text(s.unsaved_label);
                                    }
                                } else {
                                    ui.label(
                                        egui::RichText::new(s.nav_notes)
                                            .font(font_medium(13.0))
                                            .color(p.text_secondary),
                                    );
                                }
                            }
                            ViewMode::Collection => {
                                if let Some(path) = doc.active_collection_path {
                                    if show_folder_crumb {
                                        render_folder_breadcrumbs(
                                            ui,
                                            p,
                                            lang,
                                            path,
                                            doc.notes,
                                            doc.collections,
                                            &mut actions,
                                        );
                                    }
                                    let cicon = match doc.collection_view {
                                        CollectionViewKind::Board => Icon::Board,
                                        CollectionViewKind::Table => Icon::Table,
                                        CollectionViewKind::Gallery => Icon::Image,
                                    };
                                    let (ir, _) =
                                        ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    draw_icon(ui.painter(), ir, cicon, p.accent_text);
                                    ui.add_space(4.0);
                                    let title_show = if doc.collection_title.trim().is_empty() {
                                        s.untitled_hint
                                    } else {
                                        doc.collection_title.trim()
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(title_show)
                                                .font(font_medium(13.0))
                                                .color(p.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    if active_dirty {
                                        ui.add_space(6.0);
                                        let (dr, dresp) =
                                            ui.allocate_exact_size(vec2(6.0, 12.0), Sense::hover());
                                        paint_badge_dot(ui.painter(), dr.center(), p.warning);
                                        dresp.on_hover_text(s.unsaved_label);
                                    }
                                }
                            }
                            ViewMode::Table => {
                                ui.label(
                                    egui::RichText::new(s.table_title)
                                        .font(font_medium(13.5))
                                        .color(p.text_primary),
                                );
                            }
                            ViewMode::Board => {
                                ui.label(
                                    egui::RichText::new(s.board_title)
                                        .font(font_medium(13.5))
                                        .color(p.text_primary),
                                );
                            }
                            ViewMode::Graph => {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::Graph, p.accent_text);
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(s.graph_title)
                                        .font(font_medium(13.5))
                                        .color(p.text_primary),
                                );
                            }
                            ViewMode::Overview => {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::LayoutGrid, p.accent_text);
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(s.overview_title)
                                        .font(font_medium(13.5))
                                        .color(p.text_primary),
                                );
                            }
                            ViewMode::Tasks => {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::Task, p.accent_text);
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(s.tasks_title)
                                        .font(font_medium(13.5))
                                        .color(p.text_primary),
                                );
                            }
                            ViewMode::Canvas => {
                                if let Some(path) = doc.active_canvas_path {
                                    if show_folder_crumb {
                                        render_folder_breadcrumbs(
                                            ui,
                                            p,
                                            lang,
                                            path,
                                            doc.notes,
                                            doc.collections,
                                            &mut actions,
                                        );
                                    }
                                    let (ir, _) =
                                        ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    draw_icon(ui.painter(), ir, Icon::Canvas, p.accent_text);
                                    ui.add_space(4.0);
                                    let title_show = if doc.canvas_title.trim().is_empty() {
                                        s.untitled_hint
                                    } else {
                                        doc.canvas_title.trim()
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(title_show)
                                                .font(font_medium(13.0))
                                                .color(p.text_primary),
                                        )
                                        .truncate(),
                                    );
                                    if active_dirty {
                                        ui.add_space(6.0);
                                        let (dr, dresp) =
                                            ui.allocate_exact_size(vec2(6.0, 12.0), Sense::hover());
                                        paint_badge_dot(ui.painter(), dr.center(), p.warning);
                                        dresp.on_hover_text(s.unsaved_label);
                                    }
                                }
                            }
                            ViewMode::Storyboard => {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::Clapperboard, p.accent_text);
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(s.sb_module_storyboard)
                                        .font(font_medium(13.0))
                                        .color(p.text_primary),
                                );
                            }
                            ViewMode::English => {
                                let (ir, _) =
                                    ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                draw_icon(ui.painter(), ir, Icon::Globe, p.accent_text);
                                ui.add_space(4.0);
                                ui.label(
                                    egui::RichText::new(s.eng_hub_title)
                                        .font(font_medium(13.0))
                                        .color(p.text_primary),
                                );
                            }
                            ViewMode::Settings => {
                                if back_pill_button(ctx, ui, p, s.back_btn).clicked() {
                                    actions.push(ShellAction::CloseSettings.into());
                                }
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new("/")
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    egui::RichText::new(s.settings_title)
                                        .font(font_medium(13.5))
                                        .color(p.text_primary),
                                );
                            }
                        }
                    },
                );

                // Right: Inspector Toggle + Sync + Save + View Mode control
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;

                    if view_mode == ViewMode::Editor {
                        if icon_button(
                            ui,
                            p,
                            Icon::InspectorToggle,
                            s.tooltip_toggle_inspector,
                            inspector_open,
                        )
                        .clicked()
                        {
                            actions.push(ShellAction::ToggleInspector.into());
                        }
                        if icon_button(ui, p, Icon::Maximize, s.action_toggle_zen, false).clicked()
                        {
                            actions.push(ShellAction::ToggleZenMode.into());
                        }
                    }
                    if matches!(
                        view_mode,
                        ViewMode::Editor | ViewMode::Collection | ViewMode::Canvas
                    ) && icon_button(ui, p, Icon::Split, s.action_toggle_split, false).clicked()
                    {
                        actions.push(ShellAction::ToggleSplitRight.into());
                    }

                    let sync_label_owned;
                    let sync_label = if sync.busy {
                        s.syncing_label
                    } else if sync.configured && sync.pending_changes > 0 {
                        sync_label_owned = format!("{} · {}", s.sync_btn, sync.pending_changes);
                        &sync_label_owned
                    } else {
                        s.sync_btn
                    };
                    let sync_clicked = if compact_sync {
                        compact_sync_icon_button(
                            ui,
                            p,
                            sync_label,
                            sync.busy,
                            sync.angle,
                            sync.configured,
                        )
                        .clicked()
                    } else {
                        ghost_sync_button(ui, p, sync_label, sync.busy, sync.angle, sync.configured)
                            .clicked()
                    };
                    if sync_clicked {
                        if sync.configured {
                            actions.push(SyncAction::SyncNow.into());
                        } else {
                            actions.push(ShellAction::OpenSettings(SettingsTab::GitHub).into());
                        }
                    }

                    if active_dirty && compact_save_button(ui, p, s.save_btn).clicked() {
                        actions.push(match view_mode {
                            ViewMode::Collection => CollectionAction::SaveCurrentCollection.into(),
                            ViewMode::Canvas => CanvasAction::SaveCurrentCanvas.into(),
                            _ => NoteAction::SaveCurrentNote.into(),
                        });
                    }

                    if view_mode == ViewMode::Editor && doc.selected_note_path.is_some() {
                        let mut mode = *editor_mode;
                        if !layout.is_desktop() && mode == EditorMode::Split {
                            mode = EditorMode::Edit;
                        }
                        let changed = if layout.is_desktop() {
                            segmented_control(
                                ui,
                                p,
                                "topbar_editor_mode",
                                &mut mode,
                                &[
                                    (EditorMode::Edit, Some(Icon::Edit), s.mode_edit),
                                    (EditorMode::Split, Some(Icon::Split), s.mode_split),
                                    (EditorMode::Read, Some(Icon::Eye), s.mode_read),
                                ],
                            )
                        } else {
                            segmented_control(
                                ui,
                                p,
                                "topbar_editor_mode_compact",
                                &mut mode,
                                &[
                                    (EditorMode::Edit, Some(Icon::Edit), s.mode_edit),
                                    (EditorMode::Read, Some(Icon::Eye), s.mode_read),
                                ],
                            )
                        };
                        if changed {
                            *editor_mode = mode;
                            actions.push(ShellAction::SetEditorMode(mode).into());
                        }
                    } else if view_mode == ViewMode::Collection
                        && doc.active_collection_path.is_some()
                    {
                        let mut cview = doc.collection_view;
                        if segmented_control(
                            ui,
                            p,
                            "topbar_col_view_mode",
                            &mut cview,
                            &[
                                (
                                    CollectionViewKind::Board,
                                    Some(Icon::Board),
                                    s.col_view_board,
                                ),
                                (
                                    CollectionViewKind::Table,
                                    Some(Icon::Table),
                                    s.col_view_table,
                                ),
                                (
                                    CollectionViewKind::Gallery,
                                    Some(Icon::Image),
                                    s.col_view_gallery,
                                ),
                            ],
                        ) {
                            actions.push(CollectionAction::SetCollectionView(cview).into());
                        }
                    }
                });
            });
        });

    draw_outer_bottom_border(ctx, panel_resp.response.rect, p);
    actions
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BreadcrumbSibling {
    pub title: String,
    pub path: String,
    pub kind: VaultFileKind,
}

/// Lists direct children (notes and collections) inside `folder_prefix`, sorted by title.
pub fn list_folder_siblings(
    folder_prefix: &str,
    notes: &[krono_core::note::NoteMeta],
    collections: &[crate::storage::index::CollectionMeta],
) -> Vec<BreadcrumbSibling> {
    let norm = folder_prefix.trim().trim_matches('/');
    let is_direct_child = |p: &str| -> bool {
        if norm.is_empty() {
            !p.contains('/')
        } else {
            let prefix_slash = format!("{norm}/");
            p.strip_prefix(&prefix_slash)
                .is_some_and(|rest| !rest.is_empty() && !rest.contains('/'))
        }
    };

    let mut out = Vec::new();
    for n in notes {
        if is_direct_child(&n.path) {
            let title = if n.title.trim().is_empty() {
                krono_core::path::vault_file_stem(&n.path).to_string()
            } else {
                n.title.trim().to_string()
            };
            out.push(BreadcrumbSibling {
                title,
                path: n.path.clone(),
                kind: VaultFileKind::from_path(&n.path).unwrap_or(VaultFileKind::Markdown),
            });
        }
    }
    for c in collections {
        if is_direct_child(&c.path) {
            let title = if c.title.trim().is_empty() {
                krono_core::path::vault_file_stem(&c.path).to_string()
            } else {
                c.title.trim().to_string()
            };
            out.push(BreadcrumbSibling {
                title,
                path: c.path.clone(),
                kind: c.kind,
            });
        }
    }
    out.sort_by_key(|item| item.title.to_lowercase());
    out
}

fn render_folder_breadcrumbs(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    path: &str,
    notes: &[krono_core::note::NoteMeta],
    collections: &[crate::storage::index::CollectionMeta],
    actions: &mut Vec<UiAction>,
) {
    let parts: Vec<&str> = path.split('/').collect();
    if parts.len() <= 1 {
        return;
    }

    let popup_state_id = egui::Id::unique("krono_breadcrumb_dropdown_state");
    let ctx = ui.ctx().clone();
    let mut open_state = ctx
        .data(|d| d.get_temp::<Option<(String, Rect)>>(popup_state_id))
        .flatten();

    for (idx, seg) in parts[..parts.len() - 1].iter().enumerate() {
        let prefix = parts[..=idx].join("/");
        let is_open = open_state
            .as_ref()
            .is_some_and(|(open_p, _)| open_p == &prefix);
        let btn = ui
            .add(
                egui::Button::new(
                    egui::RichText::new(*seg)
                        .font(font_body(12.5))
                        .color(if is_open { p.accent_text } else { p.text_muted }),
                )
                .fill(if is_open {
                    p.bg_hover
                } else {
                    egui::Color32::TRANSPARENT
                })
                .corner_radius(CornerRadius::same(5))
                .min_size(vec2(0.0, 20.0)),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        if btn.clicked() {
            if is_open {
                open_state = None;
            } else {
                open_state = Some((prefix, btn.rect));
            }
        }
        ui.label(
            egui::RichText::new("›")
                .font(font_body(12.5))
                .color(p.text_muted),
        );
    }

    if let Some((ref open_prefix, anchor_rect)) = open_state.clone() {
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            open_state = None;
        } else {
            let siblings = list_folder_siblings(open_prefix, notes, collections);
            let screen = ctx.viewport_rect();
            let pop_w = 238.0_f32.min((screen.width() - 20.0).max(160.0));
            let pop_x = anchor_rect.left().clamp(
                screen.left() + 8.0,
                (screen.right() - pop_w - 8.0).max(screen.left() + 8.0),
            );
            let pop_y = anchor_rect.bottom() + 4.0;
            let mut close_now = false;

            let area_resp = egui::Area::new(egui::Id::unique("krono_breadcrumb_dropdown_area"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos2(pop_x, pop_y))
                .show(&ctx, |ui| {
                    ui.set_width(pop_w);
                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(egui::Stroke::new(1.0_f32, p.border_subtle))
                        .corner_radius(CornerRadius::same(8))
                        .shadow(p.shadow_floating)
                        .inner_margin(Margin::same(6))
                        .show(ui, |ui| {
                            ui.set_width(pop_w - 12.0);
                            if siblings.is_empty() {
                                ui.label(
                                    egui::RichText::new(match lang {
                                        Lang::Ru => "Пустая папка",
                                        Lang::En => "Empty folder",
                                    })
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                                );
                            } else {
                                egui::ScrollArea::vertical()
                                    .id_salt("breadcrumb_siblings_scroll")
                                    .max_height(260.0)
                                    .show(ui, |ui| {
                                        for item in &siblings {
                                            let is_cur = item.path == path;
                                            let icon = match item.kind {
                                                VaultFileKind::EncryptedMarkdown => Icon::Lock,
                                                VaultFileKind::Board => Icon::Board,
                                                VaultFileKind::Table => Icon::Table,
                                                VaultFileKind::Canvas => Icon::Canvas,
                                                VaultFileKind::Storyboard => Icon::Clapperboard,
                                                _ => Icon::Document,
                                            };
                                            let row_w = ui.available_width();
                                            let (rr, rresp) = ui.allocate_exact_size(
                                                vec2(row_w, 26.0),
                                                Sense::click(),
                                            );
                                            if is_cur {
                                                ui.painter().rect_filled(
                                                    rr,
                                                    CornerRadius::same(5),
                                                    p.bg_selected,
                                                );
                                            } else if rresp.hovered() {
                                                ui.painter().rect_filled(
                                                    rr,
                                                    CornerRadius::same(5),
                                                    p.bg_hover,
                                                );
                                            }
                                            draw_icon(
                                                ui.painter(),
                                                Rect::from_center_size(
                                                    pos2(rr.left() + 12.0, rr.center().y),
                                                    vec2(12.0, 12.0),
                                                ),
                                                icon,
                                                if is_cur {
                                                    p.accent_text
                                                } else {
                                                    p.text_secondary
                                                },
                                            );
                                            let g = ui.painter().layout_no_wrap(
                                                item.title.clone(),
                                                font_medium(12.0),
                                                if is_cur {
                                                    p.accent_text
                                                } else {
                                                    p.text_primary
                                                },
                                            );
                                            ui.painter().galley(
                                                pos2(
                                                    rr.left() + 26.0,
                                                    rr.center().y - g.size().y * 0.5,
                                                ),
                                                g,
                                                p.text_primary,
                                            );
                                            if rresp
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                match item.kind {
                                                    VaultFileKind::Board | VaultFileKind::Table => {
                                                        actions.push(
                                                            CollectionAction::OpenCollection(
                                                                item.path.clone(),
                                                            )
                                                            .into(),
                                                        );
                                                    }
                                                    VaultFileKind::Canvas => {
                                                        actions.push(
                                                            CanvasAction::OpenCanvas(
                                                                item.path.clone(),
                                                            )
                                                            .into(),
                                                        );
                                                    }
                                                    _ => {
                                                        actions.push(
                                                            NoteAction::OpenNote(item.path.clone())
                                                                .into(),
                                                        );
                                                    }
                                                }
                                                close_now = true;
                                            }
                                        }
                                    });
                            }
                        });
                });

            if close_now
                || (ctx.input(|i| i.pointer.primary_clicked())
                    && !area_resp
                        .response
                        .rect
                        .contains(ctx.pointer_hover_pos().unwrap_or(pos2(-1.0, -1.0)))
                    && !anchor_rect.contains(ctx.pointer_hover_pos().unwrap_or(pos2(-1.0, -1.0))))
            {
                open_state = None;
            }
        }
    }

    ctx.data_mut(|d| d.insert_temp(popup_state_id, open_state));
}

#[allow(clippy::too_many_arguments)]
fn render_mobile_topbar(
    _ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    _lang: Lang,
    s: &crate::i18n::Strings,
    mobile_showing_list: bool,
    inspector_open: bool,
    view_mode: ViewMode,
    editor_mode: &mut EditorMode,
    doc: TopbarDocContext<'_>,
    sync: SyncUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    let sync_tip = if sync.configured {
        if sync.busy {
            s.syncing_label
        } else {
            s.sync_btn
        }
    } else {
        s.settings_tab_github
    };

    let render_mob_sync = |ui: &mut egui::Ui, actions: &mut Vec<UiAction>| {
        let resp =
            compact_sync_icon_button(ui, p, sync_tip, sync.busy, sync.angle, sync.configured);
        if sync.configured && !sync.busy && sync.pending_changes > 0 {
            paint_badge_dot(
                ui.painter(),
                pos2(resp.rect.right() - 4.0, resp.rect.top() + 5.0),
                p.warning,
            );
        }
        if resp.clicked() {
            if sync.configured {
                actions.push(SyncAction::SyncNow.into());
            } else {
                actions.push(ShellAction::OpenSettings(SettingsTab::GitHub).into());
            }
        }
    };

    let right_reserve = match view_mode {
        ViewMode::Editor if mobile_showing_list => 104.0,
        ViewMode::Editor => {
            let mut r = 68.0;
            if doc.selected_note_path.is_some() {
                r += 66.0;
                if doc.note_dirty {
                    r += 72.0;
                }
            }
            r
        }
        ViewMode::Collection => {
            let mut r = 104.0;
            if doc.collection_dirty {
                r += 72.0;
            }
            r
        }
        ViewMode::Canvas => {
            if doc.canvas_dirty {
                112.0
            } else {
                40.0
            }
        }
        ViewMode::Table | ViewMode::Board => 104.0,
        ViewMode::Tasks
        | ViewMode::Graph
        | ViewMode::Overview
        | ViewMode::Storyboard
        | ViewMode::English
        | ViewMode::Settings => 40.0,
    };
    let left_w = (ui.available_width() - right_reserve).max(64.0);

    ui.horizontal_centered(|ui| {
        ui.allocate_ui_with_layout(
            vec2(left_w, 34.0),
            Layout::left_to_right(Align::Center),
            |ui| {
                ui.set_max_width(left_w);
                ui.spacing_mut().item_spacing.x = 6.0;
                match view_mode {
                    ViewMode::Editor if mobile_showing_list => {
                        ui.label(
                            egui::RichText::new(s.nav_notes)
                                .font(font_medium(15.5))
                                .color(p.text_primary),
                        );
                    }
                    ViewMode::Editor => {
                        if icon_button(ui, p, Icon::ArrowLeft, s.back_btn, false).clicked() {
                            actions.push(ShellAction::MobileShowNotesList.into());
                        }
                        let title_show = if doc.selected_note_path.is_some() {
                            if doc.note_title.trim().is_empty() {
                                s.untitled_hint
                            } else {
                                doc.note_title.trim()
                            }
                        } else {
                            s.nav_notes
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(title_show)
                                    .font(font_medium(14.5))
                                    .color(p.text_primary),
                            )
                            .truncate(),
                        );
                        if doc.note_dirty && doc.selected_note_path.is_some() {
                            let (dot_r, _) =
                                ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                            paint_badge_dot(ui.painter(), dot_r.center(), p.warning);
                        }
                    }
                    ViewMode::Collection => {
                        if icon_button(ui, p, Icon::ArrowLeft, s.back_btn, false).clicked() {
                            actions.push(ShellAction::MobileShowNotesList.into());
                        }
                        let title_show = if doc.collection_title.trim().is_empty() {
                            s.untitled_hint
                        } else {
                            doc.collection_title.trim()
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(title_show)
                                    .font(font_medium(14.5))
                                    .color(p.text_primary),
                            )
                            .truncate(),
                        );
                        if doc.collection_dirty {
                            let (dot_r, _) =
                                ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                            paint_badge_dot(ui.painter(), dot_r.center(), p.warning);
                        }
                    }
                    ViewMode::Table => {
                        ui.label(
                            egui::RichText::new(s.table_title)
                                .font(font_medium(15.5))
                                .color(p.text_primary),
                        );
                    }
                    ViewMode::Board => {
                        ui.label(
                            egui::RichText::new(s.board_title)
                                .font(font_medium(15.5))
                                .color(p.text_primary),
                        );
                    }
                    ViewMode::Graph => {
                        ui.label(
                            egui::RichText::new(s.graph_title)
                                .font(font_medium(15.5))
                                .color(p.text_primary),
                        );
                    }
                    ViewMode::Overview => {
                        ui.label(
                            egui::RichText::new(s.overview_title)
                                .font(font_medium(15.5))
                                .color(p.text_primary),
                        );
                    }
                    ViewMode::Tasks => {
                        ui.label(
                            egui::RichText::new(s.tasks_title)
                                .font(font_medium(15.5))
                                .color(p.text_primary),
                        );
                    }
                    ViewMode::Canvas => {
                        if icon_button(ui, p, Icon::ArrowLeft, s.back_btn, false).clicked() {
                            actions.push(ShellAction::MobileShowNotesList.into());
                        }
                        let title_show = if doc.canvas_title.trim().is_empty() {
                            s.untitled_hint
                        } else {
                            doc.canvas_title.trim()
                        };
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(title_show)
                                    .font(font_medium(14.5))
                                    .color(p.text_primary),
                            )
                            .truncate(),
                        );
                        if doc.canvas_dirty {
                            let (dot_r, _) =
                                ui.allocate_exact_size(vec2(8.0, 12.0), Sense::hover());
                            paint_badge_dot(ui.painter(), dot_r.center(), p.warning);
                        }
                    }
                    ViewMode::Storyboard => {
                        if icon_button(ui, p, Icon::ArrowLeft, s.back_btn, false).clicked() {
                            actions.push(ShellAction::MobileShowNotesList.into());
                        }
                        ui.label(
                            egui::RichText::new(s.sb_module_storyboard)
                                .font(font_medium(14.5))
                                .color(p.text_primary),
                        );
                    }
                    ViewMode::English => {
                        if icon_button(ui, p, Icon::ArrowLeft, s.back_btn, false).clicked() {
                            actions.push(ShellAction::MobileShowNotesList.into());
                        }
                        ui.label(
                            egui::RichText::new(s.eng_hub_title)
                                .font(font_medium(14.5))
                                .color(p.text_primary),
                        );
                    }
                    ViewMode::Settings => {
                        if icon_button(ui, p, Icon::ArrowLeft, s.back_btn, false).clicked() {
                            actions.push(ShellAction::CloseSettings.into());
                        }
                        ui.label(
                            egui::RichText::new(s.settings_title)
                                .font(font_medium(15.5))
                                .color(p.text_primary),
                        );
                    }
                }
            },
        );

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            match view_mode {
                ViewMode::Editor if mobile_showing_list => {
                    render_mob_sync(ui, actions);
                    if icon_button(ui, p, Icon::Search, s.tooltip_search, false).clicked() {
                        actions.push(ShellAction::OpenPalette.into());
                    }
                    if icon_button(ui, p, Icon::Plus, s.tooltip_new_note, false).clicked() {
                        actions.push(ShellAction::OpenCreateModal(None).into());
                    }
                }
                ViewMode::Editor => {
                    if icon_button(
                        ui,
                        p,
                        Icon::InspectorToggle,
                        s.tooltip_toggle_inspector,
                        inspector_open,
                    )
                    .clicked()
                    {
                        actions.push(ShellAction::ToggleInspector.into());
                    }
                    render_mob_sync(ui, actions);
                    if doc.note_dirty
                        && doc.selected_note_path.is_some()
                        && compact_save_button(ui, p, s.save_btn).clicked()
                    {
                        actions.push(NoteAction::SaveCurrentNote.into());
                    }
                    if doc.selected_note_path.is_some() {
                        let mut mode = *editor_mode;
                        if mode == EditorMode::Split {
                            mode = EditorMode::Edit;
                        }
                        if segmented_control(
                            ui,
                            p,
                            "topbar_mobile_editor_mode",
                            &mut mode,
                            &[
                                (EditorMode::Edit, Some(Icon::Edit), ""),
                                (EditorMode::Read, Some(Icon::Eye), ""),
                            ],
                        ) {
                            *editor_mode = mode;
                            actions.push(ShellAction::SetEditorMode(mode).into());
                        }
                    }
                }
                ViewMode::Collection => {
                    render_mob_sync(ui, actions);
                    if doc.collection_dirty && compact_save_button(ui, p, s.save_btn).clicked() {
                        actions.push(CollectionAction::SaveCurrentCollection.into());
                    }
                    let mut cview = doc.collection_view;
                    if segmented_control(
                        ui,
                        p,
                        "topbar_mobile_col_view",
                        &mut cview,
                        &[
                            (CollectionViewKind::Board, Some(Icon::Board), ""),
                            (CollectionViewKind::Table, Some(Icon::Table), ""),
                        ],
                    ) {
                        actions.push(CollectionAction::SetCollectionView(cview).into());
                    }
                }
                ViewMode::Table | ViewMode::Board => {
                    render_mob_sync(ui, actions);
                    if icon_button(ui, p, Icon::Search, s.tooltip_search, false).clicked() {
                        actions.push(ShellAction::OpenPalette.into());
                    }
                    if icon_button(ui, p, Icon::Plus, s.tooltip_new_note, false).clicked() {
                        actions.push(ShellAction::OpenCreateModal(None).into());
                    }
                }
                ViewMode::Tasks
                | ViewMode::Graph
                | ViewMode::Overview
                | ViewMode::Storyboard
                | ViewMode::English
                | ViewMode::Settings => {
                    render_mob_sync(ui, actions);
                }
                ViewMode::Canvas => {
                    render_mob_sync(ui, actions);
                    if doc.canvas_dirty && compact_save_button(ui, p, s.save_btn).clicked() {
                        actions.push(CanvasAction::SaveCurrentCanvas.into());
                    }
                }
            }
        });
    });
}

fn compact_save_button(ui: &mut egui::Ui, p: &ThemePalette, label: &str) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(12.0), p.accent_text);
    let (brect, bresp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 24.0), Sense::click());
    ui.painter().rect_filled(
        brect,
        CornerRadius::same(5),
        if bresp.hovered() {
            p.accent_hover
        } else {
            p.accent_soft
        },
    );
    ui.painter().galley(
        pos2(
            brect.center().x - g.size().x * 0.5,
            brect.center().y - g.size().y * 0.5,
        ),
        g,
        if bresp.hovered() {
            egui::Color32::WHITE
        } else {
            p.accent_text
        },
    );
    bresp.on_hover_cursor(CursorIcon::PointingHand)
}

fn back_pill_button(
    ctx: &egui::Context,
    ui: &mut egui::Ui,
    p: &ThemePalette,
    label: &str,
) -> egui::Response {
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(12.5), p.text_secondary);
    let (brect, bresp) = ui.allocate_exact_size(vec2(g.size().x + 28.0, 26.0), Sense::click());
    let hov = anim_bool_eased(ctx, bresp.id.with("hov"), bresp.hovered(), 0.10);
    if hov > 0.01 {
        ui.painter()
            .rect_filled(brect, CornerRadius::same(6), with_alpha(p.bg_hover, hov));
    }
    let fg = if bresp.hovered() {
        p.text_primary
    } else {
        p.text_secondary
    };
    draw_icon(
        ui.painter(),
        Rect::from_center_size(
            pos2(brect.left() + 12.0, brect.center().y),
            vec2(13.5, 13.5),
        ),
        Icon::ArrowLeft,
        fg,
    );
    ui.painter().galley(
        pos2(brect.left() + 23.0, brect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    bresp.on_hover_cursor(CursorIcon::PointingHand)
}

fn nav_arrow_button(
    ui: &mut egui::Ui,
    p: &ThemePalette,
    icon: Icon,
    tooltip: &str,
    enabled: bool,
) -> egui::Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), sense);
    if enabled && resp.hovered() {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(6), p.bg_hover);
    }
    let col = if !enabled {
        with_alpha(p.text_muted, 0.42)
    } else if resp.hovered() {
        p.text_primary
    } else {
        p.text_secondary
    };
    draw_icon(
        ui.painter(),
        Rect::from_center_size(rect.center(), vec2(13.0, 13.0)),
        icon,
        col,
    );
    let r = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    r.on_hover_text(tooltip)
}

#[derive(Clone, Debug)]
struct TabDragState {
    src_idx: usize,
    pinned: bool,
    start_pos: egui::Pos2,
    grab_offset_x: f32,
    tab_w: f32,
    target_in_group: usize,
    active: bool,
}

pub fn render_recent_tabs_bar(
    root_ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    recent_tabs: &[RecentTabItem],
    view_mode: ViewMode,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let has_pinned = recent_tabs.iter().any(|t| t.pinned);
    if layout.is_mobile()
        || view_mode == ViewMode::Settings
        || (recent_tabs.len() < 2 && !has_pinned)
    {
        return actions;
    }

    let ctx = &root_ui.ctx().clone();
    let s = strings(lang);
    let drag_id = egui::Id::unique("krono_tab_drag");
    let mut drag_state = ctx.data(|d| d.get_temp::<TabDragState>(drag_id));
    let mut tab_rects: Vec<(usize, bool, Rect)> = Vec::with_capacity(recent_tabs.len());

    // Precompute smooth horizontal shift for each tab when drag is active
    let active_drag = drag_state.as_ref().filter(|st| st.active).cloned();
    let src_group_pos = active_drag.as_ref().map(|st| {
        recent_tabs
            .iter()
            .take(st.src_idx)
            .filter(|t| t.pinned == st.pinned)
            .count()
    });

    let panel_resp = egui::Panel::top("krono_recent_tabs")
        .show_separator_line(false)
        .exact_size(31.0)
        .frame(
            egui::Frame::NONE
                .fill(p.bg_sidebar)
                .inner_margin(Margin::symmetric(12, 3)),
        )
        .show(root_ui, |ui| {
            let inner = ui.max_rect();
            let outer_rect = Rect::from_min_max(
                pos2(inner.left() - 12.0, inner.top() - 3.0),
                pos2(inner.right() + 12.0, inner.bottom() + 3.0),
            );
            crate::ui::empty_state::paint_chrome_glass_overlay(ui, p, outer_rect, true);
            let tab_scroll_id = egui::Id::unique("recent_tabs_pending_x");
            let mut hscroll = egui::ScrollArea::horizontal()
                .id_salt("recent_tabs_hscroll")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
            if let Some(target_x) = ctx.data(|d| d.get_temp::<f32>(tab_scroll_id)) {
                ctx.data_mut(|d| d.remove::<f32>(tab_scroll_id));
                hscroll = hscroll.horizontal_scroll_offset(target_x);
            }
            let scroll_out = hscroll.show(ui, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let mut group_idx_counter = [0usize, 0usize]; // [unpinned, pinned]
                    for (idx, tab) in recent_tabs.iter().enumerate() {
                        let g_slot = usize::from(tab.pinned);
                        let my_g_idx = group_idx_counter[g_slot];
                        group_idx_counter[g_slot] += 1;

                        let icon = match tab.kind {
                            VaultFileKind::Board => Icon::Board,
                            VaultFileKind::Table => Icon::Table,
                            VaultFileKind::Canvas => Icon::Canvas,
                            VaultFileKind::Storyboard => Icon::Clapperboard,
                            _ => Icon::Document,
                        };
                        let fg = if tab.active {
                            p.text_primary
                        } else {
                            p.text_secondary
                        };
                        let max_chars = if tab.pinned { 14 } else { 24 };
                        let label: String = tab.title.chars().take(max_chars).collect();
                        let title_show = if tab.title.chars().count() > max_chars {
                            format!("{label}…")
                        } else {
                            label
                        };
                        let g = ui
                            .painter()
                            .layout_no_wrap(title_show, font_medium(11.5), fg);
                        let dot_w = if tab.dirty { 9.0 } else { 0.0 };
                        let pin_w = if tab.pinned { 13.0 } else { 0.0 };
                        let right_pad = if tab.pinned { 10.0 } else { 22.0 };
                        let min_w = if tab.pinned { 56.0 } else { 76.0 };
                        let pill_w = (22.0 + pin_w + dot_w + g.size().x + right_pad).max(min_w);
                        let (base_rect, resp) =
                            ui.allocate_exact_size(vec2(pill_w, 23.0), Sense::click_and_drag());
                        tab_rects.push((idx, tab.pinned, base_rect));

                        if resp.drag_started() {
                            if let Some(pos) = ctx.pointer_interact_pos() {
                                drag_state = Some(TabDragState {
                                    src_idx: idx,
                                    pinned: tab.pinned,
                                    start_pos: pos,
                                    grab_offset_x: (pos.x - base_rect.left())
                                        .clamp(8.0, pill_w - 8.0),
                                    tab_w: pill_w,
                                    target_in_group: my_g_idx,
                                    active: false,
                                });
                            }
                        }

                        let is_dragging_this =
                            active_drag.as_ref().is_some_and(|st| st.src_idx == idx);

                        // Smooth slot shift animation like board_dnd
                        let target_shift_x =
                            if let (Some(st), Some(src_g)) = (&active_drag, src_group_pos) {
                                if tab.pinned == st.pinned && !is_dragging_this {
                                    let shift_amt = st.tab_w + 5.0;
                                    if st.target_in_group > src_g
                                        && my_g_idx > src_g
                                        && my_g_idx <= st.target_in_group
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
                        let shift_x = crate::ui::motion::anim_value_smooth(
                            ctx,
                            ui.make_persistent_id(("rtab_shift_x", idx)),
                            target_shift_x,
                            0.11,
                        );
                        let rect = base_rect.translate(vec2(shift_x, 0.0));

                        if !is_dragging_this {
                            let hov = anim_bool_eased(
                                ctx,
                                ui.make_persistent_id(("rtab_hov", idx)),
                                resp.hovered(),
                                0.09,
                            );
                            let bg = if tab.active {
                                p.bg_elevated
                            } else if hov > 0.01 {
                                with_alpha(p.bg_hover, hov)
                            } else {
                                egui::Color32::TRANSPARENT
                            };
                            if bg.a() > 0 {
                                ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
                            }
                            if tab.active {
                                ui.painter().rect_stroke(
                                    rect,
                                    CornerRadius::same(6),
                                    egui::Stroke::new(1.0_f32, p.border_subtle),
                                    egui::StrokeKind::Inside,
                                );
                            }
                            draw_icon(
                                ui.painter(),
                                Rect::from_center_size(
                                    pos2(rect.left() + 11.0, rect.center().y),
                                    vec2(12.0, 12.0),
                                ),
                                icon,
                                if tab.active {
                                    p.accent_text
                                } else {
                                    p.text_muted
                                },
                            );
                            let mut text_x = rect.left() + 21.0;
                            if tab.pinned {
                                draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        pos2(text_x + 4.0, rect.center().y),
                                        vec2(10.0, 10.0),
                                    ),
                                    Icon::Pin,
                                    p.accent_text,
                                );
                                text_x += 13.0;
                            }
                            if tab.dirty {
                                paint_badge_dot(
                                    ui.painter(),
                                    pos2(text_x + 3.0, rect.center().y),
                                    p.warning,
                                );
                                text_x += 9.0;
                            }
                            ui.painter().galley(
                                pos2(text_x, rect.center().y - g.size().y * 0.5),
                                g,
                                fg,
                            );

                            let close_r = Rect::from_center_size(
                                pos2(rect.right() - 10.0, rect.center().y),
                                vec2(15.0, 15.0),
                            );
                            let ptr = ui.ctx().pointer_hover_pos();
                            let close_hov =
                                !tab.pinned && ptr.is_some_and(|mp| close_r.contains(mp));
                            if !tab.pinned && (tab.active || resp.hovered() || close_hov) {
                                if close_hov {
                                    ui.painter().rect_filled(
                                        close_r,
                                        CornerRadius::same(4),
                                        p.bg_hover,
                                    );
                                }
                                draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(close_r.center(), vec2(9.5, 9.5)),
                                    Icon::Close,
                                    if close_hov {
                                        p.text_primary
                                    } else {
                                        p.text_muted
                                    },
                                );
                            }

                            if resp.clicked() {
                                if close_hov {
                                    actions.push(
                                        ShellAction::CloseRecentTab(tab.target.clone()).into(),
                                    );
                                } else {
                                    actions.push(
                                        ShellAction::OpenNavTarget(tab.target.clone()).into(),
                                    );
                                }
                            } else if !tab.pinned && resp.middle_clicked() {
                                actions
                                    .push(ShellAction::CloseRecentTab(tab.target.clone()).into());
                            }
                        }

                        let tab_target_ctx = tab.target.clone();
                        let is_pinned = tab.pinned;
                        let can_split =
                            matches!(tab.target, NavTarget::Note(_) | NavTarget::Collection(_));
                        resp.context_menu(|ui| {
                            ui.set_min_width(160.0);
                            let pin_lbl = if is_pinned {
                                s.tab_ctx_unpin
                            } else {
                                s.tab_ctx_pin
                            };
                            let pin_icon = if is_pinned { Icon::PinOff } else { Icon::Pin };
                            if context_menu_row(ui, p, pin_icon, pin_lbl, false).clicked() {
                                actions
                                    .push(ShellAction::TogglePinTab(tab_target_ctx.clone()).into());
                                ui.close();
                            }
                            if can_split
                                && context_menu_row(ui, p, Icon::Split, s.tab_ctx_open_right, false)
                                    .clicked()
                            {
                                actions
                                    .push(ShellAction::OpenInSplit(tab_target_ctx.clone()).into());
                                ui.close();
                            }
                            if !is_pinned {
                                ui.add_space(3.0);
                                hairline_h(ui, p);
                                ui.add_space(3.0);
                                if context_menu_row(ui, p, Icon::Close, s.tab_ctx_close, false)
                                    .clicked()
                                {
                                    actions
                                        .push(ShellAction::CloseRecentTab(tab_target_ctx).into());
                                    ui.close();
                                }
                            }
                        });

                        let _ = resp.on_hover_cursor(if is_dragging_this {
                            CursorIcon::Grabbing
                        } else {
                            CursorIcon::PointingHand
                        });
                    }
                });
            });
            let max_scroll_x = (scroll_out.content_size.x - scroll_out.inner_rect.width()).max(0.0);
            if max_scroll_x > 2.0 {
                let cur_x = scroll_out.state.clamped_offset().x;
                let hovered_bar = ctx
                    .pointer_hover_pos()
                    .is_some_and(|pt| outer_rect.contains(pt));
                if hovered_bar {
                    let wheel_y = ctx.input(|i| i.smooth_scroll_delta.y);
                    if wheel_y.abs() > 0.1 {
                        let next_x = (cur_x - wheel_y).clamp(0.0, max_scroll_x);
                        ctx.data_mut(|d| d.insert_temp(tab_scroll_id, next_x));
                        ctx.request_repaint();
                    }
                }
                let can_left = cur_x > 1.0;
                let can_right = cur_x < max_scroll_x - 1.0;
                if can_left {
                    let l_rect = Rect::from_min_size(
                        pos2(outer_rect.left() + 2.0, outer_rect.top() + 4.0),
                        vec2(18.0, 23.0),
                    );
                    let l_resp = ui.interact(
                        l_rect,
                        egui::Id::unique("recent_tabs_scroll_left"),
                        Sense::click(),
                    );
                    ui.painter().rect_filled(
                        l_rect,
                        CornerRadius::same(5),
                        with_alpha(p.bg_elevated, if l_resp.hovered() { 0.96 } else { 0.84 }),
                    );
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(l_rect.center(), vec2(11.0, 11.0)),
                        Icon::ChevronLeft,
                        p.text_primary,
                    );
                    if l_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        let next_x = (cur_x - 160.0).clamp(0.0, max_scroll_x);
                        ctx.data_mut(|d| d.insert_temp(tab_scroll_id, next_x));
                    }
                }
                if can_right {
                    let r_rect = Rect::from_min_size(
                        pos2(outer_rect.right() - 20.0, outer_rect.top() + 4.0),
                        vec2(18.0, 23.0),
                    );
                    let r_resp = ui.interact(
                        r_rect,
                        egui::Id::unique("recent_tabs_scroll_right"),
                        Sense::click(),
                    );
                    ui.painter().rect_filled(
                        r_rect,
                        CornerRadius::same(5),
                        with_alpha(p.bg_elevated, if r_resp.hovered() { 0.96 } else { 0.84 }),
                    );
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(r_rect.center(), vec2(11.0, 11.0)),
                        Icon::ChevronRight,
                        p.text_primary,
                    );
                    if r_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                        let next_x = (cur_x + 160.0).clamp(0.0, max_scroll_x);
                        ctx.data_mut(|d| d.insert_temp(tab_scroll_id, next_x));
                    }
                }
            }
        });

    // Drag-reorder with 5px threshold, hysteresis, and lifted floating ghost pill
    if let Some(mut st) = drag_state {
        let primary_down = ctx.input(|i| i.pointer.primary_down());
        let ptr_pos = ctx
            .pointer_interact_pos()
            .or_else(|| ctx.pointer_hover_pos());
        let detached_from_bar =
            ptr_pos.is_some_and(|pos| pos.y > panel_resp.response.rect.bottom() + 18.0);
        fn tab_path(t: &NavTarget) -> Option<&str> {
            match t {
                NavTarget::Note(p)
                | NavTarget::Collection(p)
                | NavTarget::Canvas(p)
                | NavTarget::Storyboard(p) => Some(p.as_str()),
                NavTarget::View(_) => None,
            }
        }
        if primary_down {
            if let Some(pos) = ptr_pos {
                if !st.active && (pos - st.start_pos).length() >= 5.0 {
                    st.active = true;
                }
                if st.active {
                    ctx.set_cursor_icon(CursorIcon::Grabbing);
                    ctx.request_repaint();
                    if detached_from_bar {
                        if let Some(tab) = recent_tabs.get(st.src_idx) {
                            if let Some(path) = tab_path(&tab.target) {
                                crate::ui::set_active_workspace_drag(
                                    ctx,
                                    crate::ui::WorkspaceDragPayload {
                                        path: path.to_string(),
                                        kind: tab.kind,
                                    },
                                );
                            }
                        }
                    }

                    let group: Vec<(usize, Rect)> = tab_rects
                        .iter()
                        .filter(|&&(_, pin, _)| pin == st.pinned)
                        .map(|&(i, _, r)| (i, r))
                        .collect();

                    if !group.is_empty() {
                        // Compute target insertion index with 8px hysteresis
                        let mut new_target = 0usize;
                        for (g_idx, &(_, r)) in group.iter().enumerate() {
                            let thresh = if g_idx < st.target_in_group {
                                r.center().x - 8.0
                            } else {
                                r.center().x + 8.0
                            };
                            if pos.x >= thresh {
                                new_target = g_idx + 1;
                            }
                        }
                        st.target_in_group = new_target.min(group.len().saturating_sub(1));

                        // Draw target slot placeholder in the exact vacated gap
                        if let Some(src_g) = src_group_pos {
                            let target_ph_x = if st.target_in_group > src_g {
                                group[st.target_in_group].1.right() - st.tab_w
                            } else {
                                group[st.target_in_group].1.left()
                            };
                            let ph_x = crate::ui::motion::anim_value_smooth(
                                ctx,
                                egui::Id::unique("rtab_ph_x"),
                                target_ph_x,
                                0.11,
                            );
                            let ph_r = Rect::from_min_size(
                                pos2(ph_x, panel_resp.response.rect.top() + 4.0),
                                vec2(st.tab_w, 23.0),
                            );
                            let ph_p = ctx.layer_painter(egui::LayerId::new(
                                egui::Order::Foreground,
                                egui::Id::unique("krono_tab_ph_layer"),
                            ));
                            ph_p.rect_filled(
                                ph_r,
                                CornerRadius::same(6),
                                with_alpha(p.accent, 0.10),
                            );
                            ph_p.rect_stroke(
                                ph_r,
                                CornerRadius::same(6),
                                egui::Stroke::new(1.0_f32, with_alpha(p.accent, 0.45)),
                                egui::StrokeKind::Inside,
                            );
                        }

                        // Draw floating lifted ghost pill following cursor horizontally
                        if let Some(tab) = recent_tabs.get(st.src_idx) {
                            let bar_r = panel_resp.response.rect;
                            let ghost_x = (pos.x - st.grab_offset_x).clamp(
                                bar_r.left() + 6.0,
                                (bar_r.right() - st.tab_w - 6.0).max(bar_r.left() + 6.0),
                            );
                            let ghost_y = bar_r.top() + 2.0; // lifted 2px
                            let ghost_r =
                                Rect::from_min_size(pos2(ghost_x, ghost_y), vec2(st.tab_w, 23.0));
                            let gp = ctx.layer_painter(egui::LayerId::new(
                                egui::Order::Tooltip,
                                egui::Id::unique("krono_tab_drag_ghost"),
                            ));
                            // Soft shadow under lifted pill
                            gp.rect_filled(
                                ghost_r.translate(vec2(0.0, 3.0)),
                                CornerRadius::same(7),
                                egui::Color32::from_rgba_unmultiplied(0, 0, 0, 55),
                            );
                            gp.rect_filled(ghost_r, CornerRadius::same(6), p.bg_elevated);
                            gp.rect_stroke(
                                ghost_r,
                                CornerRadius::same(6),
                                egui::Stroke::new(1.2_f32, p.accent),
                                egui::StrokeKind::Inside,
                            );

                            let icon = match tab.kind {
                                VaultFileKind::Board => Icon::Board,
                                VaultFileKind::Table => Icon::Table,
                                VaultFileKind::Canvas => Icon::Canvas,
                                VaultFileKind::Storyboard => Icon::Clapperboard,
                                _ => Icon::Document,
                            };
                            draw_icon(
                                &gp,
                                Rect::from_center_size(
                                    pos2(ghost_r.left() + 11.0, ghost_r.center().y),
                                    vec2(12.0, 12.0),
                                ),
                                icon,
                                p.accent_text,
                            );
                            let max_chars = if tab.pinned { 14 } else { 24 };
                            let label: String = tab.title.chars().take(max_chars).collect();
                            let title_show = if tab.title.chars().count() > max_chars {
                                format!("{label}…")
                            } else {
                                label
                            };
                            let gg = ctx.fonts_mut(|f| {
                                f.layout_no_wrap(title_show, font_medium(11.5), p.text_primary)
                            });
                            let text_x = ghost_r.left() + if tab.pinned { 34.0 } else { 21.0 };
                            gp.galley(
                                pos2(text_x, ghost_r.center().y - gg.size().y * 0.5),
                                gg,
                                p.text_primary,
                            );
                        }
                    }
                }
            }
            ctx.data_mut(|d| d.insert_temp(drag_id, st));
        } else {
            if st.active {
                if detached_from_bar {
                    if let (Some(pos), Some(tab)) = (ptr_pos, recent_tabs.get(st.src_idx)) {
                        if let Some(path) = tab_path(&tab.target) {
                            crate::ui::publish_workspace_drop(
                                ctx,
                                crate::ui::WorkspaceDragPayload {
                                    path: path.to_string(),
                                    kind: tab.kind,
                                },
                                pos,
                            );
                        }
                    }
                } else {
                    let group: Vec<(usize, Rect)> = tab_rects
                        .iter()
                        .filter(|&&(_, pin, _)| pin == st.pinned)
                        .map(|&(i, _, r)| (i, r))
                        .collect();
                    if let Some(&(global_to_index, _)) = group.get(st.target_in_group) {
                        if let Some(item) = recent_tabs.get(st.src_idx) {
                            actions.push(
                                ShellAction::ReorderRecentTab {
                                    target: item.target.clone(),
                                    to_index: global_to_index,
                                }
                                .into(),
                            );
                        }
                    }
                }
            }
            ctx.data_mut(|d| d.remove::<TabDragState>(drag_id));
        }
    }

    draw_outer_bottom_border(ctx, panel_resp.response.rect, p);
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::index::CollectionMeta;
    use krono_core::note::NoteMeta;

    fn note_meta(path: &str, title: &str) -> NoteMeta {
        NoteMeta {
            path: path.to_string(),
            title: title.to_string(),
            status: None,
            tags: Vec::new(),
            excerpt: String::new(),
            modified: 0,
            word_count: 0,
            pinned: false,
            board_order: 0,
        }
    }

    #[test]
    fn list_folder_siblings_filters_direct_children_and_sorts_case_insensitively() {
        let notes = vec![
            note_meta("root.md", "Root Note"),
            note_meta("work/specs/beta.md", "Beta Spec"),
            note_meta("work/specs/alpha.md", "alpha spec"),
            note_meta("work/specs/archive/old.md", "Old Nested"),
        ];
        let cols = vec![CollectionMeta {
            path: "work/specs/tasks.board.json".into(),
            kind: VaultFileKind::Board,
            title: "Board Tasks".into(),
            item_count: 2,
            column_count: 3,
            excerpt: String::new(),
            modified: 0,
            pinned: false,
        }];

        let nested = list_folder_siblings("work/specs", &notes, &cols);
        assert_eq!(
            nested.iter().map(|s| s.title.as_str()).collect::<Vec<_>>(),
            vec!["alpha spec", "Beta Spec", "Board Tasks"]
        );

        let root = list_folder_siblings("", &notes, &cols);
        assert_eq!(root.len(), 1);
        assert_eq!(root[0].path, "root.md");
    }
}
