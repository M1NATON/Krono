mod central;
mod chrome;
mod side_panels;

use super::{today_local, KronoApp};
use crate::i18n::{format_relative_time, strings};
use crate::storage::vault::{create_vault_folder, list_custom_templates};
use crate::ui::{
    command_palette::render_command_palette,
    components::ToastKind,
    dialogs::{
        render_create_item_modal, render_create_subfolder_modal, render_delete_modal,
        render_rename_modal,
    },
    image_cache::render_image_lightbox,
    motion::anim_bool_eased,
    scratchpad::render_scratchpad_viewport,
    CryptoAction, LayoutClass, SyncUiState, ViewMode,
};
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

        // 5. Command Palette Modal
        let palette_was_open = self.cmd_palette.open;
        let palette_data = crate::ui::command_palette::PaletteData {
            hits: &self.cmd_palette.hits,
            all_tags: &self.vault.tag_counts,
            notes: &self.vault.notes,
            current_note_title: &self.note.current_doc.frontmatter.title,
            current_note_body: &self.note.current_doc.body,
            current_headings: &self.note.cached_headings,
            vault_dir: &self.config.vault_dir,
        };
        let (q_changed, pal_actions) = render_command_palette(
            ctx,
            &palette,
            lang,
            &mut self.cmd_palette.open,
            &mut self.cmd_palette.query,
            &mut self.cmd_palette.selected,
            &palette_data,
            &mut self.vault.embedded_notes_cache,
        );
        if q_changed {
            self.refresh_palette_hits();
        }
        actions.extend(pal_actions);
        if palette_was_open && !self.cmd_palette.open {
            self.finish_palette_close(ctx);
        }
        let ctrl_tab_action = self.nav.ctrl_tab.as_ref().and_then(|ctrl_tab| {
            crate::ui::tab_switcher::render_tab_switcher(
                ctx,
                &palette,
                self.config.language,
                ctrl_tab,
            )
        });
        if let Some(crate::ui::tab_switcher::TabSwitcherAction::Commit(idx)) = ctrl_tab_action {
            self.ctrl_tab_commit_selected(ctx, Some(idx));
        }

        // 6. Action Dialogs (Create Modal, Rename & Delete)
        let folders_for_modal = if self.modals.create_modal.open {
            self.existing_folders_list()
        } else {
            Vec::new()
        };
        if self.modals.create_modal.open {
            let vault_dir = &self.config.vault_dir;
            let custom_templates = self
                .vault
                .cached_custom_templates
                .get_or_insert_with(|| list_custom_templates(vault_dir));
            if let Some(act) = render_create_item_modal(
                ctx,
                &palette,
                lang,
                &mut self.modals.create_modal,
                &folders_for_modal,
                custom_templates,
            ) {
                actions.push(act);
            }
        }

        if let Some((parent, name)) = render_create_subfolder_modal(
            ctx,
            &palette,
            lang,
            &mut self.modals.create_subfolder_parent,
            &mut self.modals.create_subfolder_draft,
        ) {
            let _write_guard = self.watcher.scoped_write();
            match create_vault_folder(&self.config.vault_dir, &parent, &name) {
                Ok(rel) => {
                    self.expand_parents(&format!("{rel}/_"));
                    self.reload_index_caches();
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
        }

        if let Some((old_path, new_title)) = render_rename_modal(
            ctx,
            &palette,
            lang,
            &mut self.modals.rename_target,
            &mut self.modals.rename_draft,
        ) {
            self.perform_rename(&old_path, &new_title);
        }

        if let Some(del_path) =
            render_delete_modal(ctx, &palette, lang, &mut self.modals.delete_target)
        {
            if let Some(folder) = del_path.strip_suffix('/') {
                self.delete_folder(folder);
            } else {
                self.perform_delete(&del_path);
            }
        }

        // 6b. Fullscreen Image Lightbox
        render_image_lightbox(
            ctx,
            &palette,
            lang,
            &self.config.vault_dir,
            &mut self.image_cache,
            &mut self.modals.lightbox_image,
        );

        // 6c. Quick Capture Scratchpad (standalone always-on-top viewport)
        let sp_hotkey = self.tray.hotkey_label();
        if let Some(sp_action) =
            render_scratchpad_viewport(ctx, &palette, lang, &mut self.scratchpad, sp_hotkey)
        {
            self.handle_scratchpad_action(ctx, sp_action);
        }
        if self.scratchpad.draft_dirty && !self.scratchpad.open {
            self.persist_scratchpad_draft();
        }

        // 6c2. Floating note window (above any view, read-only preview)
        if self.floating_note.is_open() {
            let path = self.floating_note.path.clone().unwrap_or_default();
            let body = self
                .floating_live_body(&path)
                .unwrap_or_else(|| self.floating_note.cached_body.clone());
            let floating_notes = self.collect_embedded_notes_for_body(&body);
            let md = crate::ui::floating_note::FloatingPreviewCtx {
                today,
                heading_serif: self.config.heading_serif,
                resolved_titles: &self.vault.resolved_titles,
                copied_code_hash: self.note.copied_code_hash,
                vault_dir: &self.config.vault_dir,
                image_cache: &mut self.image_cache,
                embedded_boards: &self.vault.embedded_boards,
                available_boards: &available_boards,
                embedded_notes: &floating_notes,
            };
            if let Some(action) = crate::ui::floating_note::render_floating_note(
                ctx,
                &palette,
                lang,
                &mut self.floating_note,
                &body,
                md,
            ) {
                match action {
                    crate::ui::floating_note::FloatingNoteAction::Close => {
                        self.floating_note.close();
                    }
                    crate::ui::floating_note::FloatingNoteAction::OpenInMain(path) => {
                        self.floating_note.close();
                        self.handle_note_action(ctx, crate::ui::NoteAction::OpenNote(path));
                    }
                    crate::ui::floating_note::FloatingNoteAction::Navigate(target) => {
                        if let Some(path) = self.find_note_by_wikilink(&target) {
                            self.open_floating_note(&path);
                        }
                    }
                }
            }
        }

        // 6d. Stage 5.1 Bulk Modals (Global Replace & Tag Rename)
        match crate::ui::bulk_modals::render_global_replace_modal(
            ctx,
            &palette,
            lang,
            &mut self.modals.global_replace,
        ) {
            crate::ui::bulk_modals::BulkModalOutcome::Rescan => self.scan_global_replace(),
            crate::ui::bulk_modals::BulkModalOutcome::Apply => self.apply_global_replace(),
            crate::ui::bulk_modals::BulkModalOutcome::None => {}
        }
        if self.modals.tag_rename.open {
            let existing_tags: Vec<String> = self
                .vault
                .tag_counts
                .iter()
                .map(|(t, _)| t.clone())
                .collect();
            match crate::ui::bulk_modals::render_tag_rename_modal(
                ctx,
                &palette,
                lang,
                &mut self.modals.tag_rename,
                &existing_tags,
            ) {
                crate::ui::bulk_modals::BulkModalOutcome::Rescan => self.scan_tag_rename(),
                crate::ui::bulk_modals::BulkModalOutcome::Apply => self.apply_tag_rename(),
                crate::ui::bulk_modals::BulkModalOutcome::None => {}
            }
        }

        if crate::ui::vault_modals::render_vault_crypto_modal(
            ctx,
            &palette,
            lang,
            &mut self.vault_crypto,
        ) {
            self.submit_crypto_modal();
        }

        // Compact Vault Status / Clipboard Countdown Pill
        let clip_secs = self.vault_crypto.clipboard_seconds_left();
        if self.vault_crypto.is_unlocked() || clip_secs.is_some() {
            egui::Area::new(egui::Id::unique("vault_status_pill"))
                .order(egui::Order::Foreground)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-16.0, -14.0))
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(palette.bg_elevated)
                        .stroke(egui::Stroke::new(1.0_f32, palette.border_subtle))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                if let Some(secs) = clip_secs {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{}: {secs}s",
                                            strings(lang).clipboard_clears_in
                                        ))
                                        .font(crate::ui::theme::font_mono(11.5))
                                        .color(palette.warning),
                                    );
                                }
                                if self.vault_crypto.is_unlocked()
                                    && crate::ui::components::secondary_button(
                                        ui,
                                        &palette,
                                        Some(crate::ui::icons::Icon::Lock),
                                        strings(lang).vault_lock_now_btn,
                                    )
                                    .clicked()
                                {
                                    actions.push(CryptoAction::LockVaultNow.into());
                                }
                            });
                        });
                });
        }

        // 6b. Interactive [[Wikilink]] Hover Peek Popover
        let blocking_modal = self.cmd_palette.open
            || self.modals.create_modal.open
            || self.modals.rename_target.is_some()
            || self.modals.delete_target.is_some()
            || self.vault_crypto.modal.is_some();
        if blocking_modal {
            crate::ui::wikilink_peek::dismiss_wikilink_peek(ctx);
        } else {
            actions.extend(crate::ui::wikilink_peek::render_wikilink_peek_popover(
                ctx,
                &palette,
                lang,
                self.vault.vault_revision,
                &self.vault.notes,
                &self.config.vault_dir,
                &mut self.vault.embedded_notes_cache,
            ));
        }

        // 7. Animated Toasts
        self.render_toasts_chrome(ctx, &palette);

        if self.view_mode != ViewMode::Settings {
            self.settings_ui.recording_shortcut = None;
        }
        if !actions.is_empty() {
            self.handle_actions(ctx, actions);
        }
        self.sync_and_save_vault_ui_state();
    }
}
