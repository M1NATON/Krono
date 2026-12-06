use super::contents::render_sidebar_contents;
use super::{SIDEBAR_MAX_W, SIDEBAR_MIN_W};
use crate::i18n::Lang;
use crate::storage::index::CollectionMeta;
use crate::ui::components::draw_outer_right_border;
use crate::ui::motion::with_alpha;
use crate::ui::theme::ThemePalette;
use crate::ui::{
    CalendarUiState, CanvasAction, CollectionAction, NoteAction, PagesTreeUiState, ShellAction,
    SidebarModulesState, SyncUiState, UiAction, VaultAction, ViewMode,
};
use eframe::egui;
use eframe::egui::{pos2, vec2, Color32, CornerRadius, Margin, Rect, Sense, Stroke};
use krono_core::note::NoteMeta;
use std::collections::HashSet;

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

    let bg_art = crate::ui::empty_state::get_frame_bg_art(ctx);
    let panel_fill = if bg_art.enabled && bg_art.scope == crate::config::BgArtScope::Everywhere {
        crate::ui::motion::lerp_color(p.bg_canvas, p.bg_sidebar, 0.35)
    } else {
        p.bg_sidebar
    };
    let mut panel = egui::Panel::left("krono_sidebar")
        .show_separator_line(false)
        .resizable(settled)
        .frame(
            egui::Frame::NONE
                .fill(panel_fill)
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
