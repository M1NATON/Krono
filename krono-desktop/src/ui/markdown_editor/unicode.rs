use super::selection::raw_state_selection_range;
use super::undo::UndoHistRef;
use eframe::egui;
use eframe::egui::Ui;
use krono_core::smart_text::{
    delete_word_backward, delete_word_forward, next_word_boundary_char, prev_word_boundary_char,
};
use std::time::Instant;

/// Shared Unicode Ctrl+Backspace / Ctrl+Delete / Ctrl+Left/Right / Ctrl+Z / Redo handler
/// for secondary `egui::TextEdit::multiline` inputs (Scratchpad, Canvas, LiveTable, Modals).
/// Returns `(text_mutated, did_undo_redo)`.
pub fn handle_unicode_text_shortcuts(
    ui: &Ui,
    editor_id: egui::Id,
    text: &mut String,
) -> (bool, bool) {
    let had_focus = ui.ctx().memory(|m| m.has_focus(editor_id));
    if !had_focus {
        return (false, false);
    }

    let undo_hist_id = editor_id.with("undo_history");
    let aux_prev_id = editor_id.with("aux_prev");

    let undo_hist = UndoHistRef::get_or_init(ui.ctx(), undo_hist_id);
    let pre_cursor = raw_state_selection_range(ui, editor_id, text).0;
    undo_hist.sync_external(text, pre_cursor);

    let mut undo_dir: i8 = 0;
    let mut word_del_dir: i8 = 0;
    let mut word_nav_dir: i8 = 0;
    let mut word_nav_select = false;

    let composing = crate::keybindings::is_ime_composing_ctx(ui.ctx());
    let mut has_edit_event = false;
    {
        ui.input_mut(|i| {
            has_edit_event = i.events.iter().any(|ev| {
                matches!(
                    ev,
                    egui::Event::Text(_)
                        | egui::Event::Key { pressed: true, .. }
                        | egui::Event::Paste(_)
                        | egui::Event::Cut
                        | egui::Event::Ime(_)
                )
            });
            if composing {
                return;
            }
            let mut has_undo = false;
            let mut has_redo = false;
            let mut has_word_back = false;
            let mut has_word_fwd = false;
            let mut has_nav_left = false;
            let mut has_nav_right = false;
            let mut nav_shift = false;

            for (idx, ev) in i.events.iter().enumerate() {
                if let egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    modifiers,
                    ..
                } = ev
                {
                    if crate::keybindings::is_altgr_key_event(&i.events, idx, *modifiers) {
                        continue;
                    }
                    let eff = crate::keybindings::effective_event_key(*key, *physical_key);
                    let cmd = modifiers.ctrl || modifiers.command;
                    if cmd && !modifiers.alt && !modifiers.shift {
                        match eff {
                            egui::Key::Z => has_undo = true,
                            egui::Key::Y => has_redo = true,
                            egui::Key::Backspace => has_word_back = true,
                            egui::Key::Delete => has_word_fwd = true,
                            egui::Key::ArrowLeft => has_nav_left = true,
                            egui::Key::ArrowRight => has_nav_right = true,
                            _ => continue,
                        }
                    } else if cmd && modifiers.shift && !modifiers.alt {
                        match eff {
                            egui::Key::Z => has_redo = true,
                            egui::Key::ArrowLeft => {
                                has_nav_left = true;
                                nav_shift = true;
                            }
                            egui::Key::ArrowRight => {
                                has_nav_right = true;
                                nav_shift = true;
                            }
                            _ => continue,
                        }
                    } else {
                        continue;
                    }
                    break;
                }
            }

            let key_is = |ev: &egui::Event, target: egui::Key| -> bool {
                matches!(
                    ev,
                    egui::Event::Key { key, physical_key, pressed: true, .. }
                        if crate::keybindings::event_matches_key(*key, *physical_key, target)
                )
            };

            if has_undo {
                i.events.retain(|ev| {
                    !key_is(ev, egui::Key::Z)
                        && !matches!(ev, egui::Event::Text(t) if t == "\u{1a}")
                });
                undo_dir = -1;
            } else if has_redo {
                i.events.retain(|ev| {
                    !key_is(ev, egui::Key::Z)
                        && !key_is(ev, egui::Key::Y)
                        && !matches!(ev, egui::Event::Text(t) if t == "\u{19}")
                });
                undo_dir = 1;
            } else if has_word_back {
                i.events.retain(|ev| {
                    !key_is(ev, egui::Key::Backspace)
                        && !matches!(ev, egui::Event::Text(t) if t == "\u{7f}" || t == "\u{8}")
                });
                word_del_dir = -1;
            } else if has_word_fwd {
                i.events.retain(|ev| !key_is(ev, egui::Key::Delete));
                word_del_dir = 1;
            } else if has_nav_left || has_nav_right {
                i.events.retain(|ev| {
                    !key_is(ev, egui::Key::ArrowLeft) && !key_is(ev, egui::Key::ArrowRight)
                });
                word_nav_dir = if has_nav_left { -1 } else { 1 };
                word_nav_select = nav_shift;
            }
        });
    }

    let mut mutated = false;
    let mut did_undo_redo = false;

    if undo_dir != 0 {
        let res = if undo_dir < 0 {
            undo_hist.undo(text, pre_cursor)
        } else {
            undo_hist.redo(text, pre_cursor)
        };
        if let Some((next_text, next_cursor)) = res {
            *text = next_text;
            let clamped = next_cursor.min(text.chars().count());
            let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(clamped),
            )));
            st.store(ui.ctx(), editor_id);
            ui.memory_mut(|m| m.request_focus(editor_id));
            mutated = true;
            did_undo_redo = true;
        }
    } else if word_nav_dir != 0 {
        let total = text.chars().count();
        let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
        let (primary, secondary) = st
            .cursor
            .char_range()
            .map(|r| (r.primary.index.0.min(total), r.secondary.index.0.min(total)))
            .unwrap_or((total, total));
        let next_primary = if word_nav_dir < 0 {
            prev_word_boundary_char(text, primary)
        } else {
            next_word_boundary_char(text, primary)
        };
        let next_range = if word_nav_select {
            egui::text::CCursorRange::two(
                egui::text::CCursor::new(secondary),
                egui::text::CCursor::new(next_primary),
            )
        } else {
            egui::text::CCursorRange::one(egui::text::CCursor::new(next_primary))
        };
        st.cursor.set_char_range(Some(next_range));
        st.store(ui.ctx(), editor_id);
        ui.memory_mut(|m| m.request_focus(editor_id));
    } else if word_del_dir != 0 {
        let (sel_a, sel_b) = raw_state_selection_range(ui, editor_id, text);
        let snap = text.clone();
        let next_c = if word_del_dir < 0 {
            delete_word_backward(text, sel_a, sel_b)
        } else {
            delete_word_forward(text, sel_a, sel_b)
        };
        if let Some(nc) = next_c {
            undo_hist.checkpoint(&snap, sel_a);
            undo_hist.sync_after_mutation(text, nc);
            let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(nc),
            )));
            st.store(ui.ctx(), editor_id);
            ui.memory_mut(|m| m.request_focus(editor_id));
            mutated = true;
        }
    }

    if has_edit_event {
        ui.data_mut(|d| {
            d.insert_temp(aux_prev_id, (text.clone(), pre_cursor));
        });
    }
    (mutated, did_undo_redo)
}

pub fn finish_unicode_text_shortcuts(
    ui: &Ui,
    editor_id: egui::Id,
    text: &str,
    resp_changed: bool,
    did_undo_redo: bool,
) {
    if !resp_changed || did_undo_redo {
        return;
    }
    let undo_hist_id = editor_id.with("undo_history");
    let aux_prev_id = editor_id.with("aux_prev");
    let Some((prev_text, pre_cursor)) = ui.data(|d| d.get_temp::<(String, usize)>(aux_prev_id))
    else {
        return;
    };
    let undo_hist = UndoHistRef::get_or_init(ui.ctx(), undo_hist_id);
    let cur_idx = raw_state_selection_range(ui, editor_id, text).0;
    undo_hist.record_typing(&prev_text, text, pre_cursor, cur_idx, Instant::now());
}
