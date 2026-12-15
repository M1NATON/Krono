use super::pages::render_pages_tree_virtualized;
use super::search::{render_search_trigger, render_search_trigger_with_width};
use super::tags::render_tags_tab_list;
use crate::i18n::{strings, Lang};
use crate::storage::index::CollectionMeta;
use crate::ui::calendar_widget::render_diary_calendar;
use crate::ui::components::{hairline_h, icon_button, paint_badge_dot, shortcut_label};
use crate::ui::icons::{draw_icon, draw_sync_icon, Icon};
use crate::ui::motion::{anim_bool_eased, lerp_color, with_alpha};
use crate::ui::theme::{font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::{
    CalendarUiState, PagesKindFilter, PagesSortOrder, PagesTreeUiState, SettingsTab, ShellAction,
    SidebarModule, SidebarModulesState, SyncAction, SyncUiState, UiAction, VaultAction, ViewMode,
};
use eframe::egui;
use eframe::egui::{pos2, vec2, CornerRadius, CursorIcon, Rect, Sense, Stroke, Ui};
use krono_core::note::NoteMeta;
use std::collections::HashSet;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_sidebar_contents(
    ctx: &egui::Context,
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
    pages_ui: &mut PagesTreeUiState<'_>,
    cal: &mut CalendarUiState<'_>,
    sync: SyncUiState<'_>,
    due_tasks_badge: usize,
    modules: SidebarModulesState,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let glass = crate::ui::empty_state::get_frame_bg_art(ctx).glass_ui;

    let create_button = |ui: &mut Ui| {
        let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
        let hover = anim_bool_eased(ctx, resp.id.with("hover"), resp.hovered(), 0.1);
        ui.painter().rect_filled(
            rect,
            CornerRadius::same(8),
            lerp_color(p.accent_soft, p.surface_selected(glass), hover),
        );
        ui.painter().rect_stroke(
            rect,
            8,
            Stroke::new(1.0, with_alpha(p.accent, 0.34)),
            egui::StrokeKind::Inside,
        );
        draw_icon(ui.painter(), rect.shrink(7.0), Icon::Plus, p.accent_text);
        resp.on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{} ({})", s.action_new_note, shortcut_label("N")))
            .clicked()
    };

    // 1. Quiet Header (skip duplicate brand header when custom_titlebar is enabled)
    if modules.custom_titlebar {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let search_w = (ui.available_width() - 66.0).max(48.0);
            render_search_trigger_with_width(ctx, ui, p, lang, true, Some(search_w), actions);
            if create_button(ui) {
                actions.push(ShellAction::OpenCreateModal(None).into());
            }
            if icon_button(
                ui,
                p,
                Icon::SidebarToggle,
                s.tooltip_collapse_sidebar,
                false,
            )
            .clicked()
            {
                actions.push(ShellAction::ToggleSidebar.into());
            }
        });
    } else {
        ui.horizontal(|ui| {
            let (logo_rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
            crate::ui::icons::draw_logo_badge(ui.painter(), logo_rect, p.is_dark, p.border_subtle);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(s.app_name)
                    .font(font_semibold(15.0))
                    .color(p.text_primary),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if icon_button(
                    ui,
                    p,
                    Icon::SidebarToggle,
                    s.tooltip_collapse_sidebar,
                    false,
                )
                .clicked()
                {
                    actions.push(ShellAction::ToggleSidebar.into());
                }
                if create_button(ui) {
                    actions.push(ShellAction::OpenCreateModal(None).into());
                }
            });
        });
        ui.add_space(8.0);
        render_search_trigger(ctx, ui, p, lang, true, actions);
    }

    ui.add_space(8.0);

    // 2. Clean Primary Icon Navigation Bar (evenly distributed, no modules/settings clutter)
    let avail_nav_w = ui.available_width().max(120.0);
    let compact_nav = avail_nav_w < 215.0;
    let nav_gap = if compact_nav { 3.0 } else { 4.0 };
    let nav_count = 1usize
        + usize::from(modules.nav_tasks)
        + usize::from(modules.nav_graph)
        + usize::from(modules.nav_overview);
    let nav_btn_w =
        (avail_nav_w - 8.0 - nav_gap * (nav_count.saturating_sub(1) as f32)) / nav_count as f32;
    let nav_btn_h = if compact_nav { 26.0 } else { 28.0 };
    let nav_icon_sz = if compact_nav { 13.5 } else { 15.0 };
    egui::Frame::NONE
        .fill(p.surface_control(glass))
        .stroke(Stroke::new(1.0, p.surface_border(glass)))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(3)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(nav_gap, 3.0);
                let nav_icon_btn = |ui: &mut Ui,
                                    icon: Icon,
                                    tip: &str,
                                    active: bool,
                                    badge: bool|
                 -> egui::Response {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(nav_btn_w, nav_btn_h), Sense::click());
                    let hov = anim_bool_eased(ctx, resp.id.with("hov"), resp.hovered(), 0.10);
                    if active {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(6),
                            p.surface_selected(glass),
                        );
                    } else if hov > 0.01 {
                        ui.painter().rect_filled(
                            rect,
                            CornerRadius::same(6),
                            with_alpha(p.surface_hover(glass), hov),
                        );
                    }
                    let col = if active {
                        p.accent_text
                    } else {
                        lerp_color(p.text_secondary, p.text_primary, hov)
                    };
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(rect.center(), vec2(nav_icon_sz, nav_icon_sz)),
                        icon,
                        col,
                    );
                    if badge {
                        paint_badge_dot(
                            ui.painter(),
                            pos2(rect.right() - 5.0, rect.top() + 5.0),
                            p.accent,
                        );
                    }
                    resp.on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(tip)
                };

                let notes_active = matches!(
                    view_mode,
                    ViewMode::Editor | ViewMode::Collection | ViewMode::Canvas
                );
                if nav_icon_btn(ui, Icon::Notes, s.nav_notes, notes_active, false).clicked() {
                    actions.push(ShellAction::ReturnToNotesTab.into());
                }
                if modules.nav_tasks
                    && nav_icon_btn(
                        ui,
                        Icon::Task,
                        s.nav_tasks,
                        view_mode == ViewMode::Tasks,
                        due_tasks_badge > 0,
                    )
                    .clicked()
                {
                    actions.push(ShellAction::SetViewMode(ViewMode::Tasks).into());
                }
                if modules.nav_graph
                    && nav_icon_btn(
                        ui,
                        Icon::Graph,
                        s.nav_graph,
                        view_mode == ViewMode::Graph,
                        false,
                    )
                    .clicked()
                {
                    actions.push(ShellAction::SetViewMode(ViewMode::Graph).into());
                }
                if modules.nav_overview
                    && nav_icon_btn(
                        ui,
                        Icon::LayoutGrid,
                        s.nav_overview,
                        view_mode == ViewMode::Overview,
                        false,
                    )
                    .clicked()
                {
                    actions.push(ShellAction::SetViewMode(ViewMode::Overview).into());
                }
            })
        });

    ui.add_space(6.0);
    hairline_h(ui, p);
    ui.add_space(6.0);

    let spaces_hdr = if lang == Lang::Ru {
        "ПРОСТРАНСТВА"
    } else {
        "SPACES"
    };
    ui.label(
        egui::RichText::new(spaces_hdr)
            .font(font_medium(10.0))
            .color(p.text_secondary),
    );
    ui.add_space(3.0);

    render_diary_calendar(
        ctx,
        ui,
        p,
        lang,
        cal.open,
        cal.year,
        cal.month,
        cal.today,
        selected_path,
        cal.daily_dates,
        false,
        actions,
    );
    if modules.show_block {
        let row_w = ui.available_width().max(80.0);
        let space_row =
            |ui: &mut Ui, id_salt: &str, icon: Icon, label: &str, active: bool| -> bool {
                let (r, resp) = ui.allocate_exact_size(vec2(row_w, 28.0), Sense::click());
                let hov = anim_bool_eased(ctx, resp.id.with(id_salt), resp.hovered(), 0.10);
                if active {
                    ui.painter()
                        .rect_filled(r, CornerRadius::same(7), p.surface_selected(glass));
                    ui.painter().rect_filled(
                        Rect::from_min_size(r.min + vec2(2.0, 6.0), vec2(2.5, r.height() - 12.0)),
                        2,
                        p.accent,
                    );
                } else if hov > 0.01 {
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(7),
                        with_alpha(p.surface_hover(glass), hov),
                    );
                }
                let icon_col = if active {
                    p.accent_text
                } else {
                    lerp_color(p.text_secondary, p.accent_text, 0.45 + 0.55 * hov)
                };
                draw_icon(
                    ui.painter(),
                    Rect::from_center_size(pos2(r.left() + 12.0, r.center().y), vec2(14.0, 14.0)),
                    icon,
                    icon_col,
                );
                let fg = if active {
                    p.accent_text
                } else {
                    lerp_color(p.text_secondary, p.text_primary, 0.65 + 0.35 * hov)
                };
                let lg = ui
                    .painter()
                    .layout_no_wrap(label.to_string(), font_medium(12.5), fg);
                ui.painter().galley(
                    pos2(r.left() + 26.0, r.center().y - lg.size().y * 0.5),
                    lg,
                    fg,
                );
                resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
            };

        if modules.show_media_library
            && space_row(ui, "mod_media", Icon::Image, s.sb_module_media, false)
        {
            actions.push(ShellAction::OpenSidebarModule(SidebarModule::MediaLibrary).into());
        }
        if modules.show_english {
            let lang_label = {
                let raw = modules.study_language.trim();
                if raw.is_empty() {
                    s.sb_module_english.to_string()
                } else if let Some((_, ru, en)) =
                    crate::config::STUDY_LANGUAGE_PRESETS
                        .iter()
                        .find(|(id, ru, en)| {
                            id.eq_ignore_ascii_case(raw)
                                || ru.eq_ignore_ascii_case(raw)
                                || en.eq_ignore_ascii_case(raw)
                        })
                {
                    if lang == Lang::Ru {
                        (*ru).to_string()
                    } else {
                        (*en).to_string()
                    }
                } else {
                    raw.to_string()
                }
            };
            if space_row(
                ui,
                "mod_lang",
                Icon::Globe,
                &lang_label,
                view_mode == ViewMode::English,
            ) {
                actions.push(ShellAction::OpenSidebarModule(SidebarModule::English).into());
            }
        }
        if modules.show_storyboard
            && space_row(
                ui,
                "mod_storyboard",
                Icon::Clapperboard,
                s.sb_module_storyboard,
                view_mode == ViewMode::Storyboard,
            )
        {
            actions.push(ShellAction::OpenSidebarModule(SidebarModule::Storyboard).into());
        }
    }

    ui.add_space(6.0);
    hairline_h(ui, p);
    ui.add_space(6.0);

    // 3. Sticky Tree Header (`Файлы | Теги`) ABOVE ScrollArea
    let hdr_avail_w = ui.available_width();
    let compact_tree_hdr = hdr_avail_w < 205.0;
    let split_tree_hdr = hdr_avail_w < 180.0;
    let mut render_tree_actions = |ui: &mut Ui| {
        ui.spacing_mut().item_spacing.x = if compact_tree_hdr { 2.0 } else { 3.0 };
        let filter_active = *pages_ui.filter_open || *pages_ui.filter != PagesKindFilter::All;
        let (fr, fresp) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::click());
        if filter_active || fresp.hovered() {
            ui.painter().rect_filled(
                fr,
                CornerRadius::same(5),
                if *pages_ui.filter != PagesKindFilter::All {
                    p.accent_soft
                } else {
                    p.surface_hover(glass)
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
                p.text_secondary
            },
        );
        if fresp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(s.pages_filter_tooltip)
            .clicked()
        {
            *pages_ui.filter_open = !*pages_ui.filter_open;
        }

        let sort_fg = if *pages_ui.sort != PagesSortOrder::NameAsc {
            p.accent_text
        } else {
            p.text_secondary
        };
        let sresp = if compact_tree_hdr {
            let (sr, sresp) = ui.allocate_exact_size(vec2(19.0, 19.0), Sense::click());
            if sresp.hovered() || *pages_ui.sort != PagesSortOrder::NameAsc {
                ui.painter().rect_filled(
                    sr,
                    CornerRadius::same(5),
                    if *pages_ui.sort != PagesSortOrder::NameAsc {
                        p.accent_soft
                    } else {
                        p.surface_hover(glass)
                    },
                );
            }
            draw_icon(
                ui.painter(),
                Rect::from_center_size(sr.center(), vec2(11.0, 11.0)),
                Icon::Sort,
                sort_fg,
            );
            sresp
        } else {
            let sort_lbl = match *pages_ui.sort {
                PagesSortOrder::NameAsc => s.sort_az_short,
                PagesSortOrder::ModifiedDesc => s.sort_recent_short,
                PagesSortOrder::NameDesc => s.sort_za_short,
            };
            let sg = ui
                .painter()
                .layout_no_wrap(sort_lbl.to_string(), font_mono(10.0), sort_fg);
            let (sr, sresp) =
                ui.allocate_exact_size(vec2(sg.size().x + 20.0, 19.0), Sense::click());
            if sresp.hovered() || *pages_ui.sort != PagesSortOrder::NameAsc {
                ui.painter().rect_filled(
                    sr,
                    CornerRadius::same(5),
                    if *pages_ui.sort != PagesSortOrder::NameAsc {
                        p.accent_soft
                    } else {
                        p.surface_hover(glass)
                    },
                );
            }
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(sr.left() + 8.0, sr.center().y), vec2(10.5, 10.5)),
                Icon::Sort,
                sort_fg,
            );
            ui.painter().galley(
                pos2(sr.left() + 15.0, sr.center().y - sg.size().y * 0.5),
                sg,
                sort_fg,
            );
            sresp
        };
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
                    .rect_filled(cr, CornerRadius::same(4), p.surface_hover(glass));
            }
            let cc = cr.center();
            let col = if cresp.hovered() {
                p.text_primary
            } else {
                p.text_secondary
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
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = if compact_tree_hdr { 2.0 } else { 4.0 };
        let tab_font = font_medium(if compact_tree_hdr { 11.5 } else { 12.0 });
        let tab_pad = if compact_tree_hdr { 8.0 } else { 14.0 };
        for (tab, lbl) in [
            (crate::ui::SidebarTreeTab::Files, s.sb_tab_files),
            (crate::ui::SidebarTreeTab::Tags, s.sb_tab_tags),
        ] {
            let active = *pages_ui.tree_tab == tab;
            let fg = if active {
                p.text_primary
            } else {
                p.text_secondary
            };
            let g = ui
                .painter()
                .layout_no_wrap(lbl.to_string(), tab_font.clone(), fg);
            let (r, resp) =
                ui.allocate_exact_size(vec2(g.size().x + tab_pad, 22.0), Sense::click());
            if active {
                ui.painter().rect(
                    r,
                    CornerRadius::same(6),
                    p.surface_hover(glass),
                    Stroke::new(1.0, p.surface_border(glass)),
                    egui::StrokeKind::Inside,
                );
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(6), p.surface_hover(glass));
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
                *pages_ui.tree_tab = tab;
            }
        }

        if !split_tree_hdr && *pages_ui.tree_tab == crate::ui::SidebarTreeTab::Files {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                render_tree_actions(ui);
            });
        }
    });
    if split_tree_hdr && *pages_ui.tree_tab == crate::ui::SidebarTreeTab::Files {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            render_tree_actions(ui);
        });
    }

    if *pages_ui.tree_tab == crate::ui::SidebarTreeTab::Files
        && (*pages_ui.filter_open || *pages_ui.filter != PagesKindFilter::All)
    {
        ui.add_space(4.0);
        if ui
            .checkbox(pages_ui.show_system_folders, s.sb_show_system_folders)
            .changed()
        {
            actions.push(ShellAction::ConfigChanged.into());
        }
    }
    ui.add_space(4.0);

    // 4. Dense File Tree or Tags Tab (~85% height)
    let scroll_h = (ui.available_height() - 40.0).max(80.0);
    if *pages_ui.tree_tab == crate::ui::SidebarTreeTab::Tags {
        egui::ScrollArea::vertical()
            .id_salt("sidebar_tree_scroll")
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
            .max_height(scroll_h)
            .show(ui, |ui| {
                render_tags_tab_list(ui, p, lang, tag_counts, pages_ui, actions);
            });
    } else {
        render_pages_tree_virtualized(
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
            scroll_h,
            Some(&modules),
            pages_ui,
            actions,
        );
    }

    // 5. Pinned Footer (Sync + Language + Theme + Settings)
    let compact_footer = ui.available_width() < 185.0;
    let right_controls_w = if compact_footer { 94.0 } else { 104.0 };
    let lang_btn_w = if compact_footer { 22.0 } else { 28.0 };
    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let sync_col = p.text_secondary;
            let max_sync_w = (ui.available_width() - right_controls_w).max(22.0);
            let show_sync_text = max_sync_w >= 44.0;
            let footer_sync_label = if sync.configured && !sync.busy && sync.pending_changes > 0 {
                format!(
                    "{} {} · {}",
                    sync.pending_changes, s.sync_pending_short, sync.status_text
                )
            } else {
                sync.status_text.to_string()
            };
            let resp = if sync.busy
                && ui
                    .painter()
                    .layout_no_wrap(footer_sync_label.clone(), font_medium(12.5), sync_col)
                    .size()
                    .x
                    + 32.0
                    <= max_sync_w
            {
                crate::ui::components::ghost_sync_button(
                    ui,
                    p,
                    &footer_sync_label,
                    true,
                    sync.angle,
                    sync.configured,
                )
            } else {
                let (rect, resp) = ui.allocate_exact_size(vec2(max_sync_w, 28.0), Sense::click());
                let hov = anim_bool_eased(ctx, resp.id.with("hov"), resp.hovered(), 0.10);
                if hov > 0.01 {
                    ui.painter().rect_filled(
                        rect,
                        CornerRadius::same(6),
                        with_alpha(p.surface_hover(glass), hov),
                    );
                }

                let icon_x = if show_sync_text {
                    rect.left() + 11.0
                } else {
                    rect.center().x
                };
                if sync.busy {
                    let ir = Rect::from_center_size(
                        pos2(
                            if show_sync_text {
                                rect.left() + 12.0
                            } else {
                                rect.center().x
                            },
                            rect.center().y,
                        ),
                        vec2(13.0, 13.0),
                    );
                    draw_sync_icon(ui.painter(), ir, sync_col, sync.angle);
                } else {
                    let dot_col = if !sync.configured {
                        p.text_muted
                    } else if sync.pending_changes > 0 {
                        p.warning
                    } else {
                        p.success
                    };
                    paint_badge_dot(ui.painter(), pos2(icon_x, rect.center().y), dot_col);
                }

                if show_sync_text {
                    let mut job = egui::text::LayoutJob::single_section(
                        footer_sync_label.clone(),
                        egui::TextFormat {
                            font_id: font_medium(12.0),
                            color: lerp_color(sync_col, p.text_primary, hov),
                            ..Default::default()
                        },
                    );
                    job.wrap = egui::text::TextWrapping {
                        max_width: (max_sync_w - 24.0).max(16.0),
                        max_rows: 1,
                        break_anywhere: true,
                        overflow_character: Some('…'),
                    };
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    ui.painter().galley(
                        pos2(rect.left() + 21.0, rect.center().y - g.size().y * 0.5),
                        g,
                        sync_col,
                    );
                }
                resp
            };
            if resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(footer_sync_label)
                .clicked()
            {
                if sync.configured {
                    actions.push(SyncAction::SyncNow.into());
                } else {
                    actions.push(ShellAction::OpenSettings(SettingsTab::GitHub).into());
                }
            }

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if icon_button(
                    ui,
                    p,
                    Icon::Settings,
                    s.tooltip_settings,
                    view_mode == ViewMode::Settings,
                )
                .clicked()
                {
                    if view_mode == ViewMode::Settings {
                        actions.push(ShellAction::CloseSettings.into());
                    } else {
                        actions.push(ShellAction::OpenSettings(SettingsTab::General).into());
                    }
                }
                let theme_icon = if p.is_dark { Icon::Sun } else { Icon::Moon };
                if icon_button(ui, p, theme_icon, s.tooltip_theme, false).clicked() {
                    actions.push(ShellAction::ToggleTheme.into());
                }
                // Quiet RU/EN switcher
                let (lrect, lresp) = ui.allocate_exact_size(vec2(lang_btn_w, 28.0), Sense::click());
                let lhov = anim_bool_eased(ctx, lresp.id.with("hov"), lresp.hovered(), 0.10);
                if lhov > 0.01 {
                    ui.painter().rect_filled(
                        lrect,
                        CornerRadius::same(6),
                        with_alpha(p.surface_hover(glass), lhov),
                    );
                }
                let lcol = lerp_color(p.text_secondary, p.text_primary, lhov);
                let g = ui
                    .painter()
                    .layout_no_wrap(lang.code().to_string(), font_mono(11.0), lcol);
                ui.painter().galley(
                    pos2(
                        lrect.center().x - g.size().x * 0.5,
                        lrect.center().y - g.size().y * 0.5,
                    ),
                    g,
                    lcol,
                );
                if lresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    actions.push(ShellAction::ToggleLang.into());
                }
            });
        });
        ui.add_space(6.0);
        hairline_h(ui, p);
    });
}
