use crate::app::KronoApp;
use crate::i18n::{strings, Lang};
use crate::storage::vault::{create_vault_folder, list_custom_templates};
use crate::ui::{
    command_palette::{render_command_palette, PaletteOutcome},
    components::ToastKind,
    dialogs::{
        render_create_item_modal, render_create_subfolder_modal, render_delete_modal,
        render_rename_modal,
    },
    image_cache::render_image_lightbox,
    scratchpad::render_scratchpad_viewport,
    theme::ThemePalette,
    CryptoAction, UiAction,
};
use eframe::egui;
use krono_core::daily::SimpleDate;

impl KronoApp {
    pub(super) fn render_frame_overlays(
        &mut self,
        ctx: &egui::Context,
        palette: &ThemePalette,
        lang: Lang,
        today: SimpleDate,
        available_boards: &[(String, String)],
        actions: &mut Vec<UiAction>,
    ) {
        if self.modals.markdown_help_open {
            crate::ui::settings::render_markdown_cheatsheet_modal(
                ctx,
                palette,
                &self.config,
                &mut self.modals.markdown_help_open,
                actions,
            );
        }
        if self.modals.confirm_close_dirty {
            let s = strings(lang);
            egui::Window::new(s.confirm_close_dirty_title)
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label(s.confirm_close_dirty_body);
                    ui.horizontal(|ui| {
                        if ui.button(s.confirm_close_dirty_cancel).clicked() {
                            self.modals.confirm_close_dirty = false;
                        }
                        if ui.button(s.confirm_close_dirty_exit).clicked() {
                            self.modals.confirm_close_dirty = false;
                            self.modals.force_close_confirmed = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                    });
                });
        }

        // 5. Command Palette Modal & Tab Switcher
        let palette_data = crate::ui::command_palette::PaletteData {
            hits: &self.cmd_palette.hits,
            all_tags: &self.vault.tag_counts,
            notes: &self.vault.notes,
            current_note_title: &self.note.current_doc.frontmatter.title,
            current_note_body: &self.note.current_doc.body,
            current_headings: &self.note.cached_headings,
            vault_dir: &self.config.vault_dir,
        };
        let pal = render_command_palette(
            ctx,
            palette,
            lang,
            &mut self.cmd_palette.open,
            &mut self.cmd_palette.query,
            &mut self.cmd_palette.selected,
            &palette_data,
            &mut self.vault.embedded_notes_cache,
        );
        if pal.query_changed {
            self.refresh_palette_hits();
        }
        actions.extend(pal.actions);
        if matches!(
            pal.outcome,
            PaletteOutcome::Cancelled | PaletteOutcome::Executed
        ) {
            self.finish_palette_close(ctx, pal.outcome);
        }
        let ctrl_tab_action = self.nav.ctrl_tab.as_ref().and_then(|ctrl_tab| {
            crate::ui::tab_switcher::render_tab_switcher(
                ctx,
                palette,
                self.config.language,
                ctrl_tab,
            )
        });
        if let Some(crate::ui::tab_switcher::TabSwitcherAction::Commit(idx)) = ctrl_tab_action {
            self.ctrl_tab_commit_selected(ctx, Some(idx));
        }

        // 6. Action Dialogs (Create Modal, Subfolder, Rename & Delete)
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
                palette,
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
            palette,
            lang,
            &mut self.modals.create_subfolder_parent,
            &mut self.modals.create_subfolder_draft,
        ) {
            let _write_guard = self.watcher.scoped_write();
            match create_vault_folder(&self.config.vault_dir, &parent, &name) {
                Ok(rel) => {
                    self.expand_parents(&format!("{rel}/_"));
                    self.on_local_commit(crate::app::LocalCommit::caches(
                        crate::app::DirtyCaches::ALL,
                    ));
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
        }

        if let Some((old_path, new_title)) = render_rename_modal(
            ctx,
            palette,
            lang,
            &mut self.modals.rename_target,
            &mut self.modals.rename_draft,
        ) {
            self.perform_rename(&old_path, &new_title);
        }

        if let Some(del_path) =
            render_delete_modal(ctx, palette, lang, &mut self.modals.delete_target)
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
            palette,
            lang,
            &self.config.vault_dir,
            &mut self.image_cache,
            &mut self.modals.lightbox_image,
        );

        // 6c. Quick Capture Scratchpad (standalone always-on-top viewport)
        let sp_hotkey = self.tray.hotkey_label();
        if let Some(sp_action) =
            render_scratchpad_viewport(ctx, palette, lang, &mut self.scratchpad, sp_hotkey)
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
                available_boards,
                embedded_notes: &floating_notes,
            };
            if let Some(action) = crate::ui::floating_note::render_floating_note(
                ctx,
                palette,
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
            palette,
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
                palette,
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
            palette,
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
                                        palette,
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

        // 6e. Interactive [[Wikilink]] Hover Peek Popover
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
                palette,
                lang,
                self.vault.vault_revision,
                &self.vault.notes,
                &self.config.vault_dir,
                &mut self.vault.embedded_notes_cache,
            ));
        }
    }
}
