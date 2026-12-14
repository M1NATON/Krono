use super::KronoApp;
use crate::i18n::Lang;
use crate::ui::{
    components::ToastKind, markdown_preview::hash_str, CreateItemKind, NavTarget, SettingsTab,
    ShellAction, UiAction, ViewMode,
};
use eframe::egui;
use krono_core::markdown::{extract_embedded_boards, extract_headings};
use std::time::Instant;

use super::split::SplitContent;
use crate::ui::{
    actions::ActionPane, command_palette::PaletteOutcome, editor_view::editor_pane_id,
    CollectionAction, TaskAction, VaultAction,
};

impl KronoApp {
    /// Remembers the caret/selection before the palette takes focus.
    pub(super) fn capture_palette_restore(&mut self, ctx: &egui::Context) {
        self.cmd_palette.restore = None;
        let Some(focused_id) = ctx.memory(|m| m.focused()) else {
            return;
        };
        let (pane, path) = match &self.split.right {
            Some(SplitContent::Note(sn)) if focused_id == editor_pane_id("right") => {
                (ActionPane::SplitRight, sn.path.clone())
            }
            _ if focused_id == editor_pane_id("") && self.view_mode == ViewMode::Editor => {
                let Some(path) = self.note.selected_path.clone() else {
                    return;
                };
                (ActionPane::Main, path)
            }
            _ => return,
        };
        let (cursor, range) = crate::ui::editor_view::snapshot_editor_selection(ctx, focused_id);
        self.cmd_palette.restore = Some(super::PaletteRestore {
            pane,
            focused_id,
            path,
            cursor,
            range,
        });
    }

    /// Restores the caret only when the palette was dismissed (`Esc`/backdrop) without
    /// switching notes or jumping to a heading.
    pub(super) fn finish_palette_close(&mut self, ctx: &egui::Context, outcome: PaletteOutcome) {
        if outcome == PaletteOutcome::StillOpen {
            return;
        }
        let restore = self.cmd_palette.restore.take();
        if outcome != PaletteOutcome::Cancelled
            || crate::ui::command_palette::peek_heading_jump(ctx).is_some()
        {
            return;
        }
        let Some(restore) = restore else {
            return;
        };
        let current = match restore.pane {
            ActionPane::SplitRight => {
                matches!(&self.split.right, Some(SplitContent::Note(sn)) if sn.path == restore.path)
            }
            ActionPane::Main => {
                self.view_mode == ViewMode::Editor
                    && self.note.selected_path.as_deref() == Some(restore.path.as_str())
            }
        };
        if !current {
            return;
        }
        let ed_id = restore.focused_id;
        if let Some(range) = restore.range {
            ctx.data_mut(|d| d.insert_temp(ed_id.with("pending_restore_range"), range));
        } else if let Some(cursor) = restore.cursor {
            ctx.data_mut(|d| d.insert_temp(ed_id.with("pending_restore_cursor"), cursor));
        }
        ctx.memory_mut(|m| m.request_focus(ed_id));
        ctx.request_repaint();
    }

    pub(super) fn main_action_path(&self, action: &UiAction) -> Option<&str> {
        match action {
            UiAction::Note(_)
            | UiAction::Task(TaskAction::ToggleTask(_))
            | UiAction::Shell(ShellAction::MarkDirty)
            | UiAction::Vault(
                VaultAction::ExternalReloadFromDisk
                | VaultAction::ExternalKeepMine
                | VaultAction::ExternalSaveConflictCopy,
            )
            | UiAction::Collection(CollectionAction::CreateLinkedBoardForCurrentNote) => {
                self.note.selected_path.as_deref()
            }
            UiAction::Collection(_) => self.active_collection.path.as_deref(),
            UiAction::Canvas(_) => self.active_canvas.path.as_deref(),
            UiAction::Storyboard(_) => self.active_storyboard.path.as_deref(),
            _ => None,
        }
    }

    pub(super) fn action_matches_main_document(
        &self,
        target_path: &str,
        action: &UiAction,
    ) -> bool {
        match action {
            UiAction::Note(_)
            | UiAction::Collection(_)
            | UiAction::Canvas(_)
            | UiAction::Storyboard(_) => self.main_action_path(action) == Some(target_path),
            _ if action.is_document_scoped() => self.main_action_path(action) == Some(target_path),
            _ => true,
        }
    }

