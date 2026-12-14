use super::KronoApp;
use crate::keybindings::{self, KeyCode, KeyCombo, KeybindingsConfig, ShortcutAction};
use crate::ui::ViewMode;
use eframe::egui;
use std::time::{Duration, Instant};

use crate::ui::CanvasAction;
use crate::ui::CollectionAction;
use crate::ui::NoteAction;
use crate::ui::ShellAction;
use crate::ui::SyncAction;
use crate::ui::VaultAction;

#[derive(Default)]
struct ShortcutContext {
    blocking_modal_open: bool,
    palette_open: bool,
    wants_text: bool,
    editor_text_focused: bool,
    has_editable_note_open: bool,
    canvas_search_active: bool,
    canvas_shortcuts_active: bool,
    canvas_has_selection: bool,
}

fn resolve_global_shortcut(
    kb: &KeybindingsConfig,
    input: &egui::InputState,
    sc: &ShortcutContext,
) -> Option<ShortcutAction> {
    use ShortcutAction::*;
    if sc.blocking_modal_open {
        return None;
    }
    if sc.palette_open {
        return kb
            .combo_for(CommandPalette)
            .matches_input(input)
            .then_some(CommandPalette);
    }
    const PRIORITY: &[ShortcutAction] = &[
        CommandPalette,
        SaveDocument,
        FindInNote,
        ModeEdit,
        ModeSplit,
        ModeRead,
        NextTab,
        PrevTab,
        CloseTab,
        FocusSidebar,
        FocusEditor,
        FocusInspector,
        ToggleGraph,
        SyncNow,
        GlobalReplace,
        DailyNote,
        NavBack,
        NavForward,
        ToggleSidebar,
        ToggleInspector,
        ToggleSplitView,
        NewItem,
        QuickScratchpad,
        OpenSettings,
        ZoomIn,
        ZoomOut,
        ZoomReset,
        ToggleZenMode,
    ];
    PRIORITY.iter().copied().find(|&action| {
        let combo = kb.combo_for(action);
        if (sc.wants_text && !combo.is_safe_when_typing())
            || (!sc.has_editable_note_open
                && matches!(action, FindInNote | ModeEdit | ModeSplit | ModeRead))
            || (sc.canvas_search_active && combo == KeyCombo::new(true, false, false, KeyCode::F))
            || (sc.canvas_shortcuts_active
                && keybindings::is_canvas_reserved_combo(combo, sc.canvas_has_selection))
            || (sc.editor_text_focused && keybindings::is_editor_reserved_combo(combo))
        {
            return false;
        }
        combo.matches_input(input)
    })
}

fn note_eligible(main_note: bool, right_active: bool, right_note: bool) -> bool {
    if right_active {
        right_note
    } else {
        main_note
    }
}

impl KronoApp {
    pub(crate) fn is_any_modal_open(&self) -> bool {
        self.cmd_palette.open || self.has_blocking_modal()
    }

    fn has_blocking_modal(&self) -> bool {
        self.modals.first_run_open
            || self.modals.markdown_help_open
            || self.modals.create_modal.open
            || self.modals.global_replace.open
            || self.modals.tag_rename.open
            || self.modals.rename_target.is_some()
            || self.modals.delete_target.is_some()
            || self.vault_crypto.modal.is_some()
            || self.modals.confirm_close_dirty
            || self.modals.create_subfolder_parent.is_some()
            || self.modals.lightbox_image.is_some()
            || self.active_collection.editing_record_id.is_some()
            || (self.view_mode == ViewMode::Canvas
                && (self.active_canvas.file_picker_open
                    || self.active_canvas.convert_card_modal.is_some()))
            || matches!(&self.split.right, Some(super::split::SplitContent::Collection(c)) if c.editing_record_id.is_some())
            || self.nav.ctrl_tab.is_some()
    }

