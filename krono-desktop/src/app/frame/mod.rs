mod central;
mod chrome;
mod overlays;
mod side_panels;

use super::{today_local, KronoApp};
use crate::i18n::{format_relative_time, strings};
use crate::ui::{motion::anim_bool_eased, LayoutClass, SyncUiState, ViewMode};
use central::CentralWorkspaceCtx;
use eframe::egui;

impl KronoApp {
    pub(super) fn render_workspace_frame(&mut self, root_ui: &mut egui::Ui) {
        let ctx = &root_ui.ctx().clone();
        self.poll_tmdb_events();
        if self.config.editor_spellcheck {
            self.spellchecker.ensure_loaded();
            self.spellchecker.poll_ready();
        }
        self.render_titlebar_chrome(root_ui);

        let embedded_notes = if self.view_mode == ViewMode::Editor
            && self.editor_mode != crate::ui::EditorMode::Edit
        {
            Self::collect_embedded_notes_from_parts(
                &self.vault.notes,
                &self.config.vault_dir,
                &mut self.vault.embedded_notes_cache,
                &self.note.current_doc.body,
            )
        } else if self.view_mode == ViewMode::Canvas {
            let md_paths: Vec<String> = self
                .active_canvas
                .doc
                .nodes
                .iter()
                .filter(|n| n.kind == krono_core::canvas::CanvasNodeKind::File)
                .filter_map(|n| n.file.clone())
                .filter(|fp| {
                    krono_core::path::VaultFileKind::from_path(fp)
                        == Some(krono_core::path::VaultFileKind::Markdown)
                })
                .collect();
            self.collect_embedded_notes_for_paths(&md_paths)
        } else {
            std::collections::HashMap::new()
        };
        let layout = LayoutClass::from_width(ctx.viewport_rect().width());
        if layout != self.responsive.last_layout_class {
            self.responsive.drawer_sidebar_open = false;
            self.responsive.drawer_inspector_open = false;
            self.responsive.last_layout_class = layout;
        }

        let desktop_sidebar_t = anim_bool_eased(
            ctx,
            egui::Id::unique("krono_sidebar_anim"),
            layout.is_desktop() && self.config.sidebar_open,
            0.18,
        );
        let drawer_sidebar_t = anim_bool_eased(
            ctx,
            egui::Id::unique("krono_sidebar_drawer_anim"),
            layout == LayoutClass::Compact && self.responsive.drawer_sidebar_open,
            0.18,
        );
        let desktop_inspector_t = anim_bool_eased(
            ctx,
            egui::Id::unique("krono_inspector_anim"),
            layout.is_desktop() && self.view_mode == ViewMode::Editor && self.config.inspector_open,
            0.18,
        );
        let drawer_inspector_t = anim_bool_eased(
            ctx,
            egui::Id::unique("krono_inspector_drawer_anim"),
            !layout.is_desktop()
                && self.view_mode == ViewMode::Editor
                && self.responsive.drawer_inspector_open,
            0.18,
        );

        let palette = self.palette;
        let lang = self.config.language;
        let s = strings(lang);
        let sync_busy = self.sync_worker.is_busy();
        let sync_configured = self
            .config
            .is_github_configured(self.settings_ui.has_saved_github_token);
        let sync_status_text = if sync_busy {
            s.syncing_label.to_string()
        } else if self.has_pending_local_sync_reconcile() {
            s.sync_index_updating_short.to_string()
        } else if !sync_configured {
            s.sync_not_configured.to_string()
        } else if let Some(ts) = self.sync_ui.last_sync_ts {
            format_relative_time(lang, ts)
        } else {
            s.synced_label.to_string()
        };

        let sync_ui = SyncUiState {
            busy: sync_busy,
            angle: self.sync_ui.sync_angle,
            configured: sync_configured,
            pending_changes: self.sync_ui.pending_sync_changes,
            status_text: &sync_status_text,
        };
        let can_back = self.can_nav_back();
        let can_forward = self.can_nav_forward();
        let recent_items = self.build_recent_tab_items();
        let vault_dir_snap = self.config.vault_dir.clone();
        let vault_counts = self.vault_counts();
        let today = today_local();
        let due_tasks_badge = self.due_tasks_badge_count(today);

        let mut actions = Vec::new();
        crate::ui::empty_state::set_frame_bg_art(ctx, self.config.bg_art_settings());

        // 1. Desktop Left Sidebar (smoothly animated width)
        self.render_desktop_sidebar_panel(
            root_ui,
            &palette,
            lang,
            layout,
            desktop_sidebar_t,
            today,
            sync_ui,
            due_tasks_badge,
            &mut actions,
        );

        // 2. Mobile Bottom Tab Bar (declared BEFORE CentralPanel so it reserves bottom inset)
        self.render_mobile_bottom_bar_chrome(root_ui, &palette, lang, layout, &mut actions);

        // 3. Top Bar
        self.render_topbar_chrome(
            root_ui,
            &palette,
            lang,
            layout,
            sync_ui,
            can_back,
            can_forward,
            &recent_items,
            &mut actions,
        );

        let prev_lg_depth = self.note.local_graph_depth;

        // 4. Desktop Right Inspector (smoothly animated panel, hidden by default)
        self.render_desktop_inspector_panel(
            root_ui,
            &palette,
            lang,
            layout,
            desktop_inspector_t,
            &mut actions,
        );

        // 5. Zen Footer & Central Panel
        self.render_zen_footer_chrome(root_ui, &palette, lang, &mut actions);
        let available_boards: Vec<(String, String)> = self
            .vault
            .collections
            .iter()
            .filter(|c| c.kind == krono_core::path::VaultFileKind::Board)
            .map(|c| (c.path.clone(), c.title.clone()))
            .collect();
        let cctx = CentralWorkspaceCtx {
            palette,
            lang,
            layout,
            today,
            sync_busy,
            vault_counts,
            vault_dir_snap: &vault_dir_snap,
            embedded_notes: &embedded_notes,
            available_boards: &available_boards,
        };
        crate::ui::set_frame_modal_open(ctx, self.is_any_modal_open());
        self.render_central_workspace(root_ui, ctx, &cctx, &mut actions);

        // 6. Overlay Drawers for Compact & Mobile viewports (AFTER CentralPanel)
        self.render_overlay_side_drawers(
            ctx,
            &palette,
            lang,
            layout,
            drawer_sidebar_t,
            drawer_inspector_t,
            today,
            sync_ui,
            due_tasks_badge,
            &mut actions,
        );

        if self.note.local_graph_depth != prev_lg_depth {
            self.refresh_document_derivations();
        }

        // 7. Modals, Overlays & Wikilink Peek
        self.render_frame_overlays(ctx, &palette, lang, today, &available_boards, &mut actions);

        // 8. Animated Toasts
        self.render_toasts_chrome(ctx, &palette);

        if self.view_mode != ViewMode::Settings {
            self.settings_ui.recording_shortcut = None;
        }
        if !actions.is_empty() {
            // Bind chrome and overlay edits before any queued navigation runs.
            let actions = actions
                .into_iter()
                .map(|action| {
                    if action.is_document_scoped() {
                        if let Some(path) = self.main_action_path(&action) {
                            return action
                                .bind_to_document(crate::ui::actions::ActionPane::Main, path);
                        }
                    }
                    action
                })
                .collect();
            self.handle_actions(ctx, actions);
        }
        self.sync_and_save_vault_ui_state();
    }
}