    pub(super) fn handle_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        for act in actions {
            match act {
                UiAction::Bound { target, action } => match target.pane {
                    ActionPane::SplitRight => self
                        .handle_right_pane_actions(ctx, vec![UiAction::Bound { target, action }]),
                    ActionPane::Main => {
                        if self.action_matches_main_document(&target.path, &action) {
                            self.handle_actions(ctx, vec![*action]);
                        }
                    }
                },
                UiAction::Note(a) => self.handle_note_action(ctx, a),
                UiAction::Task(a) => self.handle_task_action(ctx, a),
                UiAction::Collection(a) => self.handle_collection_action(ctx, a),
                UiAction::Canvas(a) => self.handle_canvas_action(ctx, a),
                UiAction::Storyboard(a) => self.handle_storyboard_action(a),
                UiAction::English(a) => self.handle_english_action(a),
                UiAction::Vault(a) => self.handle_vault_action(ctx, a),
                UiAction::Sync(a) => self.handle_sync_action(ctx, a),
                UiAction::Crypto(a) => self.handle_crypto_action(ctx, a),
                UiAction::Shell(a) => self.handle_shell_action(ctx, a),
            }
        }
    }
}

impl KronoApp {
    pub(super) fn handle_shell_action(&mut self, ctx: &egui::Context, action: ShellAction) {
        match action {
            ShellAction::NavBack => {
                if self.can_nav_back() {
                    self.nav.cursor -= 1;
                    if let Some(tgt) = self.nav.history.get(self.nav.cursor).cloned() {
                        self.navigate_to_target(tgt, false);
                    }
                }
            }
            ShellAction::NavForward => {
                if self.can_nav_forward() {
                    self.nav.cursor += 1;
                    if let Some(tgt) = self.nav.history.get(self.nav.cursor).cloned() {
                        self.navigate_to_target(tgt, false);
                    }
                }
            }
            ShellAction::OpenNavTarget(target) => {
                self.navigate_to_target(target, true);
            }
            ShellAction::CloseRecentTab(target) => {
                self.close_tab_and_update_view(&target);
            }
            ShellAction::SetViewMode(mode) => {
                if self.view_mode != mode {
                    self.input.view_anim_at = Some(Instant::now());
                }
                if mode != ViewMode::Settings {
                    self.previous_view_mode = mode;
                }
                if matches!(
                    mode,
                    ViewMode::Editor | ViewMode::Collection | ViewMode::Canvas
                ) {
                    self.responsive.last_notes_tab_mode = mode;
                }
                self.view_mode = mode;
                self.responsive.drawer_sidebar_open = false;
                self.responsive.drawer_inspector_open = false;
                if matches!(
                    mode,
                    ViewMode::Tasks
                        | ViewMode::Table
                        | ViewMode::Board
                        | ViewMode::Graph
                        | ViewMode::Overview
                ) {
                    self.record_nav(NavTarget::View(mode));
                }
            }
            ShellAction::ReturnToNotesTab => {
                self.save_current_note();
                let was_empty = self.view_mode == ViewMode::Editor
                    && self.note.selected_path.is_none()
                    && self.split.right.is_none();
                self.enter_empty_state();
                if !was_empty {
                    self.input.view_anim_at = Some(Instant::now());
                }
                self.previous_view_mode = ViewMode::Editor;
                self.responsive.last_notes_tab_mode = ViewMode::Editor;
                self.responsive.mobile_showing_list = false;
                self.responsive.drawer_sidebar_open = false;
                self.responsive.drawer_inspector_open = false;
            }
            ShellAction::SetEditorMode(mode) => {
                self.editor_mode = mode;
                self.input.note_anim_at = Some(Instant::now());
            }
            ShellAction::MobileShowNotesList => {
                self.view_mode = ViewMode::Editor;
                self.previous_view_mode = ViewMode::Editor;
                self.responsive.mobile_showing_list = true;
                self.responsive.last_notes_tab_mode = ViewMode::Editor;
                self.responsive.last_notes_showing_list = true;
                self.responsive.drawer_inspector_open = false;
            }
            ShellAction::OpenCreateModal(opt_kind) => {
                self.modals
                    .create_modal
                    .open_with(opt_kind.unwrap_or(CreateItemKind::Note));
                self.responsive.drawer_sidebar_open = false;
                self.responsive.drawer_inspector_open = false;
            }
            ShellAction::CreateFromModal {
                kind,
                title,
                folder,
                preset_id,
            } => {
                self.create_from_modal(kind, &title, &folder, &preset_id);
            }
            ShellAction::ToggleSidebar => {
                if self.responsive.last_layout_class.is_desktop() {
                    self.config.sidebar_open = !self.config.sidebar_open;
                    let _ = self.config.save();
                } else {
                    self.responsive.drawer_sidebar_open = !self.responsive.drawer_sidebar_open;
                    if self.responsive.drawer_sidebar_open {
                        self.responsive.drawer_inspector_open = false;
                    }
                }
            }
            ShellAction::ToggleInspector => {
                if self.responsive.last_layout_class.is_desktop() {
                    self.config.inspector_open = !self.config.inspector_open;
                    let _ = self.config.save();
                } else {
                    self.responsive.drawer_inspector_open = !self.responsive.drawer_inspector_open;
                    if self.responsive.drawer_inspector_open {
                        self.responsive.drawer_sidebar_open = false;
                    }
                }
            }
            ShellAction::ToggleTheme => {
                self.config.toggle_theme_polarity();
                self.set_target_palette(ctx, false);
                let _ = self.config.save();
            }
            ShellAction::ToggleLang => {
                self.config.language = self.config.language.toggle();
                let _ = self.config.save();
                if self.active_collection.path.is_some()
                    && self
                        .active_collection
                        .doc
                        .localize_media_library_in_place(self.config.language == Lang::Ru)
                {
                    self.save_current_collection();
                }
            }
            ShellAction::OpenPalette => {
                if self.cmd_palette.open {
                    self.cmd_palette.open = false;
                    self.finish_palette_close(ctx, PaletteOutcome::Cancelled);
                    return;
                }
                self.capture_palette_restore(ctx);
                self.cmd_palette.open = true;
                self.cmd_palette.query.clear();
                self.cmd_palette.selected = 0;
                self.refresh_palette_hits();
            }
            ShellAction::OpenScratchpad => {
                self.toggle_scratchpad(ctx);
            }
            ShellAction::OpenMarkdownHelp
            | ShellAction::OpenSettings(SettingsTab::MarkdownHelp) => {
                self.modals.markdown_help_open = true;
            }
            ShellAction::OpenSettings(tab) => {
                if self.view_mode != ViewMode::Settings {
                    self.previous_view_mode = self.view_mode;
                    self.input.view_anim_at = Some(Instant::now());
                }
                if self.settings_ui.tab != tab {
                    self.input.settings_tab_anim_at = Some(Instant::now());
                }
                self.view_mode = ViewMode::Settings;
                self.settings_ui.tab = tab;
                self.responsive.drawer_sidebar_open = false;
                self.responsive.drawer_inspector_open = false;
                self.settings_ui.vault_draft = self.config.vault_dir.to_string_lossy().to_string();
                if tab == SettingsTab::Storage {
                    self.refresh_asset_audit();
                }
            }
            ShellAction::CloseSettings => {
                if self.view_mode == ViewMode::Settings {
                    self.input.view_anim_at = Some(Instant::now());
                    self.view_mode = if self.previous_view_mode == ViewMode::Settings {
                        ViewMode::Editor
                    } else {
                        self.previous_view_mode
                    };
                }
            }
            ShellAction::ToastInfo(msg) => {
                self.push_toast(msg, ToastKind::Info);
            }
            ShellAction::MarkDirty => {
                self.note.dirty = true;
                self.note.last_edit_at = Some(Instant::now());
                // Both derivations scan the whole note, so on every keystroke they are only
                // worth running when the markers they look for can actually have changed.
                if self.note.current_doc.body.contains('#') {
                    self.note.cached_headings = extract_headings(&self.note.current_doc.body);
                } else if !self.note.cached_headings.is_empty() {
                    self.note.cached_headings.clear();
                }
                if self.note.current_doc.body.contains("![[") {
                    let refs = extract_embedded_boards(&self.note.current_doc.body);
                    if refs.len() != self.vault.embedded_boards.len() {
                        self.refresh_embedded_boards();
                    }
                } else if !self.vault.embedded_boards.is_empty() {
                    self.refresh_embedded_boards();
                }
            }
            ShellAction::OpenSidebarModule(module) => {
                self.open_sidebar_module(module);
            }
            ShellAction::ToggleSidebarModules => {
                self.config.show_sidebar_modules = !self.config.show_sidebar_modules;
                if self.config.show_sidebar_modules
                    && !self.config.show_module_media_library
                    && !self.config.show_module_english
                {
                    self.config.show_module_media_library = true;
                    self.config.show_module_english = true;
                }
                let _ = self.config.save();
            }
            ShellAction::CopyText(text) => {
                self.note.copied_code_hash = Some(hash_str(&text));
                self.note.copied_code_at = Some(Instant::now());
                ctx.copy_text(text);
            }
            ShellAction::ConfigChanged => {
                self.config.ui_zoom = crate::config::AppConfig::clamp_ui_zoom(self.config.ui_zoom);
                ctx.set_zoom_factor(self.config.ui_zoom);
                if self.applied_custom_titlebar != self.config.custom_titlebar {
                    self.applied_custom_titlebar = self.config.custom_titlebar;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
                        !self.config.custom_titlebar,
                    ));
                }
                self.set_target_palette(ctx, false);
                let _ = self.config.save();
                if self.active_collection.path.is_some()
                    && self
                        .active_collection
                        .doc
                        .localize_media_library_in_place(self.config.language == Lang::Ru)
                {
                    self.save_current_collection();
                }
                if !self.config.show_module_storyboard && self.view_mode == ViewMode::Storyboard {
                    let _ = self.flush_unsaved_documents();
                    self.view_mode = ViewMode::Editor;
                    self.previous_view_mode = ViewMode::Editor;
                }
                if !self.config.show_module_english && self.view_mode == ViewMode::English {
                    let _ = self.flush_unsaved_documents();
                    self.view_mode = ViewMode::Editor;
                    self.previous_view_mode = ViewMode::Editor;
                }
            }
            ShellAction::OpenGraphForNode(path) => {
                self.graph_state.sync_if_needed(
                    &self.vault.notes,
                    &self.vault.collections,
                    &self.vault.all_links,
                    self.vault.vault_revision,
                );
                self.graph_state.focus_node(&path, ctx.viewport_rect());
                if self.view_mode != ViewMode::Graph {
                    self.input.view_anim_at = Some(Instant::now());
                }
                self.view_mode = ViewMode::Graph;
                self.previous_view_mode = ViewMode::Graph;
                self.responsive.drawer_sidebar_open = false;
                self.responsive.drawer_inspector_open = false;
                self.responsive.mobile_showing_list = false;
            }
            ShellAction::OpenImageLightbox(path) => {
                self.modals.lightbox_image = Some(path);
            }
            ShellAction::AddWordToDictionary(word) => {
                if let Err(e) = self
                    .spellchecker
                    .add_user_word(&self.config.vault_dir, &word)
                {
                    self.push_toast(e, ToastKind::Error);
                }
            }
            ShellAction::AdjustUiZoom(delta) => {
                self.config.ui_zoom =
                    crate::config::AppConfig::clamp_ui_zoom(self.config.ui_zoom + delta);
                ctx.set_zoom_factor(self.config.ui_zoom);
                let _ = self.config.save();
                let pct = (self.config.ui_zoom * 100.0).round() as i32;
                let label = if self.config.language == Lang::Ru {
                    format!("Масштаб: {pct}%")
                } else {
                    format!("Zoom: {pct}%")
                };
                self.push_toast(label, ToastKind::Info);
            }
            ShellAction::ResetUiZoom => {
                self.config.ui_zoom = 1.0;
                ctx.set_zoom_factor(1.0);
                let _ = self.config.save();
                let label = if self.config.language == Lang::Ru {
                    "Масштаб: 100%"
                } else {
                    "Zoom: 100%"
                };
                self.push_toast(label, ToastKind::Info);
            }
            ShellAction::ToggleZenMode => {
                self.zen_mode = !self.zen_mode;
                if self.zen_mode {
                    if self.note.selected_path.is_none() {
                        if let Some(first) = self.vault.notes.first().map(|n| n.path.clone()) {
                            self.open_note(&first);
                        }
                    }
                    self.view_mode = ViewMode::Editor;
                }
            }
            ShellAction::TogglePinTab(target) => {
                self.toggle_pin_tab(&target);
            }
            ShellAction::ReorderRecentTab { target, to_index } => {
                self.reorder_recent_tab(&target, to_index);
            }
            ShellAction::OpenInSplit(target) => {
                self.open_in_split(target);
            }
            ShellAction::ToggleSplitRight => {
                self.toggle_split_right();
            }
            ShellAction::CloseSplit => {
                self.close_split();
            }
        }
    }
}

