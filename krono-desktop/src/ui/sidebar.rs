use crate::i18n::{format_relative_time, month_name, strings, Lang};
use crate::storage::index::CollectionMeta;
use crate::ui::calendar_widget::render_diary_calendar;
use crate::ui::components::{
    context_menu_row, draw_outer_right_border, hairline_h, icon_button, paint_badge_dot,
    section_heading, shortcut_label, sidebar_row, tag_chip,
};
use crate::ui::icons::{draw_icon, draw_sync_icon, Icon};
use crate::ui::motion::{anim_bool_eased, lerp_color, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::{
    note_matches_tag_filters, CalendarUiState, CanvasAction, CollectionAction, CreateItemKind,
    FocusZone, NoteAction, PagesKindFilter, PagesSortOrder, PagesTreeUiState, SettingsTab,
    ShellAction, SidebarModule, SidebarModulesState, SyncAction, SyncUiState, TagFilterMode,
    UiAction, VaultAction, ViewMode,
};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, CursorIcon, Margin, Rect, Sense, Stroke, Ui,
};
use krono_core::{daily::is_daily_hub_path, note::NoteMeta, path::VaultFileKind};
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy)]
enum TreeEntry<'a> {
    Note(&'a NoteMeta),
    Collection(&'a CollectionMeta),
}

impl<'a> TreeEntry<'a> {
    fn path(self) -> &'a str {
        match self {
            Self::Note(n) => &n.path,
            Self::Collection(c) => &c.path,
        }
    }

    fn title(self) -> &'a str {
        match self {
            Self::Note(n) => &n.title,
            Self::Collection(c) => &c.title,
        }
    }

    fn modified(self) -> i64 {
        match self {
            Self::Note(n) => n.modified,
            Self::Collection(c) => c.modified,
        }
    }

    fn pinned(self) -> bool {
        match self {
            Self::Note(n) => n.pinned,
            Self::Collection(c) => c.pinned,
        }
    }

    fn icon(self, in_pinned: bool) -> Icon {
        match self {
            Self::Note(n) => {
                if n.is_encrypted() {
                    Icon::Lock
                } else if in_pinned {
                    Icon::Pin
                } else {
                    Icon::Document
                }
            }
            Self::Collection(c) => match c.kind {
                VaultFileKind::Table => Icon::Table,
                VaultFileKind::Canvas => Icon::Canvas,
                _ => Icon::Board,
            },
        }
    }

    fn is_selected(
        self,
        view_mode: ViewMode,
        selected_note_path: Option<&str>,
        selected_col_path: Option<&str>,
        selected_canvas_path: Option<&str>,
    ) -> bool {
        match self {
            Self::Note(n) => view_mode == ViewMode::Editor && selected_note_path == Some(&n.path),
            Self::Collection(c) => match c.kind {
                VaultFileKind::Canvas => {
                    view_mode == ViewMode::Canvas && selected_canvas_path == Some(&c.path)
                }
                _ => view_mode == ViewMode::Collection && selected_col_path == Some(&c.path),
            },
        }
    }

    fn push_open(self, actions: &mut Vec<UiAction>) {
        match self {
            Self::Note(n) => {
                actions.push(NoteAction::OpenNote(n.path.clone()).into());
                actions.push(ShellAction::SetViewMode(ViewMode::Editor).into());
            }
            Self::Collection(c) => match c.kind {
                VaultFileKind::Canvas => {
                    actions.push(CanvasAction::OpenCanvas(c.path.clone()).into())
                }
                _ => actions.push(CollectionAction::OpenCollection(c.path.clone()).into()),
            },
        }
    }
}

#[derive(Default)]
struct FolderNode<'a> {
    subfolders: BTreeMap<String, FolderNode<'a>>,
    entries: Vec<TreeEntry<'a>>,
}

fn folder_key_ci(subfolders: &BTreeMap<String, FolderNode<'_>>, seg: &str) -> String {
    let lower = seg.to_lowercase();
    if let Some(existing) = subfolders.keys().find(|k| k.to_lowercase() == lower) {
        existing.clone()
    } else {
        seg.to_string()
    }
}

fn ensure_folder_path<'a, 'b>(mut node: &'b mut FolderNode<'a>, folder_path: &str) {
    for seg in folder_path.split('/').filter(|s| !s.is_empty()) {
        let key = folder_key_ci(&node.subfolders, seg);
        node = node.subfolders.entry(key).or_default();
    }
}

fn insert_into_tree<'a>(node: &mut FolderNode<'a>, parts: &[&str], entry: TreeEntry<'a>) {
    if parts.len() <= 1 {
        node.entries.push(entry);
    } else {
        let key = folder_key_ci(&node.subfolders, parts[0]);
        let child = node.subfolders.entry(key).or_default();
        insert_into_tree(child, &parts[1..], entry);
    }
}

const SIDEBAR_MIN_W: f32 = 150.0;
const SIDEBAR_MAX_W: f32 = 380.0;

