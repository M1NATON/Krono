use super::KronoApp;
use crate::keybindings::{KeyCode, ShortcutAction};
use crate::ui::ViewMode;
use eframe::egui;
use std::time::{Duration, Instant};

use crate::ui::CanvasAction;
use crate::ui::CollectionAction;
use crate::ui::NoteAction;
use crate::ui::ShellAction;
use crate::ui::SyncAction;
use crate::ui::VaultAction;

impl KronoApp {
    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.view_mode == ViewMode::Settings && self.settings_ui.recording_shortcut.is_some() {
            return;
        }
        let title_focused = ctx.memory(|m| m.has_focus(egui::Id::unique("krono_doc_title_input")));
        let wants_text = ctx.egui_wants_keyboard_input();
        let in_note_find_open = crate::ui::editor_view::is_any_in_note_find_open(ctx);
        let kb = &self.config.keybindings;
        let canvas_paste_ready = self.view_mode == ViewMode::Canvas
            && self.active_canvas.path.is_some()
            && self.active_canvas.editing_node_id.is_none()
            && !self.active_canvas.search_open
            && !self.active_canvas.file_picker_open
            && !ctx.egui_wants_keyboard_input();
        let mut paste_image_requested = false;
        let mut save_document_requested = false;
        let mut open_find_in_note = false;
        let mut tab_press: Option<isize> = None;
        let mut tab_index: Option<usize> = None;
        let mut close_tab = false;
        let mut focus_zone_req: Option<crate::ui::FocusZone> = None;
        let mut actions = Vec::new();
        ctx.input(|i| {
            let cmd = i.modifiers.command;
            let ctrl = i.modifiers.ctrl;
            let shift = i.modifiers.shift;
            if cmd || ctrl {
                self.input.last_cmd_modifier_at = Some(Instant::now());
            }

            let mut saw_text_paste_this_frame = false;
            for ev in &i.events {
                match ev {
                    egui::Event::Paste(t) if !t.is_empty() => {
                        saw_text_paste_this_frame = true;
                        self.input.saw_text_paste_at = Some(Instant::now());
                        if canvas_paste_ready {
                            paste_image_requested = true;
                        }
                    }
                    egui::Event::PasteImage(_) => {
                        paste_image_requested = true;
                        self.input.saw_press_paste_at = Some(Instant::now());
                    }
                    _ => {}
                }
            }

            // On desktop winit backends, Ctrl+V is intercepted on press for text clipboards:
            // when the clipboard holds an image or file list, egui-winit drops the Press event
            // and only delivers Key::V Release (with `logical_key.or(physical_key)` -> Key::V
            // on both Latin and Cyrillic keyboard layouts).
            for ev in &i.events {
                if let egui::Event::Key {
                    key,
                    physical_key,
                    pressed,
                    modifiers,
                    ..
                } = ev
                {
                    let is_v = *key == egui::Key::V || *physical_key == Some(egui::Key::V);
                    if is_v {
                        let cmd_held = modifiers.command || modifiers.ctrl || cmd || ctrl;
                        if *pressed {
                            if cmd_held && !modifiers.shift {
                                self.input.v_key_pressed_unmodified = false;
                                if !saw_text_paste_this_frame {
                                    paste_image_requested = true;
                                    self.input.saw_press_paste_at = Some(Instant::now());
                                }
                            } else {
                                self.input.v_key_pressed_unmodified = true;
                            }
                        } else if self.input.v_key_pressed_unmodified {
                            self.input.v_key_pressed_unmodified = false;
                        } else {
                            let recent_cmd = cmd_held
                                || self
                                    .input
                                    .last_cmd_modifier_at
                                    .is_some_and(|t| t.elapsed() < Duration::from_millis(700));
                            let recent_text = saw_text_paste_this_frame
                                || self
                                    .input
                                    .saw_text_paste_at
                                    .is_some_and(|t| t.elapsed() < Duration::from_millis(350));
                            let already_pressed = self
                                .input
                                .saw_press_paste_at
                                .is_some_and(|t| t.elapsed() < Duration::from_millis(450));
                            if recent_cmd && !modifiers.shift && !recent_text && !already_pressed {
                                paste_image_requested = true;
                            }
                        }
                    }

                    let is_insert =
                        *key == egui::Key::Insert || *physical_key == Some(egui::Key::Insert);
                    if is_insert {
                        if *pressed {
                            if modifiers.shift && !(modifiers.command || modifiers.ctrl) {
                                self.input.insert_key_pressed_unmodified = false;
                                if !saw_text_paste_this_frame {
                                    paste_image_requested = true;
                                    self.input.saw_press_paste_at = Some(Instant::now());
                                }
                            } else {
                                self.input.insert_key_pressed_unmodified = true;
                            }
                        } else if self.input.insert_key_pressed_unmodified {
                            self.input.insert_key_pressed_unmodified = false;
                        } else if modifiers.shift {
                            let recent_text = saw_text_paste_this_frame
                                || self
                                    .input
                                    .saw_text_paste_at
                                    .is_some_and(|t| t.elapsed() < Duration::from_millis(350));
                            let already_pressed = self
                                .input
                                .saw_press_paste_at
                                .is_some_and(|t| t.elapsed() < Duration::from_millis(450));
                            if !recent_text && !already_pressed {
                                paste_image_requested = true;
                            }
                        }
                    }
                }
            }
            let fires = |action: ShortcutAction| -> bool {
                let c = kb.combo_for(action);
                if wants_text && !c.is_safe_when_typing() {
                    return false;
                }
                c.matches_input(i)
            };

            if fires(ShortcutAction::CommandPalette) {
                if self.cmd_palette.open {
                    self.cmd_palette.open = false;
                } else {
                    actions.push(ShellAction::OpenPalette.into());
                }
            }
            if fires(ShortcutAction::SaveDocument) {
                save_document_requested = true;
            }
            if fires(ShortcutAction::ToggleGraph) {
                if self.view_mode == ViewMode::Graph {
                    actions.push(ShellAction::SetViewMode(ViewMode::Editor).into());
                } else {
                    actions.push(ShellAction::SetViewMode(ViewMode::Graph).into());
                }
            }
            if fires(ShortcutAction::SyncNow) {
                actions.push(SyncAction::SyncNow.into());
            }
            if fires(ShortcutAction::GlobalReplace) {
                actions.push(VaultAction::OpenGlobalReplace.into());
            }
            let canvas_duplicating = self.view_mode == ViewMode::Canvas
                && !self.active_canvas.selected_node_ids_vec().is_empty()
                && self.active_canvas.editing_node_id.is_none()
                && !self.active_canvas.file_picker_open;
            if !canvas_duplicating && fires(ShortcutAction::DailyNote) {
                actions.push(NoteAction::OpenTodayNote.into());
            }
            if fires(ShortcutAction::NavBack) {
                actions.push(ShellAction::NavBack.into());
            }
            if fires(ShortcutAction::NavForward) {
                actions.push(ShellAction::NavForward.into());
            }
            if fires(ShortcutAction::ToggleSidebar) {
                actions.push(ShellAction::ToggleSidebar.into());
            }
            if fires(ShortcutAction::ToggleInspector) {
                actions.push(ShellAction::ToggleInspector.into());
            }
            if fires(ShortcutAction::ToggleSplitView) {
                actions.push(ShellAction::ToggleSplitRight.into());
            }
            if self.view_mode == ViewMode::Editor && self.note.selected_path.is_some() {
                if fires(ShortcutAction::ModeEdit) {
                    actions.push(ShellAction::SetEditorMode(crate::ui::EditorMode::Edit).into());
                } else if fires(ShortcutAction::ModeSplit) {
                    actions.push(ShellAction::SetEditorMode(crate::ui::EditorMode::Split).into());
                } else if fires(ShortcutAction::ModeRead) {
                    actions.push(ShellAction::SetEditorMode(crate::ui::EditorMode::Read).into());
                } else if fires(ShortcutAction::FindInNote) {
                    open_find_in_note = true;
                }
            }
            if fires(ShortcutAction::NewItem) {
                actions.push(ShellAction::OpenCreateModal(None).into());
            }
            if fires(ShortcutAction::QuickScratchpad) {
                actions.push(ShellAction::OpenScratchpad.into());
            }
            if fires(ShortcutAction::OpenSettings) {
                if self.view_mode == ViewMode::Settings {
                    actions.push(ShellAction::CloseSettings.into());
                } else {
                    actions.push(ShellAction::OpenSettings(self.settings_ui.tab).into());
                }
            }
            if fires(ShortcutAction::ZoomIn) {
                actions.push(ShellAction::AdjustUiZoom(0.10).into());
            }
            if fires(ShortcutAction::ZoomOut) {
                actions.push(ShellAction::AdjustUiZoom(-0.10).into());
            }
            if fires(ShortcutAction::ZoomReset) {
                actions.push(ShellAction::ResetUiZoom.into());
            }
            let modal_open = self.cmd_palette.open
                || self.modals.create_modal.open
                || self.modals.global_replace.open
                || self.modals.tag_rename.open
                || self.modals.rename_target.is_some()
                || self.modals.delete_target.is_some()
                || self.active_collection.editing_record_id.is_some();
            if !modal_open {
                let alt = i.modifiers.alt;
                if fires(ShortcutAction::NextTab) {
                    tab_press = Some(1);
                } else if fires(ShortcutAction::PrevTab) {
                    tab_press = Some(-1);
                }
                if fires(ShortcutAction::CloseTab) {
                    close_tab = true;
                }
                if (cmd || ctrl) && !alt && !shift {
                    let num_keys = [
                        egui::Key::Num1,
                        egui::Key::Num2,
                        egui::Key::Num3,
                        egui::Key::Num4,
                        egui::Key::Num5,
                        egui::Key::Num6,
                        egui::Key::Num7,
                        egui::Key::Num8,
                        egui::Key::Num9,
                    ];
                    for (idx, k) in num_keys.into_iter().enumerate() {
                        if i.key_pressed(k) {
                            tab_index = Some(idx);
                            break;
                        }
                    }
                }
                if fires(ShortcutAction::FocusSidebar) {
                    focus_zone_req = Some(crate::ui::FocusZone::Sidebar);
                } else if fires(ShortcutAction::FocusEditor) {
                    focus_zone_req = Some(crate::ui::FocusZone::Editor);
                } else if fires(ShortcutAction::FocusInspector) {
                    focus_zone_req = Some(crate::ui::FocusZone::Inspector);
                }
            }
            if fires(ShortcutAction::ToggleZenMode) {
                actions.push(ShellAction::ToggleZenMode.into());
            }
            if !self.cmd_palette.open
                && !self.modals.create_modal.open
                && !self.modals.global_replace.open
                && !self.modals.tag_rename.open
                && self.modals.rename_target.is_none()
                && self.modals.delete_target.is_none()
                && self.vault_crypto.modal.is_none()
                && self.modals.create_subfolder_parent.is_none()
                && !in_note_find_open
                && self.nav.ctrl_tab.is_none()
                && i.key_pressed(egui::Key::Escape)
            {
                if self.zen_mode {
                    self.zen_mode = false;
                } else if self.responsive.drawer_sidebar_open
                    || self.responsive.drawer_inspector_open
                {
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                } else if self.view_mode == ViewMode::Settings {
                    actions.push(ShellAction::CloseSettings.into());
                }
            }
        });
        if open_find_in_note {
            let pane_salt = if self.split.right.is_some()
                && self.split.active_pane == super::split::SplitPane::Right
            {
                "right"
            } else {
                ""
            };
            let find_id = crate::ui::editor_view::in_note_find_id(pane_salt);
            let mut st = ctx
                .data(|d| d.get_temp::<crate::ui::editor_view::InNoteFindState>(find_id))
                .unwrap_or_default();
            if !st.open {
                let ed_id = crate::ui::editor_view::editor_pane_id(pane_salt);
                let (cursor, range) = crate::ui::editor_view::snapshot_editor_selection(ctx, ed_id);
                st.saved_cursor = cursor;
                st.saved_range = range;
                st.navigated = false;
            }
            st.open = true;
            ctx.data_mut(|d| {
                d.insert_temp(find_id, st);
                d.remove::<u64>(find_id.with("focus_gate"));
            });
        }
        if let Some(delta) = tab_press {
            let tab_key = self
                .config
                .keybindings
                .combo_for(ShortcutAction::NextTab)
                .key
                == KeyCode::Tab
                || self
                    .config
                    .keybindings
                    .combo_for(ShortcutAction::PrevTab)
                    .key
                    == KeyCode::Tab;
            if tab_key {
                ctx.input_mut(|i| {
                    i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab);
                    i.consume_key(
                        egui::Modifiers::CTRL | egui::Modifiers::SHIFT,
                        egui::Key::Tab,
                    );
                });
                self.ctrl_tab_press(ctx, delta);
            } else {
                self.switch_tab_relative(delta);
            }
        }
        if self.nav.ctrl_tab.is_some() {
            // The overlay owns the keyboard while it is open: these keys are swallowed whatever
            // modifiers are held, so the editor below cannot move its cursor.
            let mut step: Option<isize> = None;
            let mut commit_now = false;
            let mut cancel_now = false;
            ctx.input_mut(|i| {
                let mut kept = Vec::with_capacity(i.events.len());
                for ev in i.events.drain(..) {
                    let mut swallow = true;
                    if let egui::Event::Key { key, pressed, .. } = &ev {
                        match key {
                            egui::Key::ArrowDown => {
                                if *pressed {
                                    step = Some(1);
                                }
                            }
                            egui::Key::ArrowUp => {
                                if *pressed {
                                    step = Some(-1);
                                }
                            }
                            egui::Key::Enter => commit_now = *pressed,
                            egui::Key::Escape => cancel_now = *pressed,
                            _ => swallow = false,
                        }
                    } else {
                        swallow = false;
                    }
                    if !swallow {
                        kept.push(ev);
                    }
                }
                i.events = kept;
            });
            if cancel_now {
                self.ctrl_tab_cancel(ctx);
            } else if commit_now {
                self.ctrl_tab_commit_selected(ctx, None);
            } else if let Some(delta) = step {
                self.ctrl_tab_press(ctx, delta);
            }
            if self.nav.ctrl_tab.is_some()
                && !ctx.input(|i| i.modifiers.ctrl || i.modifiers.command)
            {
                self.ctrl_tab_commit();
            }
        }
        if let Some(idx) = tab_index {
            self.switch_tab_index(idx);
        }
        if close_tab {
            self.close_active_tab();
        }
        if let Some(zone) = focus_zone_req {
            match zone {
                crate::ui::FocusZone::Sidebar => {
                    if !self.config.sidebar_open {
                        self.config.sidebar_open = true;
                    }
                    self.sidebar.kb_nav.focus_zone = crate::ui::FocusZone::Sidebar;
                    ctx.memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                }
                crate::ui::FocusZone::Editor => {
                    self.sidebar.kb_nav.focus_zone = crate::ui::FocusZone::Editor;
                    if self.view_mode == ViewMode::Editor {
                        self.note.focus_body_next = true;
                    }
                }
                crate::ui::FocusZone::Inspector => {
                    if !self.config.inspector_open {
                        self.config.inspector_open = true;
                    }
                    self.sidebar.kb_nav.focus_zone = crate::ui::FocusZone::Inspector;
                    ctx.memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                }
            }
        }
        if save_document_requested {
            if self.split.right.is_some()
                && self.split.active_pane == super::split::SplitPane::Right
            {
                self.save_split_pane();
            } else {
                match self.view_mode {
                    ViewMode::Collection => {
                        actions.push(CollectionAction::SaveCurrentCollection.into())
                    }
                    ViewMode::Canvas => actions.push(CanvasAction::SaveCurrentCanvas.into()),
                    ViewMode::Storyboard => self.save_current_storyboard(),
                    ViewMode::English => {
                        if self.active_english.tab == crate::ui::english::state::EnglishTab::Map {
                            actions.push(CanvasAction::SaveCurrentCanvas.into());
                        } else {
                            self.save_current_english_vocab();
                        }
                    }
                    _ => actions.push(NoteAction::SaveCurrentNote.into()),
                }
            }
        }
        if !actions.is_empty() {
            self.handle_actions(ctx, actions);
        }
        if paste_image_requested
            && !self.cmd_palette.open
            && !self.modals.create_modal.open
            && self.modals.rename_target.is_none()
            && self.modals.delete_target.is_none()
            && !title_focused
            && !self.note.adding_tag
            && (canvas_paste_ready
                || (self.view_mode == ViewMode::Editor && self.note.selected_path.is_some()))
        {
            self.try_paste_image_from_clipboard(ctx, false);
        }
    }
}