#[cfg(test)]
pub(super) fn with_action_app(test: impl FnOnce(&mut KronoApp, &egui::Context)) {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "krono_actions_{}_{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    std::fs::create_dir(&dir).unwrap();
    for path in ["a.md", "b.md", "right.md"] {
        std::fs::write(dir.join(path), format!("- [ ] task {path}\n")).unwrap();
    }
    let mut app = KronoApp::new_for_test(dir.clone());
    app.open_note("a.md");
    test(&mut app, &egui::Context::default());
    drop(app);
    let _ = std::fs::remove_dir_all(dir);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::{CanvasAction, NoteAction};

    #[test]
    fn palette_cancel_restores_caret_and_clears_state_while_executed_does_not_restore() {
        with_action_app(|app, ctx| {
            let id = editor_pane_id("");
            for outcome in [
                PaletteOutcome::Executed,
                PaletteOutcome::Closed,
                PaletteOutcome::Cancelled,
            ] {
                ctx.memory_mut(|m| m.request_focus(id));
                app.capture_palette_restore(ctx);
                ctx.memory_mut(|m| m.surrender_focus(id));
                let restore = app.cmd_palette.restore.as_mut().unwrap();
                restore.range = None;
                restore.cursor = Some(3);
                app.finish_palette_close(ctx, PaletteOutcome::StillOpen);
                assert!(app.cmd_palette.restore.is_some());
                app.finish_palette_close(ctx, outcome);
                assert!(app.cmd_palette.restore.is_none());
                let cancelled = outcome == PaletteOutcome::Cancelled;
                assert_eq!(ctx.memory(|m| m.has_focus(id)), cancelled);
                assert_eq!(
                    ctx.data(|d| d.get_temp::<usize>(id.with("pending_restore_cursor"))),
                    cancelled.then_some(3)
                );
            }
        });
    }

    #[test]
    fn palette_cancel_does_not_hijack_focus_when_non_editor_widget_had_focus() {
        with_action_app(|app, ctx| {
            let search = egui::Id::unique("sidebar_search");
            ctx.memory_mut(|m| m.request_focus(search));
            app.capture_palette_restore(ctx);
            assert!(app.cmd_palette.restore.is_none());
            app.finish_palette_close(ctx, PaletteOutcome::Cancelled);
            assert!(ctx.memory(|m| m.has_focus(search)));
        });
    }

    #[test]
    fn palette_toggle_open_action_closes_with_cancel_restore() {
        with_action_app(|app, ctx| {
            app.open_in_split(NavTarget::Note("right.md".into()));
            app.split.active_pane = crate::app::split::SplitPane::Right;
            ctx.memory_mut(|m| m.request_focus(editor_pane_id("right")));
            app.handle_actions(ctx, vec![ShellAction::OpenPalette.into()]);
            assert!(app.cmd_palette.open);
            let restore = app.cmd_palette.restore.as_mut().unwrap();
            assert_eq!(restore.path, "right.md");
            restore.range = Some((1, 4));
            app.handle_actions(ctx, vec![ShellAction::OpenPalette.into()]);
            assert!(!app.cmd_palette.open && app.cmd_palette.restore.is_none());
            let id = editor_pane_id("right");
            assert!(ctx.memory(|m| m.has_focus(id)));
            assert_eq!(
                ctx.data(|d| d.get_temp::<(usize, usize)>(id.with("pending_restore_range"))),
                Some((1, 4))
            );
        });
    }

    #[test]
    fn bound_main_action_executes_when_path_matches_and_drops_when_stale() {
        with_action_app(|app, ctx| {
            let dirty =
                UiAction::from(ShellAction::MarkDirty).bind_to_document(ActionPane::Main, "a.md");
            app.handle_actions(ctx, vec![dirty.clone()]);
            assert!(app.note.dirty);
            app.note.dirty = false;
            app.handle_actions(
                ctx,
                vec![
                    NoteAction::OpenNote("b.md".into()).into(),
                    dirty,
                    UiAction::from(TaskAction::ToggleTask(0))
                        .bind_to_document(ActionPane::Main, "a.md"),
                ],
            );
            assert_eq!(app.note.selected_path.as_deref(), Some("b.md"));
            assert!(!app.note.dirty);
            assert!(app.note.current_doc.body.contains("- [ ] task b.md"));
        });
    }

    #[test]
    fn bound_collection_and_canvas_actions_drop_on_stale_path() {
        with_action_app(|app, ctx| {
            app.active_collection.path = Some("new.board".into());
            app.active_canvas.path = Some("new.canvas".into());
            app.handle_actions(
                ctx,
                vec![
                    UiAction::from(CollectionAction::MarkCollectionDirty)
                        .bind_to_document(ActionPane::Main, "old.board"),
                    UiAction::from(CanvasAction::MarkCanvasDirty)
                        .bind_to_document(ActionPane::Main, "old.canvas"),
                ],
            );
            assert!(!app.active_collection.dirty && !app.active_canvas.dirty);
            let canvas_paste = UiAction::from(CanvasAction::PasteClipboardImage);
            assert!(canvas_paste.is_document_scoped());
            assert!(app.action_matches_main_document("new.canvas", &canvas_paste));
            assert!(!app.action_matches_main_document("a.md", &canvas_paste));
        });
    }
}