#[allow(clippy::too_many_arguments)]
pub fn render_sidebar(
    root_ui: &mut egui::Ui,
    p: &ThemePalette,
    lang: Lang,
    sidebar_width: &mut f32,
    anim_t: f32,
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
) -> Vec<UiAction> {
    let ctx = &root_ui.ctx().clone();
    let mut actions = Vec::new();
    let target_w = (*sidebar_width).clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
    let current_w = (target_w * anim_t).max(1.0);
    let settled = anim_t > 0.99;
    let h_pad = 8.0 + ((target_w - SIDEBAR_MIN_W) / 60.0).clamp(0.0, 1.0) * 4.0;

    let mut panel = egui::Panel::left("krono_sidebar")
        .show_separator_line(false)
        .resizable(settled)
        .frame(
            egui::Frame::NONE
                .fill(p.bg_sidebar)
                .inner_margin(Margin::symmetric(
                    (h_pad).round().clamp(-128.0, 127.0) as i8,
                    12,
                )),
        );
    panel = if settled {
        panel
            .default_size(target_w)
            .size_range(SIDEBAR_MIN_W..=SIDEBAR_MAX_W)
    } else {
        panel.exact_size(current_w)
    };

    let panel_resp = panel.show(root_ui, |ui| {
        if anim_t < 0.35 {
            return;
        }
        let inner = ui.max_rect();
        let outer_rect = Rect::from_min_max(
            pos2(inner.left() - h_pad, inner.top() - 12.0),
            pos2(inner.right() + h_pad, inner.bottom() + 12.0),
        );
        crate::ui::empty_state::paint_sidebar_ambient_bg(ui, p, outer_rect);
        crate::ui::empty_state::paint_chrome_glass_overlay(ui, p, outer_rect, false);
        ui.set_clip_rect(ui.max_rect().expand(4.0));
        render_sidebar_contents(
            ctx,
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
            pages_ui,
            cal,
            sync,
            due_tasks_badge,
            modules,
            &mut actions,
        );
    });

    draw_outer_right_border(ctx, panel_resp.response.rect, p);
    if settled {
        *sidebar_width = panel_resp
            .response
            .rect
            .width()
            .clamp(SIDEBAR_MIN_W, SIDEBAR_MAX_W);
    }
    actions
}

#[allow(clippy::too_many_arguments)]
pub fn render_sidebar_drawer(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    anim_t: f32,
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
) -> (Vec<UiAction>, bool) {
    let mut actions = Vec::new();
    let mut dismiss = false;
    let screen = ctx.viewport_rect();

    let max_alpha = if p.is_dark { 135.0 } else { 75.0 };
    egui::Area::new(egui::Id::unique("krono_sidebar_drawer_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, (max_alpha * anim_t).round() as u8),
            );
            if resp.clicked() {
                dismiss = true;
            }
        });

    let drawer_w = 276.0_f32.min((screen.width() - 48.0).max(220.0));
    let x = screen.left() - drawer_w * (1.0 - anim_t);
    let mut sh = p.shadow_floating;
    sh.color = with_alpha(sh.color, anim_t);

    let area_resp = egui::Area::new(egui::Id::unique("krono_sidebar_drawer"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(x, screen.top()))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(p.bg_sidebar)
                .shadow(sh)
                .inner_margin(Margin::symmetric(12, 12))
                .show(ui, |ui| {
                    let inner_w = (drawer_w - 24.0).max(160.0);
                    let inner_h = (screen.height() - 24.0).max(200.0);
                    ui.set_min_size(vec2(inner_w, inner_h));
                    ui.set_max_size(vec2(inner_w, inner_h));
                    let inner = ui.max_rect();
                    let outer_rect = Rect::from_min_max(
                        pos2(inner.left() - 12.0, inner.top() - 12.0),
                        pos2(inner.right() + 12.0, inner.bottom() + 12.0),
                    );
                    crate::ui::empty_state::paint_sidebar_ambient_bg(ui, p, outer_rect);
                    crate::ui::empty_state::paint_chrome_glass_overlay(ui, p, outer_rect, false);
                    if anim_t >= 0.3 {
                        render_sidebar_contents(
                            ctx,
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
                            pages_ui,
                            cal,
                            sync,
                            due_tasks_badge,
                            modules,
                            &mut actions,
                        );
                    }
                });
        });

    let dr = area_resp.response.rect;
    ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("krono_sidebar_drawer_border"),
    ))
    .line_segment(
        [
            pos2(dr.right().round(), dr.top()),
            pos2(dr.right().round(), dr.bottom()),
        ],
        Stroke::new(1.0_f32, with_alpha(p.border_subtle, anim_t)),
    );

    if actions.iter().any(|a| {
        matches!(
            a,
            UiAction::Note(NoteAction::OpenNote(_))
                | UiAction::Collection(CollectionAction::OpenCollection(_))
                | UiAction::Canvas(CanvasAction::OpenCanvas(_))
                | UiAction::Note(NoteAction::CreateNote { .. })
                | UiAction::Collection(CollectionAction::CreateCollection { .. })
                | UiAction::Shell(ShellAction::OpenCreateModal(_))
                | UiAction::Vault(VaultAction::CreateInFolder { .. })
                | UiAction::Vault(VaultAction::StartCreateSubfolder(_))
                | UiAction::Shell(ShellAction::ReturnToNotesTab)
                | UiAction::Shell(ShellAction::SetViewMode(_))
                | UiAction::Shell(ShellAction::OpenSidebarModule(_))
                | UiAction::Shell(ShellAction::OpenPalette)
                | UiAction::Shell(ShellAction::OpenSettings(_))
                | UiAction::Shell(ShellAction::CloseSettings)
        )
    }) {
        dismiss = true;
    }

    (actions, dismiss)
}