    pub(super) fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if self.view_mode == ViewMode::Settings && self.settings_ui.recording_shortcut.is_some() {
            return;
        }
        let title_focused = ctx.memory(|m| {
            m.has_focus(egui::Id::unique("krono_doc_title_input"))
                || m.has_focus(egui::Id::unique(("krono_doc_title_input", "right")))
        });
        let wants_text = ctx.egui_wants_keyboard_input();
        let in_note_find_open = crate::ui::editor_view::is_any_in_note_find_open(ctx);
        let kb = &self.config.keybindings;
        let composing = keybindings::is_ime_composing_ctx(ctx);
        let blocking_modal_open = composing || self.has_blocking_modal();
        let has_editable_note_open = note_eligible(
            self.view_mode == ViewMode::Editor && self.note.selected_path.is_some(),
            self.split.right.is_some() && self.split.active_pane == super::split::SplitPane::Right,
            matches!(self.split.right, Some(super::split::SplitContent::Note(_))),
        );
        let canvas_search_active = self.view_mode == ViewMode::Canvas
            && !self.active_canvas.file_picker_open
            && self.active_canvas.convert_card_modal.is_none();
        let canvas_shortcuts_active = canvas_search_active
            && self.active_canvas.path.is_some()
            && self.active_canvas.editing_node_id.is_none()
            && !wants_text;
        let sc = ShortcutContext {
            blocking_modal_open,
            palette_open: self.cmd_palette.open,
            wants_text,
            has_editable_note_open,
            editor_text_focused: wants_text
                && !title_focused
                && !in_note_find_open
                && has_editable_note_open,
            canvas_search_active,
            canvas_shortcuts_active,
            canvas_has_selection: canvas_shortcuts_active
                && !self.active_canvas.selected_node_ids_vec().is_empty(),
        };
        let resolved = ctx.input(|i| resolve_global_shortcut(kb, i, &sc));
        if let Some(action) = resolved {
            ctx.input_mut(|i| kb.combo_for(action).consume_input(i));
        }
        let canvas_paste_ready = self.view_mode == ViewMode::Canvas
            && self.active_canvas.path.is_some()
            && self.active_canvas.editing_node_id.is_none()
            && !self.active_canvas.search_open
            && !self.active_canvas.file_picker_open
            && !ctx.egui_wants_keyboard_input();
        let mut paste_image_requested = false;
        let mut save_document_requested = false;
        let mut open_find_in_note = false;
        let mut mode_request = None;
        let mut tab_press: Option<isize> = None;
        let mut tab_index: Option<usize> = None;
        let mut close_tab = false;
        let mut focus_zone_req: Option<crate::ui::FocusZone> = None;
        let mut actions = Vec::new();
        ctx.input_mut(|i| {
            if blocking_modal_open {
                return;
            }
            let cmd = i.modifiers.command;
            let ctrl = i.modifiers.ctrl;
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
                    let is_v = keybindings::event_matches_key(*key, *physical_key, egui::Key::V)
                        && !modifiers.alt;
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
                        keybindings::event_matches_key(*key, *physical_key, egui::Key::Insert);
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
            let fires = |action| resolved == Some(action);
            if fires(ShortcutAction::CommandPalette) {
                actions.push(ShellAction::OpenPalette.into());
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
            if fires(ShortcutAction::DailyNote) {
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
            if has_editable_note_open {
                if fires(ShortcutAction::ModeEdit) {
                    mode_request = Some(crate::ui::EditorMode::Edit);
                } else if fires(ShortcutAction::ModeSplit) {
                    mode_request = Some(crate::ui::EditorMode::Split);
                } else if fires(ShortcutAction::ModeRead) {
                    mode_request = Some(crate::ui::EditorMode::Read);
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
            if !sc.palette_open {
                if fires(ShortcutAction::NextTab) {
                    tab_press = Some(1);
                } else if fires(ShortcutAction::PrevTab) {
                    tab_press = Some(-1);
                }
                if fires(ShortcutAction::CloseTab) {
                    close_tab = true;
                }
                if resolved.is_none() {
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
                        if keybindings::pressed_physical_combo(i, true, false, false, k) {
                            keybindings::consume_physical_combo(i, true, false, false, k);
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
            if resolved.is_none()
                && tab_index.is_none()
                && !sc.palette_open
                && !in_note_find_open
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
                    if let egui::Event::Key {
                        key,
                        pressed,
                        modifiers,
                        ..
                    } = &ev
                    {
                        match key {
                            egui::Key::Tab if modifiers.ctrl || modifiers.command => {
                                if *pressed && !composing {
                                    step = Some(if modifiers.shift { -1 } else { 1 });
                                }
                            }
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
        if let Some(mode) = mode_request {
            let action = ShellAction::SetEditorMode(mode).into();
            if self.split.active_pane == super::split::SplitPane::Right
                && self.split.right.is_some()
            {
                self.handle_right_pane_actions(ctx, vec![action]);
            } else {
                actions.push(action);
            }
        }
        if !actions.is_empty() {
            self.handle_actions(ctx, actions);
        }
        if paste_image_requested
            && resolved.is_none()
            && tab_index.is_none()
            && !sc.palette_open
            && !self.cmd_palette.open
            && !blocking_modal_open
            && !title_focused
            && (canvas_paste_ready || has_editable_note_open)
        {
            self.try_paste_image_from_clipboard(ctx, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ShortcutAction::*;

    fn input(combo: KeyCombo) -> egui::InputState {
        let mut i = egui::InputState::default();
        i.events.push(egui::Event::Key {
            key: egui::Key::Q,
            physical_key: Some(combo.key.to_egui()),
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers {
                ctrl: combo.ctrl,
                shift: combo.shift,
                alt: combo.alt,
                ..Default::default()
            },
        });
        i
    }

    #[test]
    fn modal_palette_and_composition_priority() {
        let kb = KeybindingsConfig::default();
        let mut sc = ShortcutContext {
            palette_open: true,
            blocking_modal_open: true,
            ..Default::default()
        };
        for &action in ShortcutAction::ALL {
            assert_eq!(
                resolve_global_shortcut(&kb, &input(kb.combo_for(action)), &sc),
                None
            );
        }
        sc.blocking_modal_open = false;
        for action in [NewItem, SaveDocument, DailyNote, CommandPalette] {
            assert_eq!(
                resolve_global_shortcut(&kb, &input(kb.combo_for(action)), &sc),
                (action == CommandPalette).then_some(action)
            );
        }
        let mut i = input(kb.combo_for(CommandPalette));
        i.events.push(egui::Event::Ime(egui::ImeEvent::Preedit {
            text: "に".into(),
            active_range_chars: None,
        }));
        let ctx = egui::Context::default();
        ctx.input_mut(|state| state.events = i.events.clone());
        assert!(keybindings::is_ime_composing_ctx(&ctx));
        i.events.pop();
        i.events
            .push(egui::Event::Ime(egui::ImeEvent::Commit("日".into())));
        assert_eq!(resolve_global_shortcut(&kb, &i, &sc), Some(CommandPalette));
    }

    #[test]
    fn blocking_modal_covers_canvas_modals_and_right_collection_editor() {
        crate::app::actions::with_action_app(|app, ctx| {
            app.view_mode = ViewMode::Canvas;
            for modal in 0..3 {
                app.active_canvas.file_picker_open = modal == 0;
                app.active_canvas.convert_card_modal = (modal == 1).then(Default::default);
                if modal == 2 {
                    let c = crate::ui::collection_view::CollectionEditorState {
                        editing_record_id: Some("row".into()),
                        ..Default::default()
                    };
                    app.split.right =
                        Some(crate::app::split::SplitContent::Collection(Box::new(c)));
                }
                ctx.input_mut(|i| {
                    i.events = input(app.config.keybindings.combo_for(CommandPalette)).events
                });
                app.handle_shortcuts(ctx);
                assert!(!app.cmd_palette.open);
            }
        });
    }

    #[test]
    fn ctrl_tab_overlay_cycles_on_repeated_ctrl_tab_and_ctrl_shift_tab() {
        crate::app::actions::with_action_app(|app, ctx| {
            app.open_note("b.md");
            app.open_note("right.md");
            app.ctrl_tab_press(ctx, 1);
            let start = app.nav.ctrl_tab.as_ref().unwrap().selected;
            for shift in [false, true] {
                ctx.input_mut(|i| {
                    i.modifiers = egui::Modifiers {
                        ctrl: true,
                        shift,
                        ..Default::default()
                    };
                    i.events = vec![egui::Event::Key {
                        key: egui::Key::Tab,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: i.modifiers,
                    }];
                });
                app.handle_shortcuts(ctx);
                let st = app.nav.ctrl_tab.as_ref().unwrap();
                assert_eq!(
                    st.selected,
                    if shift {
                        start
                    } else {
                        (start + 1) % st.entries.len()
                    }
                );
                assert!(ctx.input(|i| i.events.is_empty()));
            }
        });
    }

    #[test]
    fn mode_shortcut_routes_to_active_right_split_note_not_main() {
        crate::app::actions::with_action_app(|app, ctx| {
            app.open_in_split(crate::ui::NavTarget::Note("right.md".into()));
            app.split.active_pane = crate::app::split::SplitPane::Right;
            let main = app.editor_mode;
            use crate::ui::EditorMode;
            for (action, mode) in [
                (ModeRead, EditorMode::Read),
                (ModeEdit, EditorMode::Edit),
                (ModeSplit, EditorMode::Split),
            ] {
                ctx.input_mut(|i| {
                    i.events = input(app.config.keybindings.combo_for(action)).events
                });
                app.handle_shortcuts(ctx);
                assert!(
                    matches!(&app.split.right, Some(crate::app::split::SplitContent::Note(n)) if n.editor_mode==mode)
                );
                assert!(app.editor_mode == main);
            }
        });
    }

    #[test]
    fn canvas_and_editor_reserve_combos_by_context() {
        let mut kb = KeybindingsConfig::default();
        let mut sc = ShortcutContext {
            canvas_shortcuts_active: true,
            canvas_has_selection: true,
            ..Default::default()
        };
        assert_eq!(
            resolve_global_shortcut(&kb, &input(kb.combo_for(DailyNote)), &sc),
            None
        );
        sc.canvas_has_selection = false;
        assert_eq!(
            resolve_global_shortcut(&kb, &input(kb.combo_for(DailyNote)), &sc),
            Some(DailyNote)
        );
        sc.canvas_has_selection = true;
        kb.set(DailyNote, KeyCombo::new(true, true, false, KeyCode::D));
        assert_eq!(
            resolve_global_shortcut(&kb, &input(kb.combo_for(DailyNote)), &sc),
            Some(DailyNote)
        );
        let sc = ShortcutContext {
            editor_text_focused: true,
            wants_text: true,
            has_editable_note_open: true,
            ..Default::default()
        };
        kb.set(NewItem, KeyCombo::new(true, false, false, KeyCode::B));
        assert_eq!(
            resolve_global_shortcut(&kb, &input(kb.combo_for(NewItem)), &sc),
            None
        );
    }

    #[test]
    fn active_note_and_global_conflicts() {
        let mut kb = KeybindingsConfig::default();
        let i = input(kb.combo_for(FindInNote));
        for (main, right, note, eligible) in [
            (true, false, false, true),
            (false, true, true, true),
            (true, true, false, false),
            (false, false, true, false),
        ] {
            let sc = ShortcutContext {
                has_editable_note_open: note_eligible(main, right, note),
                ..Default::default()
            };
            assert_eq!(
                resolve_global_shortcut(&kb, &i, &sc),
                eligible.then_some(FindInNote)
            );
        }
        kb.set(SaveDocument, kb.combo_for(FindInNote));
        kb.set(NewItem, kb.combo_for(FindInNote));
        let sc = ShortcutContext {
            has_editable_note_open: true,
            ..Default::default()
        };
        assert_eq!(resolve_global_shortcut(&kb, &i, &sc), Some(SaveDocument));
        kb.set(CommandPalette, kb.combo_for(FindInNote));
        assert_eq!(resolve_global_shortcut(&kb, &i, &sc), Some(CommandPalette));
    }
}