#[allow(clippy::too_many_arguments)]
fn render_sidebar_contents(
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

    // 1. Quiet Header (skip duplicate brand header when custom_titlebar is enabled)
    if modules.custom_titlebar {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            let search_w = (ui.available_width() - 36.0).max(48.0);
            render_search_trigger_with_width(ctx, ui, p, lang, true, Some(search_w), actions);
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
            draw_icon(ui.painter(), logo_rect, Icon::Logo, p.text_primary);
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
                if icon_button(ui, p, Icon::Plus, s.tooltip_new_note, false).clicked() {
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
    let nav_count = 2usize
        + usize::from(modules.nav_tasks)
        + usize::from(modules.nav_graph)
        + usize::from(modules.nav_overview);
    let nav_btn_w = ((avail_nav_w - nav_gap * (nav_count.saturating_sub(1) as f32))
        / (nav_count as f32))
        .clamp(24.0, 48.0);
    let nav_btn_h = if compact_nav { 26.0 } else { 28.0 };
    let nav_icon_sz = if compact_nav { 13.5 } else { 15.0 };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(nav_gap, 3.0);
        let nav_icon_btn = |ui: &mut Ui,
                            icon: Icon,
                            tip: &str,
                            active: bool,
                            badge: bool|
         -> egui::Response {
            let (rect, resp) = ui.allocate_exact_size(vec2(nav_btn_w, nav_btn_h), Sense::click());
            let hov = anim_bool_eased(ctx, resp.id.with("hov"), resp.hovered(), 0.10);
            if active {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), p.accent_soft);
                ui.painter().rect_stroke(
                    rect,
                    CornerRadius::same(6),
                    Stroke::new(1.0_f32, with_alpha(p.accent, 0.55)),
                    egui::StrokeKind::Inside,
                );
            } else if hov > 0.01 {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), with_alpha(p.bg_hover, hov));
            }
            let col = if active {
                p.accent_text
            } else {
                lerp_color(p.text_muted, p.text_primary, hov)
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
        if nav_icon_btn(ui, Icon::CalendarDays, s.sb_nav_diary_today, false, false).clicked() {
            actions.push(NoteAction::OpenTodayNote.into());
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
    });

    ui.add_space(7.0);

    // 2b. Full-width Create CTA button (theme- & glass-aware)
    {
        let btn_w = ui.available_width().max(80.0);
        let (crect, cresp) = ui.allocate_exact_size(vec2(btn_w, 30.0), Sense::click());
        let chov = anim_bool_eased(ctx, cresp.id.with("hov"), cresp.hovered(), 0.11);
        let fill = lerp_color(
            p.accent_soft,
            with_alpha(p.accent, if p.is_dark { 0.34 } else { 0.24 }),
            chov,
        );
        let border = with_alpha(p.accent, 0.36 + 0.34 * chov);
        ui.painter().rect_filled(crect, CornerRadius::same(6), fill);
        ui.painter().rect_stroke(
            crect,
            CornerRadius::same(6),
            Stroke::new(1.0_f32, border),
            egui::StrokeKind::Inside,
        );
        draw_icon(
            ui.painter(),
            Rect::from_center_size(
                pos2(crect.left() + 14.0, crect.center().y),
                vec2(13.0, 13.0),
            ),
            Icon::Plus,
            p.accent_text,
        );
        let create_lbl = if lang == Lang::Ru {
            "Создать"
        } else {
            "Create"
        };
        let cg =
            ui.painter()
                .layout_no_wrap(create_lbl.to_string(), font_medium(12.5), p.accent_text);
        ui.painter().galley(
            pos2(crect.left() + 27.0, crect.center().y - cg.size().y * 0.5),
            cg,
            p.accent_text,
        );
        if btn_w >= 140.0 {
            let sc_g = ui.painter().layout_no_wrap(
                shortcut_label("N"),
                font_mono(10.5),
                with_alpha(p.accent_text, 0.72),
            );
            ui.painter().galley(
                pos2(
                    crect.right() - 10.0 - sc_g.size().x,
                    crect.center().y - sc_g.size().y * 0.5,
                ),
                sc_g,
                with_alpha(p.accent_text, 0.72),
            );
        }
        if cresp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(s.action_new_note)
            .clicked()
        {
            actions.push(ShellAction::OpenCreateModal(None).into());
        }
    }

    ui.add_space(6.0);
    hairline_h(ui, p);
    ui.add_space(6.0);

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

    if modules.show_block && (modules.show_media_library || modules.show_english) {
        ui.add_space(6.0);
        hairline_h(ui, p);
        ui.add_space(5.0);

        let spaces_hdr = if lang == Lang::Ru {
            "ПРОСТРАНСТВА"
        } else {
            "SPACES"
        };
        ui.label(
            egui::RichText::new(spaces_hdr)
                .font(font_medium(10.0))
                .color(p.text_muted),
        );
        ui.add_space(3.0);

        let row_w = ui.available_width().max(80.0);
        let space_row = |ui: &mut Ui, id_salt: &str, icon: Icon, label: &str| -> bool {
            let (r, resp) = ui.allocate_exact_size(vec2(row_w, 26.0), Sense::click());
            let hov = anim_bool_eased(ctx, resp.id.with(id_salt), resp.hovered(), 0.10);
            if hov > 0.01 {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(6), with_alpha(p.bg_hover, hov));
            }
            let icon_col = lerp_color(p.text_secondary, p.accent_text, 0.45 + 0.55 * hov);
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(r.left() + 12.0, r.center().y), vec2(14.0, 14.0)),
                icon,
                icon_col,
            );
            let fg = lerp_color(p.text_secondary, p.text_primary, 0.65 + 0.35 * hov);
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

        if modules.show_media_library && space_row(ui, "mod_media", Icon::Image, s.sb_module_media)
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
            if space_row(ui, "mod_lang", Icon::Globe, &lang_label) {
                actions.push(ShellAction::OpenSidebarModule(SidebarModule::English).into());
            }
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

        let sort_fg = if *pages_ui.sort != PagesSortOrder::NameAsc {
            p.accent_text
        } else {
            p.text_muted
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
                        p.bg_hover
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
                        p.bg_hover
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
            let fg = if active { p.text_primary } else { p.text_muted };
            let g = ui
                .painter()
                .layout_no_wrap(lbl.to_string(), tab_font.clone(), fg);
            let (r, resp) =
                ui.allocate_exact_size(vec2(g.size().x + tab_pad, 22.0), Sense::click());
            if active {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(6), p.bg_selected);
            } else if resp.hovered() {
                ui.painter()
                    .rect_filled(r, CornerRadius::same(6), p.bg_hover);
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
    let scroll_h = (ui.available_height() - 42.0).max(80.0);
    egui::ScrollArea::vertical()
        .id_salt("sidebar_tree_scroll")
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .max_height(scroll_h)
        .show(ui, |ui| {
            if *pages_ui.tree_tab == crate::ui::SidebarTreeTab::Tags {
                render_tags_tab_list(ui, p, lang, tag_counts, pages_ui, actions);
            } else {
                render_pages_and_tags_tree_inner(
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
                    Some(&modules),
                    pages_ui,
                    actions,
                );
            }
        });

    // 5. Pinned Footer (Sync + Language + Theme + Settings)
    let compact_footer = ui.available_width() < 185.0;
    let right_controls_w = if compact_footer { 94.0 } else { 104.0 };
    let lang_btn_w = if compact_footer { 22.0 } else { 28.0 };
    ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            let sync_col = if sync.busy {
                p.accent_text
            } else if sync.configured {
                p.text_secondary
            } else {
                p.text_muted
            };
            let max_sync_w = (ui.available_width() - right_controls_w).max(22.0);
            let show_sync_text = max_sync_w >= 44.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(max_sync_w, 28.0), Sense::click());
            let hov = anim_bool_eased(ctx, resp.id.with("hov"), resp.hovered(), 0.10);
            if hov > 0.01 {
                ui.painter()
                    .rect_filled(rect, CornerRadius::same(6), with_alpha(p.bg_hover, hov));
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

            let footer_sync_label = if sync.configured && !sync.busy && sync.pending_changes > 0 {
                format!(
                    "{} {} · {}",
                    sync.pending_changes, s.sync_pending_short, sync.status_text
                )
            } else {
                sync.status_text.to_string()
            };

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
                        with_alpha(p.bg_hover, lhov),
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

pub(crate) fn render_search_trigger(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    show_shortcut: bool,
    actions: &mut Vec<UiAction>,
) {
    render_search_trigger_with_width(ctx, ui, p, lang, show_shortcut, None, actions);
}

fn render_search_trigger_with_width(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    show_shortcut: bool,
    desired_w: Option<f32>,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let search_w = desired_w.unwrap_or_else(|| ui.available_width()).max(60.0);
    let row_h = if show_shortcut { 30.0 } else { 34.0 };
    let (srect, sresp) = ui.allocate_exact_size(vec2(search_w, row_h), Sense::click());
    let s_hov = anim_bool_eased(ctx, sresp.id.with("hov"), sresp.hovered(), 0.11);
    ui.painter().rect_filled(
        srect,
        CornerRadius::same(
            (if show_shortcut { 6.0_f32 } else { 8.0_f32 })
                .round()
                .clamp(0.0, 255.0) as u8,
        ),
        lerp_color(p.bg_elevated, p.bg_hover, s_hov),
    );
    ui.painter().rect_stroke(
        srect,
        CornerRadius::same(
            (if show_shortcut { 6.0_f32 } else { 8.0_f32 })
                .round()
                .clamp(0.0, 255.0) as u8,
        ),
        Stroke::new(
            1.0_f32,
            lerp_color(p.border_hairline, p.border_subtle, s_hov),
        ),
        egui::StrokeKind::Inside,
    );
    let ir = Rect::from_center_size(
        pos2(srect.left() + 13.0, srect.center().y),
        vec2(13.0, 13.0),
    );
    draw_icon(ui.painter(), ir, Icon::Search, p.text_muted);
    let show_sc = show_shortcut && search_w >= 132.0;
    let sc_g = if show_sc {
        Some(
            ui.painter()
                .layout_no_wrap(shortcut_label("K"), font_mono(10.5), p.text_muted),
        )
    } else {
        None
    };
    let sc_reserved = sc_g.as_ref().map_or(8.0, |g| g.size().x + 16.0);
    let mut sjob = egui::text::LayoutJob::single_section(
        s.search_placeholder.to_string(),
        egui::TextFormat {
            font_id: font_body(if show_shortcut { 12.5 } else { 13.5 }),
            color: p.text_muted,
            ..Default::default()
        },
    );
    sjob.wrap = egui::text::TextWrapping {
        max_width: (search_w - 25.0 - sc_reserved).max(16.0),
        max_rows: 1,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let sg = ui.fonts_mut(|f| f.layout_job(sjob));
    ui.painter().galley(
        pos2(srect.left() + 25.0, srect.center().y - sg.size().y * 0.5),
        sg,
        p.text_muted,
    );
    if let Some(sc_g) = sc_g {
        ui.painter().galley(
            pos2(
                srect.right() - 10.0 - sc_g.size().x,
                srect.center().y - sc_g.size().y * 0.5,
            ),
            sc_g,
            p.text_muted,
        );
    }
    if sresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        actions.push(ShellAction::OpenPalette.into());
    }
}

fn entry_matches_filter(entry: TreeEntry<'_>, filter: PagesKindFilter) -> bool {
    match filter {
        PagesKindFilter::All => true,
        PagesKindFilter::Notes => matches!(entry, TreeEntry::Note(_)),
        PagesKindFilter::Boards => {
            matches!(entry, TreeEntry::Collection(c) if c.kind == VaultFileKind::Board)
        }
        PagesKindFilter::Tables => {
            matches!(entry, TreeEntry::Collection(c) if c.kind == VaultFileKind::Table)
        }
        PagesKindFilter::Canvases => {
            matches!(entry, TreeEntry::Collection(c) if c.kind == VaultFileKind::Canvas)
        }
    }
}

fn is_system_root_folder(_top_seg: &str, _modules: &SidebarModulesState) -> bool {
    false
}

fn render_tags_tab_list(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    tag_counts: &[(String, usize)],
    pages_ui: &mut PagesTreeUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    if tag_counts.is_empty() {
        ui.label(
            egui::RichText::new("—")
                .font(font_body(12.0))
                .color(p.text_muted),
        );
        return;
    }
    ui.add(
        egui::TextEdit::singleline(pages_ui.tag_query)
            .hint_text(s.tags_search_placeholder)
            .font(font_body(12.0))
            .desired_width(ui.available_width()),
    );
    ui.add_space(6.0);

    if !pages_ui.active_tags.is_empty() {
        ui.horizontal(|ui| {
            let mode_lbl = match *pages_ui.tag_mode {
                TagFilterMode::Any => s.tags_mode_or,
                TagFilterMode::All => s.tags_mode_and,
            };
            let mode_btn = ui.add(
                egui::Button::new(
                    egui::RichText::new(mode_lbl)
                        .font(font_mono(10.5))
                        .color(p.accent_text),
                )
                .fill(p.accent_soft)
                .corner_radius(CornerRadius::same(5))
                .min_size(vec2(0.0, 20.0)),
            );
            if mode_btn.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                let next = match *pages_ui.tag_mode {
                    TagFilterMode::Any => TagFilterMode::All,
                    TagFilterMode::All => TagFilterMode::Any,
                };
                actions.push(NoteAction::SetTagFilterMode(next).into());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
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
        });
        ui.add_space(6.0);
    }

    let suggested = krono_core::search::suggest_tags(pages_ui.tag_query, tag_counts, 80);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        for sug in suggested {
            let tag = &sug.tag;
            let selected = pages_ui
                .active_tags
                .iter()
                .any(|at| at.eq_ignore_ascii_case(tag));
            let label = format!("{tag} · {}", sug.count);
            let (resp, _) = tag_chip(ui, p, &label, false);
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

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_pages_and_tags_tree(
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
    pages_ui: &mut PagesTreeUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    render_pages_and_tags_tree_inner(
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
        true,
        None,
        pages_ui,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_pages_and_tags_tree_inner(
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
    let s = strings(lang);

    let mut pinned_entries: Vec<TreeEntry<'_>> = Vec::new();
    for n in notes {
        if n.pinned
            && entry_matches_filter(TreeEntry::Note(n), *pages_ui.filter)
            && note_matches_tag_filters(&n.tags, active_tags, *pages_ui.tag_mode)
        {
            pinned_entries.push(TreeEntry::Note(n));
        }
    }
    if active_tags.is_empty() {
        for c in collections {
            if c.pinned && entry_matches_filter(TreeEntry::Collection(c), *pages_ui.filter) {
                pinned_entries.push(TreeEntry::Collection(c));
            }
        }
    }
    pinned_entries.sort_by_key(|a| a.title().to_lowercase());

    if !pinned_entries.is_empty() {
        ui.horizontal(|ui| {
            section_heading(ui, p, s.pinned_section);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                ui.label(
                    egui::RichText::new(pinned_entries.len().to_string())
                        .font(font_mono(11.0))
                        .color(p.text_muted),
                );
            });
        });
        ui.add_space(4.0);
        for entry in pinned_entries {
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

    let mut root = FolderNode::default();
    let mut notes_n = 0usize;
    let mut boards_n = 0usize;
    let mut tables_n = 0usize;
    let mut canvases_n = 0usize;
    let mut filtered_count = 0usize;
    let hide_system = !*pages_ui.show_system_folders && active_tags.is_empty();
    for note in notes {
        if !note_matches_tag_filters(&note.tags, active_tags, *pages_ui.tag_mode) {
            continue;
        }
        if hide_system {
            if let (Some(m), Some((top, _))) = (modules, note.path.split_once('/')) {
                if is_system_root_folder(top, m) {
                    continue;
                }
            }
        }
        notes_n += 1;
        let entry = TreeEntry::Note(note);
        if !entry_matches_filter(entry, *pages_ui.filter) {
            continue;
        }
        let parts: Vec<&str> = note.path.split('/').collect();
        insert_into_tree(&mut root, &parts, entry);
        filtered_count += 1;
    }
    if active_tags.is_empty() {
        for col in collections {
            if hide_system {
                if let (Some(m), Some((top, _))) = (modules, col.path.split_once('/')) {
                    if is_system_root_folder(top, m) {
                        continue;
                    }
                }
            }
            match col.kind {
                VaultFileKind::Board => boards_n += 1,
                VaultFileKind::Table => tables_n += 1,
                VaultFileKind::Canvas => canvases_n += 1,
                _ => {}
            }
            let entry = TreeEntry::Collection(col);
            if !entry_matches_filter(entry, *pages_ui.filter) {
                continue;
            }
            let parts: Vec<&str> = col.path.split('/').collect();
            insert_into_tree(&mut root, &parts, entry);
            filtered_count += 1;
        }
        for folder in vault_folders {
            let top = folder.split('/').next().unwrap_or(folder.as_str());
            if hide_system && modules.is_some_and(|m| is_system_root_folder(top, m)) {
                continue;
            }
            ensure_folder_path(&mut root, folder);
        }
    }
    let total_all = notes_n + boards_n + tables_n + canvases_n;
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

    let kb_sel_key = if kb_active {
        pages_ui.kb_nav.sidebar_selected_key.as_deref()
    } else {
        None
    };
    let mut visible_kb_rows: Vec<SidebarKbRow> = Vec::new();

    render_folder_node(
        ui,
        p,
        lang,
        "",
        &root,
        0,
        selected_path,
        selected_collection_path,
        selected_canvas_path,
        view_mode,
        expanded_folders,
        pinned_folders,
        folder_order,
        *pages_ui.sort,
        compact_touch,
        active_item_drag.as_ref(),
        &mut drop_target,
        kb_sel_key.map(|k| (k, kb_moved)),
        &mut visible_kb_rows,
        actions,
    );
    if !compact_touch {
        ui.ctx()
            .data_mut(|d| d.insert_temp(kb_rows_id, visible_kb_rows));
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

#[derive(Clone, Debug)]
struct ItemDragState {
    path: String,
    label: String,
    icon: Icon,
    start_pos: egui::Pos2,
    active: bool,
}

#[derive(Clone, Debug)]
struct FolderDragState {
    parent_prefix: String,
    folder_path: String,
    label: String,
    is_daily_root: bool,
    is_pinned: bool,
    start_pos: egui::Pos2,
    grab_offset_y: f32,
    row_rect: Rect,
    target_in_group: usize,
    active: bool,
}

#[derive(Clone, Debug)]
enum SidebarKbRow {
    Folder { path: String, is_open: bool },
    Note(String),
    Collection(String),
    Canvas(String),
}

impl SidebarKbRow {
    fn key(&self) -> &str {
        match self {
            Self::Folder { path, .. }
            | Self::Note(path)
            | Self::Collection(path)
            | Self::Canvas(path) => path,
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn render_folder_node(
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

#[allow(clippy::too_many_arguments)]
fn render_entry_row_with_menu(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    entry: TreeEntry<'_>,
    id_salt: (&str, &str),
    in_pinned: bool,
    is_selected: bool,
    indent: f32,
    compact_touch: bool,
    actions: &mut Vec<UiAction>,
) {
    render_entry_row_with_menu_kb(
        ui,
        p,
        lang,
        entry,
        id_salt,
        in_pinned,
        is_selected,
        None,
        indent,
        compact_touch,
        actions,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_entry_row_with_menu_kb(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    entry: TreeEntry<'_>,
    id_salt: (&str, &str),
    in_pinned: bool,
    is_selected: bool,
    kb_moved: Option<bool>,
    indent: f32,
    compact_touch: bool,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let resp = if compact_touch {
        touch_entry_row(ui, p, lang, entry, is_selected, indent)
    } else {
        sidebar_row(
            ui,
            p,
            id_salt,
            entry.icon(in_pinned),
            entry.title(),
            None,
            is_selected,
            indent,
        )
    };
    if !compact_touch && !in_pinned && resp.drag_started() {
        let folder_drag_active = ui
            .ctx()
            .data(|d| d.get_temp::<FolderDragState>(egui::Id::unique("krono_folder_drag")))
            .is_some();
        if !folder_drag_active {
            if let Some(pos) = ui
                .ctx()
                .pointer_interact_pos()
                .or_else(|| ui.ctx().pointer_hover_pos())
            {
                ui.ctx().data_mut(|d| {
                    d.insert_temp(
                        egui::Id::unique("krono_item_drag"),
                        ItemDragState {
                            path: entry.path().to_string(),
                            label: entry.title().to_string(),
                            icon: entry.icon(in_pinned),
                            start_pos: pos,
                            active: false,
                        },
                    );
                });
            }
        }
    }
    if let Some(moved) = kb_moved {
        ui.painter().rect_stroke(
            resp.rect,
            CornerRadius::same(6),
            Stroke::new(1.5_f32, p.accent),
            egui::StrokeKind::Inside,
        );
        if moved {
            resp.scroll_to_me(Some(egui::Align::Center));
        }
    }
    if resp.clicked() {
        entry.push_open(actions);
    }
    resp.context_menu(|ui| {
        ui.set_min_width(164.0);
        ui.spacing_mut().item_spacing.y = 2.0;
        if context_menu_row(ui, p, entry.icon(false), s.open_btn, false).clicked() {
            entry.push_open(actions);
            ui.close();
        }
        let split_target = match entry {
            TreeEntry::Note(n) => Some(crate::ui::NavTarget::Note(n.path.clone())),
            TreeEntry::Collection(c) if c.kind != VaultFileKind::Canvas => {
                Some(crate::ui::NavTarget::Collection(c.path.clone()))
            }
            _ => None,
        };
        if let Some(st) = split_target {
            if context_menu_row(ui, p, Icon::Split, s.sidebar_ctx_open_right, false).clicked() {
                actions.push(ShellAction::OpenInSplit(st).into());
                ui.close();
            }
        }
        let pinned = entry.pinned();
        if context_menu_row(
            ui,
            p,
            if pinned { Icon::PinOff } else { Icon::Pin },
            if pinned {
                s.unpin_note_btn
            } else {
                s.pin_note_btn
            },
            false,
        )
        .clicked()
        {
            actions.push(VaultAction::TogglePin(entry.path().to_string()).into());
            ui.close();
        }
        if context_menu_row(ui, p, Icon::Edit, s.rename_btn, false).clicked() {
            actions.push(VaultAction::StartRename(entry.path().to_string()).into());
            ui.close();
        }
        if context_menu_row(ui, p, Icon::Copy, s.duplicate_btn, false).clicked() {
            actions.push(VaultAction::DuplicateNote(entry.path().to_string()).into());
            ui.close();
        }
        if matches!(entry, TreeEntry::Note(_)) {
            ui.add_space(2.0);
            hairline_h(ui, p);
            ui.add_space(2.0);
            let export_path = entry.path().to_string();
            if context_menu_row(ui, p, Icon::FileOutput, s.action_export_pdf, false).clicked() {
                actions.push(VaultAction::ExportNoteAsPdf(export_path.clone()).into());
                ui.close();
            }
            if context_menu_row(ui, p, Icon::FileOutput, s.action_export_md, false).clicked() {
                actions.push(VaultAction::ExportNoteAsMarkdown(export_path).into());
                ui.close();
            }
        }
        ui.add_space(2.0);
        hairline_h(ui, p);
        ui.add_space(2.0);
        if context_menu_row(ui, p, Icon::Trash, s.delete_btn, true).clicked() {
            actions.push(VaultAction::RequestDelete(entry.path().to_string()).into());
            ui.close();
        }
    });
}

fn touch_entry_row(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    entry: TreeEntry<'_>,
    selected: bool,
    indent_px: f32,
) -> egui::Response {
    let w = ui.available_width().max(80.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 38.0), Sense::click());
    let id = ui.make_persistent_id(("touch_entry_row", entry.path()));
    let hov = anim_bool_eased(ui.ctx(), id.with("hov"), resp.hovered(), 0.10);

    let bg = if selected {
        p.bg_selected
    } else if hov > 0.01 {
        with_alpha(p.bg_hover, hov)
    } else {
        Color32::TRANSPARENT
    };
    if bg.a() > 0 {
        ui.painter().rect_filled(rect, CornerRadius::same(7), bg);
    }

    let icon_x = rect.left() + 8.0 + indent_px;
    let ir = Rect::from_center_size(pos2(icon_x + 7.5, rect.center().y), vec2(15.0, 15.0));
    draw_icon(
        ui.painter(),
        ir,
        entry.icon(false),
        if selected {
            p.accent_text
        } else {
            p.text_muted
        },
    );

    let time_str = format_relative_time(lang, entry.modified());
    let time_g = ui
        .painter()
        .layout_no_wrap(time_str, font_mono(11.0), p.text_muted);
    let right_reserve = time_g.size().x + 28.0;

    let text_left = icon_x + 22.0;
    let max_text_w = (rect.right() - right_reserve - text_left).max(40.0);

    let mut job = egui::text::LayoutJob::single_section(
        entry.title().to_string(),
        egui::TextFormat {
            font_id: font_medium(14.0),
            color: p.text_primary,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_text_w,
        max_rows: 1,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let title_g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(
        pos2(text_left, rect.center().y - title_g.size().y * 0.5),
        title_g,
        p.text_primary,
    );

    match entry {
        TreeEntry::Note(note) => {
            if let Some(st) = note.status {
                let (_, dot_col, _) = p.status_colors(st);
                ui.painter().circle_filled(
                    pos2(rect.right() - 12.0, rect.center().y),
                    3.2,
                    dot_col,
                );
            }
        }
        TreeEntry::Collection(_) => {
            ui.painter()
                .circle_filled(pos2(rect.right() - 12.0, rect.center().y), 3.2, p.accent);
        }
    }
    ui.painter().galley(
        pos2(
            rect.right() - 22.0 - time_g.size().x,
            rect.center().y - time_g.size().y * 0.5,
        ),
        time_g,
        p.text_muted,
    );

    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn estimate_folder_height(
    node: &FolderNode<'_>,
    prefix: &str,
    expanded_folders: &HashSet<String>,
    spacing_y: f32,
    compact_touch: bool,
) -> f32 {
    let fh = if compact_touch { 34.0 } else { 27.0 };
    let nh = if compact_touch { 38.0 } else { 28.0 };
    let mut total = 0.0_f32;
    let mut count = 0usize;
    for (folder_name, child) in &node.subfolders {
        if count > 0 {
            total += spacing_y;
        }
        total += fh;
        count += 1;
        let folder_path = if prefix.is_empty() {
            folder_name.clone()
        } else {
            format!("{prefix}/{folder_name}")
        };
        if expanded_folders.contains(&folder_path) {
            let sub_h = estimate_folder_height(
                child,
                &folder_path,
                expanded_folders,
                spacing_y,
                compact_touch,
            );
            if sub_h > 0.0 {
                total += spacing_y + sub_h;
            }
        }
    }
    for _ in &node.entries {
        if count > 0 {
            total += spacing_y;
        }
        total += nh;
        count += 1;
    }
    total
}

#[cfg(test)]
mod tests {
    use super::*;
    use krono_core::note::NoteStatus;

    fn dummy_note(path: &str) -> NoteMeta {
        NoteMeta {
            path: path.into(),
            title: path.into(),
            status: Some(NoteStatus::Todo),
            tags: Vec::new(),
            excerpt: String::new(),
            modified: 0,
            word_count: 0,
            pinned: false,
            board_order: 0,
        }
    }

    #[test]
    fn estimates_folder_heights_accurately() {
        let empty = FolderNode::default();
        let expanded = HashSet::new();
        assert_eq!(
            estimate_folder_height(&empty, "", &expanded, 6.0, false),
            0.0
        );

        let a = dummy_note("projects/a.md");
        let b = dummy_note("projects/sub/b.md");
        let c = dummy_note("projects/sub/c.md");

        let mut root = FolderNode::default();
        for note in [&a, &b, &c] {
            let parts: Vec<&str> = note.path.split('/').collect();
            insert_into_tree(&mut root, &parts, TreeEntry::Note(note));
        }

        let projects = root.subfolders.get("projects").unwrap();
        assert_eq!(
            estimate_folder_height(projects, "projects", &expanded, 6.0, false),
            27.0 + 6.0 + 28.0
        );

        let mut expanded_sub = HashSet::new();
        expanded_sub.insert("projects/sub".to_string());
        assert_eq!(
            estimate_folder_height(projects, "projects", &expanded_sub, 6.0, false),
            27.0 + 6.0 + (28.0 + 6.0 + 28.0) + 6.0 + 28.0
        );
        assert_eq!(
            estimate_folder_height(projects, "projects", &expanded_sub, 6.0, true),
            34.0 + 6.0 + (38.0 + 6.0 + 38.0) + 6.0 + 38.0
        );
    }
}
