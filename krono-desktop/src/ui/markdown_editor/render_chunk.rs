use super::caret::paint_smooth_caret;
use super::doc_selection::{doc_selection, set_doc_selection, DocSelection, SegHit};
use super::layout::{editor_palette_hash, fast_text_hash, word_galley_rects};
use super::render::{draw_wavy_underline, DeferredToolbarCmd, InlineFmt};
use super::selection::{
    current_selection_char_range, insert_standalone_block, raw_state_selection_range,
    replace_char_span_in_body, replace_editor_selection,
};
use super::toolbar::{
    apply_smart_cleanup, apply_toolbar_format, next_misspelled_span_index,
    prev_misspelled_span_index, step_popup_selection, toolbar_icon_chip, SpellAltPopupState,
};
use super::undo::{doc_undo_id, set_global_cursor_char, UndoHistRef};
use super::{build_editor_layout_job, swap_selected_lines, ChunkContext};
use crate::config::CustomSlashSnippet;
use crate::i18n::{strings, Lang};
use crate::spellcheck::{extract_spell_spans, SpellChecker, SpellWordSpan};
use crate::ui::components::icon_button;
use crate::ui::icons::Icon;
use crate::ui::markdown_assist::{
    apply_slash_replacement, apply_wikilink_replacement, char_to_byte, detect_assist_trigger,
    filter_slash_commands, filter_wikilink_candidates, handle_auto_list_on_enter, handle_auto_pair,
    render_assist_popup, AssistPopupAction, AssistTrigger,
};
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_bold, font_medium, ThemePalette};
use crate::ui::{CollectionAction, EditorPrefs, NoteAction, SettingsTab, ShellAction, UiAction};
use eframe::egui;
use eframe::egui::{pos2, vec2, CornerRadius, CursorIcon, FontId, Pos2, Rect, Sense, Stroke, Ui};
use krono_core::daily::SimpleDate;
use krono_core::note::NoteMeta;
use krono_core::smart_text::{
    classify_smart_paste, delete_word_backward, delete_word_forward, html_to_clean_markdown,
    next_word_boundary_char, prev_word_boundary_char, CleanupLang, SmartPasteOutcome,
};
use std::collections::HashSet;
use std::time::Instant;

#[allow(clippy::too_many_arguments)]
pub fn render_markdown_editor_chunk_ex(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    today: SimpleDate,
    body: &mut String,
    editor_id: egui::Id,
    prefs: EditorPrefs,
    custom_snippets: &[CustomSlashSnippet],
    all_notes: &[NoteMeta],
    resolved_titles: &HashSet<String>,
    focus_body: bool,
    spellchecker: &mut SpellChecker,
    show_tail: bool,
    desired_rows: usize,
    chunk_ctx: Option<ChunkContext>,
) -> (bool, Option<UiAction>) {
    let s = strings(lang);
    let mut changed = false;
    let mut extra_action: Option<UiAction> = None;

    let doc_editor_id = chunk_ctx.map(|c| c.doc_editor_id).unwrap_or(editor_id);
    let chunk_char_offset = chunk_ctx.map(|c| c.chunk_char_offset).unwrap_or(0);
    let is_chunked = chunk_ctx.is_some_and(|c| c.is_chunked);

    let popup_open_id = editor_id.with("assist_open");
    let popup_sel_id = editor_id.with("assist_sel");
    let dismissed_at_id = editor_id.with("assist_dismissed");
    let prev_body_id = editor_id.with("prev_body");
    let last_sel_id = editor_id.with("last_selection");
    let undo_hist_id = doc_undo_id(doc_editor_id);

    let undo_hist = if is_chunked {
        UndoHistRef::default()
    } else {
        UndoHistRef::get_or_init(ui.ctx(), undo_hist_id)
    };
    let pre_cursor = raw_state_selection_range(ui, editor_id, body).0;
    if !is_chunked {
        undo_hist.sync_external(body, pre_cursor);
    }

    let was_popup_open = ui
        .data(|d| d.get_temp::<bool>(popup_open_id))
        .unwrap_or(false);
    let spell_alt_id = editor_id.with("spell_alt_popup");
    let was_spell_open = ui
        .data(|d| d.get_temp::<SpellAltPopupState>(spell_alt_id))
        .is_some();
    let had_focus = ui.ctx().memory(|m| m.has_focus(editor_id));

    let (mut pop_up, mut pop_down, mut pop_enter, mut pop_tab, mut pop_esc) =
        (false, false, false, false, false);
    let composing = crate::keybindings::is_ime_composing_ctx(ui.ctx());
    if was_popup_open && had_focus && !composing {
        ui.input_mut(|i| {
            pop_up = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
            pop_down = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
            pop_enter = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            pop_tab = i.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
            pop_esc = i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
        });
    }

    let (mut sp_up, mut sp_down, mut sp_enter, mut sp_tab, mut sp_esc, mut sp_digit) =
        (false, false, false, false, false, None::<usize>);
    if was_spell_open && had_focus && !composing {
        ui.input_mut(|i| {
            sp_up = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp);
            sp_down = i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown);
            sp_enter = i.consume_key(egui::Modifiers::NONE, egui::Key::Enter);
            sp_tab = i.consume_key(egui::Modifiers::NONE, egui::Key::Tab);
            sp_esc = i.consume_key(egui::Modifiers::NONE, egui::Key::Escape);
            if i.consume_key(egui::Modifiers::NONE, egui::Key::Num1) {
                sp_digit = Some(0);
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Num2) {
                sp_digit = Some(1);
            } else if i.consume_key(egui::Modifiers::NONE, egui::Key::Num3) {
                sp_digit = Some(2);
            }
        });
    }

    let mut undo_dir: i8 = 0; // -1 = undo, +1 = redo
    let mut word_del_dir: i8 = 0; // -1 = backward (Ctrl+Backspace), +1 = forward (Ctrl+Delete)
    let mut word_nav_dir: i8 = 0; // -1 = Ctrl+Left, +1 = Ctrl+Right
    let mut word_nav_select = false;
    let mut alt_move_dir: i8 = 0; // -1 = Alt+Up, +1 = Alt+Down
    let mut shortcut_fmt: Option<InlineFmt> = None;
    let mut run_smart_cleanup = false;
    let mut run_clean_html_paste = false;
    if had_focus && !composing {
        ui.input_mut(|i| {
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
                            egui::Key::Z if !is_chunked => has_undo = true,
                            egui::Key::Y if !is_chunked => has_redo = true,
                            egui::Key::Backspace => has_word_back = true,
                            egui::Key::Delete => has_word_fwd = true,
                            egui::Key::ArrowLeft => has_nav_left = true,
                            egui::Key::ArrowRight => has_nav_right = true,
                            egui::Key::B => shortcut_fmt = Some(InlineFmt::Bold),
                            egui::Key::I => shortcut_fmt = Some(InlineFmt::Italic),
                            egui::Key::E => shortcut_fmt = Some(InlineFmt::Code),
                            egui::Key::L => shortcut_fmt = Some(InlineFmt::WikiLink),
                            _ => continue,
                        }
                    } else if cmd && modifiers.shift && !modifiers.alt {
                        match eff {
                            egui::Key::Z if !is_chunked => has_redo = true,
                            egui::Key::ArrowLeft => {
                                has_nav_left = true;
                                nav_shift = true;
                            }
                            egui::Key::ArrowRight => {
                                has_nav_right = true;
                                nav_shift = true;
                            }
                            egui::Key::M => run_smart_cleanup = true,
                            egui::Key::V => run_clean_html_paste = true,
                            egui::Key::D => shortcut_fmt = Some(InlineFmt::TodayDate),
                            egui::Key::L => shortcut_fmt = Some(InlineFmt::Task),
                            _ => continue,
                        }
                    } else if modifiers.alt && !cmd && !modifiers.shift {
                        match eff {
                            egui::Key::ArrowUp => alt_move_dir = -1,
                            egui::Key::ArrowDown => alt_move_dir = 1,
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
            } else if alt_move_dir != 0 {
                i.events.retain(|ev| {
                    !key_is(ev, egui::Key::ArrowUp) && !key_is(ev, egui::Key::ArrowDown)
                });
            } else if run_smart_cleanup {
                i.events.retain(|ev| !key_is(ev, egui::Key::M));
            } else if run_clean_html_paste {
                i.events.retain(|ev| !key_is(ev, egui::Key::V));
            } else if let Some(fmt) = shortcut_fmt {
                let target = match fmt {
                    InlineFmt::TodayDate => egui::Key::D,
                    InlineFmt::Bold => egui::Key::B,
                    InlineFmt::Italic => egui::Key::I,
                    InlineFmt::Code => egui::Key::E,
                    InlineFmt::WikiLink => egui::Key::L,
                    InlineFmt::Task => egui::Key::L,
                    _ => egui::Key::B,
                };
                i.events.retain(|ev| !key_is(ev, target));
            }
        });
    }

    let mut did_undo_redo = false;
    if undo_dir != 0 {
        let res = if undo_dir < 0 {
            undo_hist.undo(body, pre_cursor)
        } else {
            undo_hist.redo(body, pre_cursor)
        };
        if let Some((next_text, next_cursor)) = res {
            *body = next_text;
            let clamped = next_cursor.min(body.chars().count());
            let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(clamped),
            )));
            st.store(ui.ctx(), editor_id);
            ui.data_mut(|d| d.remove::<(usize, usize)>(last_sel_id));
            ui.memory_mut(|m| m.request_focus(editor_id));
            changed = true;
            did_undo_redo = true;
        }
    }

    if !did_undo_redo && word_nav_dir != 0 {
        let total = body.chars().count();
        let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
        let (primary, secondary) = st
            .cursor
            .char_range()
            .map(|r| (r.primary.index.0.min(total), r.secondary.index.0.min(total)))
            .unwrap_or((total, total));
        let next_primary = if word_nav_dir < 0 {
            prev_word_boundary_char(body, primary)
        } else {
            next_word_boundary_char(body, primary)
        };
        let next_range = if word_nav_select {
            egui::text::CCursorRange::two(
                egui::text::CCursor::new(secondary),
                egui::text::CCursor::new(next_primary),
            )
        } else {
            ui.data_mut(|d| d.remove::<(usize, usize)>(last_sel_id));
            egui::text::CCursorRange::one(egui::text::CCursor::new(next_primary))
        };
        st.cursor.set_char_range(Some(next_range));
        st.store(ui.ctx(), editor_id);
        ui.memory_mut(|m| m.request_focus(editor_id));
    }

    if !did_undo_redo && word_del_dir != 0 {
        let (sel_a, sel_b) = raw_state_selection_range(ui, editor_id, body);
        let snap = body.clone();
        let next_c = if word_del_dir < 0 {
            delete_word_backward(body, sel_a, sel_b)
        } else {
            delete_word_forward(body, sel_a, sel_b)
        };
        if let Some(nc) = next_c {
            undo_hist.checkpoint(&snap, sel_a);
            undo_hist.sync_after_mutation(body, nc);
            let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(nc),
            )));
            st.store(ui.ctx(), editor_id);
            ui.data_mut(|d| d.remove::<(usize, usize)>(last_sel_id));
            ui.memory_mut(|m| m.request_focus(editor_id));
            changed = true;
        }
    }

    let mut did_swap_lines = false;
    if !did_undo_redo && alt_move_dir != 0 {
        let (sel_a, sel_b) = raw_state_selection_range(ui, editor_id, body);
        if let Some((next_body, new_a, new_b)) =
            swap_selected_lines(body, sel_a, sel_b, alt_move_dir < 0)
        {
            undo_hist.checkpoint(body, sel_a);
            *body = next_body;
            undo_hist.sync_after_mutation(body, new_a);
            let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
            let range = if new_a == new_b {
                egui::text::CCursorRange::one(egui::text::CCursor::new(new_a))
            } else {
                egui::text::CCursorRange::two(
                    egui::text::CCursor::new(new_a),
                    egui::text::CCursor::new(new_b),
                )
            };
            st.cursor.set_char_range(Some(range));
            st.store(ui.ctx(), editor_id);
            if new_a < new_b {
                ui.data_mut(|d| d.insert_temp(last_sel_id, (new_a, new_b)));
            } else {
                ui.data_mut(|d| d.remove::<(usize, usize)>(last_sel_id));
            }
            ui.memory_mut(|m| m.request_focus(editor_id));
            changed = true;
            did_swap_lines = true;
        }
    }

    let cleanup_lang = match lang {
        Lang::Ru => CleanupLang::Ru,
        Lang::En => CleanupLang::En,
    };
    let paste_hint_id = editor_id.with("paste_wikilink_hint");

    if !did_undo_redo && run_clean_html_paste {
        ui.input_mut(|i| {
            i.events.retain(|ev| !matches!(ev, egui::Event::Paste(_)));
        });
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let raw_clip = cb.get().html().ok().or_else(|| cb.get_text().ok());
            if let Some(raw) = raw_clip {
                let md = html_to_clean_markdown(&raw, cleanup_lang);
                if !md.is_empty() {
                    undo_hist.checkpoint(body, pre_cursor);
                    replace_editor_selection(ui, editor_id, body, &md);
                    let nc = raw_state_selection_range(ui, editor_id, body).0;
                    undo_hist.sync_after_mutation(body, nc);
                    changed = true;
                }
            }
        }
    } else if !did_undo_redo && had_focus {
        let pasted_text = ui.input(|i| {
            i.events.iter().find_map(|ev| match ev {
                egui::Event::Paste(t) => Some(t.clone()),
                _ => None,
            })
        });
        if let Some(pasted) = pasted_text {
            let (sel_a, sel_b) = current_selection_char_range(ui, editor_id, body);
            let b_start = char_to_byte(body, sel_a);
            let b_end = char_to_byte(body, sel_b);
            let sel_slice = &body[b_start..b_end];
            let titles: Vec<String> = all_notes.iter().map(|n| n.title.clone()).collect();
            match classify_smart_paste(sel_slice, &pasted, &titles) {
                SmartPasteOutcome::WrapLink(md_link) => {
                    ui.input_mut(|i| {
                        i.events.retain(|ev| !matches!(ev, egui::Event::Paste(_)));
                    });
                    undo_hist.checkpoint(body, sel_a);
                    replace_editor_selection(ui, editor_id, body, &md_link);
                    let nc = raw_state_selection_range(ui, editor_id, body).0;
                    undo_hist.sync_after_mutation(body, nc);
                    changed = true;
                }
                SmartPasteOutcome::SuggestWikilink { note_title } => {
                    let end_after = sel_a + pasted.chars().count();
                    ui.data_mut(|d| {
                        d.insert_temp(paste_hint_id, (sel_a, end_after, note_title));
                    });
                }
                SmartPasteOutcome::Plain => {}
            }
        }
    }

    // Optional formatting toolbar
    let mut pending_fmt: Option<InlineFmt> = shortcut_fmt;
    let mut toolbar_clicked = false;
    let mut request_extract_selection = false;
    if prefs.md_show_toolbar {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 4.0);
            let items: &[(Icon, &str, InlineFmt)] = &[
                (Icon::Heading1, "H1", InlineFmt::Heading1),
                (Icon::Heading2, "H2", InlineFmt::Heading2),
                (Icon::Heading3, "H3", InlineFmt::Heading3),
                (Icon::Bold, "Bold (Ctrl/Cmd+B)", InlineFmt::Bold),
                (Icon::Italic, "Italic (Ctrl/Cmd+I)", InlineFmt::Italic),
                (Icon::Code, "Code (Ctrl/Cmd+E)", InlineFmt::Code),
                (Icon::Task, "Checklist", InlineFmt::Task),
                (Icon::List, "List", InlineFmt::List),
                (Icon::Quote, "Quote", InlineFmt::Quote),
                (Icon::FileCode, "Code Block", InlineFmt::CodeBlock),
                (Icon::Table, "Table", InlineFmt::Table),
            ];
            for &(icon, tip, fmt) in items {
                if toolbar_icon_chip(ui, p, icon, None, tip, false).clicked() {
                    pending_fmt = Some(fmt);
                    toolbar_clicked = true;
                }
            }
            ui.add_space(4.0);
            if toolbar_icon_chip(
                ui,
                p,
                Icon::Link,
                Some(s.md_toolbar_link),
                "[[Wikilink]]",
                true,
            )
            .clicked()
            {
                pending_fmt = Some(InlineFmt::WikiLink);
                toolbar_clicked = true;
            }
            if toolbar_icon_chip(ui, p, Icon::Image, None, s.toolbar_insert_image, false).clicked()
            {
                extra_action = Some(NoteAction::PickImageForEditor.into());
            }
            if toolbar_icon_chip(
                ui,
                p,
                Icon::CalendarDays,
                None,
                s.toolbar_insert_date,
                false,
            )
            .clicked()
            {
                pending_fmt = Some(InlineFmt::TodayDate);
                toolbar_clicked = true;
            }
            if toolbar_icon_chip(ui, p, Icon::Sparkles, None, s.toolbar_smart_cleanup, false)
                .clicked()
            {
                run_smart_cleanup = true;
                toolbar_clicked = true;
            }
            if toolbar_icon_chip(ui, p, Icon::FileOutput, None, s.toolbar_extract_note, false)
                .clicked()
            {
                request_extract_selection = true;
                toolbar_clicked = true;
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if icon_button(ui, p, Icon::CircleHelp, s.md_toolbar_help, false).clicked() {
                    extra_action =
                        Some(ShellAction::OpenSettings(SettingsTab::MarkdownHelp).into());
                }
            });
        });
        ui.add_space(8.0);
    }

    let deferred_cmd_id = doc_editor_id.with("deferred_chunk_toolbar_cmd");
    let active_chunk_idx_id = doc_editor_id.with("last_active_chunk_idx");
    if is_chunked {
        if let Some(cctx) = chunk_ctx {
            if cctx.chunk_idx == 0 && toolbar_clicked {
                let target_chunk = ui
                    .data(|d| d.get_temp::<usize>(active_chunk_idx_id))
                    .unwrap_or(0);
                if target_chunk > 0 && target_chunk < cctx.chunk_count {
                    let cmd = if let Some(fmt) = pending_fmt.take() {
                        Some(DeferredToolbarCmd::Fmt(fmt))
                    } else if run_smart_cleanup {
                        run_smart_cleanup = false;
                        Some(DeferredToolbarCmd::SmartCleanup)
                    } else if request_extract_selection {
                        request_extract_selection = false;
                        Some(DeferredToolbarCmd::ExtractSelection)
                    } else {
                        None
                    };
                    if let Some(cmd) = cmd {
                        ui.data_mut(|d| d.insert_temp(deferred_cmd_id, (target_chunk, cmd)));
                    }
                }
            } else if cctx.chunk_idx > 0 {
                if let Some((target_chunk, cmd)) =
                    ui.data(|d| d.get_temp::<(usize, DeferredToolbarCmd)>(deferred_cmd_id))
                {
                    if target_chunk == cctx.chunk_idx {
                        ui.data_mut(|d| d.remove::<(usize, DeferredToolbarCmd)>(deferred_cmd_id));
                        match cmd {
                            DeferredToolbarCmd::Fmt(fmt) => pending_fmt = Some(fmt),
                            DeferredToolbarCmd::SmartCleanup => run_smart_cleanup = true,
                            DeferredToolbarCmd::ExtractSelection => {
                                request_extract_selection = true
                            }
                        }
                    }
                }
            }
        }
    }

    if !did_undo_redo && run_smart_cleanup {
        let snap = body.clone();
        if apply_smart_cleanup(ui, editor_id, body, cleanup_lang) {
            undo_hist.checkpoint(&snap, pre_cursor);
            let nc = raw_state_selection_range(ui, editor_id, body).0;
            undo_hist.sync_after_mutation(body, nc);
            changed = true;
        }
    }
    if request_extract_selection {
        let (a, b) = current_selection_char_range(ui, editor_id, body);
        if a < b {
            extra_action = Some(
                NoteAction::ExtractSelectionToNote {
                    start_char: chunk_char_offset + a,
                    end_char: chunk_char_offset + b,
                }
                .into(),
            );
        }
    }

    if let Some((h_start, h_end, ref note_title)) =
        ui.data(|d| d.get_temp::<(usize, usize, String)>(paste_hint_id))
    {
        let mut clear_hint = false;
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        egui::RichText::new(format!(
                            "{} [[{note_title}]]?",
                            s.paste_wikilink_prompt
                        ))
                        .font(font_medium(12.0))
                        .color(p.text_secondary),
                    );
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(s.paste_wikilink_apply)
                                    .font(font_medium(11.5))
                                    .color(p.accent_text),
                            )
                            .fill(p.accent_soft)
                            .corner_radius(CornerRadius::same(5)),
                        )
                        .clicked()
                    {
                        let bs = char_to_byte(body, h_start);
                        let be = char_to_byte(body, h_end);
                        if bs < be && be <= body.len() {
                            undo_hist.checkpoint(body, h_start);
                            let link = format!("[[{note_title}]]");
                            body.replace_range(bs..be, &link);
                            let nc = h_start + link.chars().count();
                            undo_hist.sync_after_mutation(body, nc);
                            let mut st =
                                egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
                            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                                egui::text::CCursor::new(nc),
                            )));
                            st.store(ui.ctx(), editor_id);
                            changed = true;
                        }
                        clear_hint = true;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new("×")
                                    .font(font_medium(12.0))
                                    .color(p.text_muted),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        clear_hint = true;
                    }
                });
            });
        ui.add_space(6.0);
        if clear_hint {
            ui.data_mut(|d| d.remove::<(usize, usize, String)>(paste_hint_id));
        }
    }

    let had_toolbar_action =
        !did_undo_redo && (pending_fmt.is_some() || run_smart_cleanup || request_extract_selection);
    if !did_undo_redo {
        if let Some(fmt) = pending_fmt {
            undo_hist.checkpoint(body, pre_cursor);
            apply_toolbar_format(ui, editor_id, body, fmt, lang, today);
            let nc = raw_state_selection_range(ui, editor_id, body).0;
            undo_hist.sync_after_mutation(body, nc);
            changed = true;
        }
    }

    if focus_body {
        let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
        if state.cursor.char_range().is_none() {
            let end_c = body.chars().count();
            state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(end_c),
                )));
            state.store(ui.ctx(), editor_id);
        }
        ui.memory_mut(|m| m.request_focus(editor_id));
    }

    let font_size = prefs.font_size;
    let heading_serif = prefs.heading_serif;
    let palette = *p;
    let pal_hash = editor_palette_hash(&palette);
    let galley_cache_id = editor_id.with("editor_galley_cache");
    let mut layouter = |ui: &Ui, text: &dyn egui::TextBuffer, wrap_width: f32| {
        let s_ref = text.as_str();
        let key = (
            fast_text_hash(s_ref),
            s_ref.len(),
            wrap_width.to_bits(),
            font_size.to_bits(),
            heading_serif,
            pal_hash,
        );
        if let Some((cached_key, cached_galley)) = ui.data(|d| {
            d.get_temp::<(
                (u64, usize, u32, u32, bool, u64),
                std::sync::Arc<egui::Galley>,
            )>(galley_cache_id)
        }) {
            if cached_key == key {
                return cached_galley;
            }
        }
        let job = build_editor_layout_job(s_ref, wrap_width, font_size, heading_serif, &palette);
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        ui.data_mut(|d| d.insert_temp(galley_cache_id, (key, galley.clone())));
        galley
    };

    let prev_body_opt = ui.data(|d| d.get_temp::<std::sync::Arc<String>>(prev_body_id));
    let prev_body_existed = prev_body_opt.is_some();
    let prev_body_arc = prev_body_opt.unwrap_or_else(|| std::sync::Arc::new(body.clone()));
    let prev_body_ref: &str = prev_body_arc.as_str();

    let prev_cursor_vis = ui.visuals().text_cursor.clone();
    ui.visuals_mut().text_cursor.stroke = Stroke::NONE;
    ui.visuals_mut().text_cursor.blink = false;
    // Cross-chunk ArrowUp / ArrowDown navigation on top/bottom visual edge
    if is_chunked && had_focus && !was_popup_open && !was_spell_open {
        if let Some(cctx) = chunk_ctx {
            let (at_top, at_bot) = ui
                .data(|d| d.get_temp::<(bool, bool)>(editor_id.with("chunk_edges")))
                .unwrap_or((false, false));
            let nav_req_id = doc_editor_id.with("chunk_nav_req");
            let chunk_chars = body.chars().count();
            let caret_local = raw_state_selection_range(ui, editor_id, body).1;
            let mut move_dir: i8 = 0;
            let mut extend_dir: i8 = 0;
            ui.input_mut(|i| {
                let no_mods = !i.modifiers.ctrl
                    && !i.modifiers.command
                    && !i.modifiers.alt
                    && !i.modifiers.shift;
                // Shift+Arrow at a chunk edge grows a doc-wide selection instead of stopping
                // dead at the boundary (the next char may be inside an image).
                if !i.modifiers.ctrl && !i.modifiers.command && i.modifiers.shift {
                    if at_top
                        && caret_local == 0
                        && i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowUp)
                    {
                        extend_dir = -1;
                    } else if at_bot
                        && caret_local == chunk_chars
                        && i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowDown)
                    {
                        extend_dir = 1;
                    } else if caret_local == 0
                        && cctx.chunk_idx > 0
                        && i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowLeft)
                    {
                        extend_dir = -1;
                    } else if caret_local == chunk_chars
                        && cctx.chunk_idx + 1 < cctx.chunk_count
                        && i.consume_key(egui::Modifiers::SHIFT, egui::Key::ArrowRight)
                    {
                        extend_dir = 1;
                    }
                }
                if no_mods {
                    if at_top
                        && cctx.chunk_idx > 0
                        && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
                    {
                        move_dir = -1;
                    } else if at_bot
                        && cctx.chunk_idx + 1 < cctx.chunk_count
                        && i.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                    {
                        move_dir = 1;
                    }
                }
            });
            if move_dir < 0 {
                ui.data_mut(|d| d.insert_temp(nav_req_id, (cctx.chunk_idx - 1, true)));
            } else if move_dir > 0 {
                ui.data_mut(|d| d.insert_temp(nav_req_id, (cctx.chunk_idx + 1, false)));
            }
            if extend_dir != 0 {
                let caret_global = chunk_char_offset + caret_local;
                let total = cctx.doc_char_len.max(caret_global);
                let prev = doc_selection(ui.ctx(), doc_editor_id)
                    .unwrap_or(DocSelection::new(caret_global, caret_global));
                let anchor = if prev.is_empty() {
                    caret_global
                } else {
                    prev.anchor
                };
                let new_head =
                    (prev.head as isize + extend_dir as isize).clamp(0, total as isize) as usize;
                set_doc_selection(ui.ctx(), doc_editor_id, DocSelection::new(anchor, new_head));
                let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                    egui::text::CCursor::new(caret_local),
                )));
                st.store(ui.ctx(), editor_id);
                ui.ctx().request_repaint();
            }
        }
    }

    let mut output = egui::TextEdit::multiline(body)
        .id(editor_id)
        .frame(egui::Frame::NONE)
        .desired_width(f32::INFINITY)
        .desired_rows(desired_rows)
        .margin(egui::Margin::symmetric(0, 4))
        .layouter(&mut layouter)
        .show(ui);
    ui.visuals_mut().text_cursor = prev_cursor_vis;

    let scroll_to_caret = ui
        .data(|d| d.get_temp::<bool>(editor_id.with("scroll_to_caret")))
        .unwrap_or(false);
    if scroll_to_caret {
        ui.data_mut(|d| d.remove::<bool>(editor_id.with("scroll_to_caret")));
    }
    if did_undo_redo || did_swap_lines || word_nav_dir != 0 || word_del_dir != 0 || scroll_to_caret
    {
        if let Some(cr) = output.state.cursor.char_range() {
            let caret_rect = output
                .galley
                .pos_from_cursor(cr.primary)
                .translate(output.galley_pos.to_vec2())
                .expand2(vec2(8.0, 24.0));
            ui.scroll_to_rect(caret_rect, None);
        }
    }

    if let Some(jump) = crate::ui::command_palette::peek_heading_jump(ui.ctx()) {
        let target_low = jump.text.trim().to_lowercase();
        let line_matches_heading = |raw_line: &str| -> bool {
            let t = raw_line.trim_start();
            if !t.starts_with('#') {
                return false;
            }
            let stripped = t.trim_start_matches('#').trim();
            !stripped.is_empty() && stripped.to_lowercase() == target_low
        };
        let matched_line = body
            .lines()
            .nth(jump.line)
            .filter(|l| line_matches_heading(l))
            .map(|_| jump.line)
            .or_else(|| {
                body.lines()
                    .enumerate()
                    .find(|(_, l)| line_matches_heading(l))
                    .map(|(idx, _)| idx)
            });

        if let Some(line_idx) = matched_line {
            let ch_off = crate::ui::command_palette::char_offset_of_line(body, line_idx);
            let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(ch_off),
            )));
            st.store(ui.ctx(), editor_id);
            ui.ctx().memory_mut(|m| m.request_focus(editor_id));
            let target_rect = output
                .galley
                .pos_from_cursor(egui::text::CCursor::new(ch_off))
                .translate(output.galley_pos.to_vec2())
                .expand2(vec2(0.0, 24.0));
            ui.scroll_to_rect(target_rect, Some(egui::Align::TOP));
            crate::ui::command_palette::clear_heading_jump(ui.ctx());
        }
    }

    let is_drag_selecting = ui.ctx().is_being_dragged(editor_id);
    let drag_just_stopped = ui.ctx().drag_stopped_id() == Some(editor_id);
    let drag_range_id = editor_id.with("active_drag_ccursor");

    if is_drag_selecting {
        let clip = ui.clip_rect();
        if let Some(pos) = ui.ctx().input(|i| i.pointer.latest_pos()) {
            const EDGE: f32 = 44.0;
            let dt = ui.ctx().input(|i| i.unstable_dt).clamp(0.0005, 0.05);
            if pos.y > clip.bottom() - EDGE {
                let factor = ((pos.y - (clip.bottom() - EDGE)) / EDGE).clamp(0.18, 3.5);
                ui.scroll_with_delta_animation(
                    vec2(0.0, -(factor * 580.0 * dt)),
                    egui::style::ScrollAnimation::none(),
                );
                ui.ctx().request_repaint();
            } else if pos.y < clip.top() + EDGE {
                let factor = (((clip.top() + EDGE) - pos.y) / EDGE).clamp(0.18, 3.5);
                ui.scroll_with_delta_animation(
                    vec2(0.0, factor * 580.0 * dt),
                    egui::style::ScrollAnimation::none(),
                );
                ui.ctx().request_repaint();
            }
        }
        if let Some(cr) = output.state.cursor.char_range() {
            if cr.primary.index != cr.secondary.index {
                ui.data_mut(|d| {
                    d.insert_temp(drag_range_id, (cr.secondary.index, cr.primary.index));
                });
            }
        }
    } else if drag_just_stopped {
        let collapsed = output
            .state
            .cursor
            .char_range()
            .is_none_or(|r| r.primary.index == r.secondary.index);
        if collapsed {
            if let Some((sec, pri)) = ui.data(|d| d.get_temp::<(usize, usize)>(drag_range_id)) {
                if sec != pri {
                    output
                        .state
                        .cursor
                        .set_char_range(Some(egui::text::CCursorRange::two(
                            egui::text::CCursor::new(sec),
                            egui::text::CCursor::new(pri),
                        )));
                    output.state.clone().store(ui.ctx(), editor_id);
                }
            }
        }
        ui.memory_mut(|m| m.request_focus(editor_id));
        ui.data_mut(|d| d.remove::<(usize, usize)>(drag_range_id));
    } else {
        ui.data_mut(|d| d.remove::<(usize, usize)>(drag_range_id));
    }

    if output.response.changed() && !did_undo_redo {
        changed = true;
        ui.data_mut(|d| d.remove::<(usize, usize, String)>(paste_hint_id));
        let mut cur_idx = output
            .state
            .cursor
            .char_range()
            .map(|r| r.primary.index.0)
            .unwrap_or_else(|| body.chars().count());
        if !(was_popup_open && (pop_enter || pop_tab)) {
            let mut next_cursor: Option<usize> = None;
            if prefs.md_auto_lists {
                next_cursor = handle_auto_list_on_enter(prev_body_ref, body, cur_idx);
            }
            if next_cursor.is_none() && prefs.md_auto_pairs {
                next_cursor = handle_auto_pair(prev_body_ref, body, cur_idx);
            }
            if let Some(nc) = next_cursor {
                let cc = egui::text::CCursor::new(nc);
                output
                    .state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(cc)));
                output.state.clone().store(ui.ctx(), editor_id);
                cur_idx = nc;
            }
        }
        undo_hist.record_typing(prev_body_ref, body, pre_cursor, cur_idx, Instant::now());
    }

    paint_smooth_caret(ui, p, editor_id, &output);

    if is_chunked {
        let hits_id = doc_editor_id.with("seg_hits");
        let hit = SegHit::Text {
            char_start: chunk_char_offset,
            char_end: chunk_char_offset + body.chars().count(),
            rect: output.response.rect,
            editor_id,
            galley: output.galley.clone(),
            galley_pos: output.galley_pos,
        };
        ui.data_mut(|d| {
            let mut hits = d.get_temp::<Vec<SegHit>>(hits_id).unwrap_or_default();
            hits.push(hit);
            d.insert_temp(hits_id, hits);
        });
    }

    let (sel_a_ctx, sel_b_ctx) = output
        .state
        .cursor
        .char_range()
        .map(|r| {
            let a = r.primary.index.0;
            let b = r.secondary.index.0;
            if a <= b {
                (a, b)
            } else {
                (b, a)
            }
        })
        .unwrap_or((0, 0));

    if output.response.has_focus() {
        let caret_local = output
            .state
            .cursor
            .char_range()
            .map(|r| r.primary.index.0)
            .unwrap_or(0);
        set_global_cursor_char(ui.ctx(), doc_editor_id, chunk_char_offset + caret_local);
        if is_chunked {
            if let Some(cctx) = chunk_ctx {
                ui.data_mut(|d| d.insert_temp(active_chunk_idx_id, cctx.chunk_idx));
            }
            let line_h = (prefs.font_size * 1.4).max(14.0);
            let total_h = output.galley.size().y.max(line_h);
            let at_edges = output
                .state
                .cursor
                .char_range()
                .map_or((false, false), |cr| {
                    let r = output.galley.pos_from_cursor(cr.primary);
                    (r.min.y <= line_h * 0.6, r.max.y >= total_h - line_h * 0.6)
                });
            ui.data_mut(|d| d.insert_temp(editor_id.with("chunk_edges"), at_edges));
        }
        if sel_a_ctx < sel_b_ctx {
            ui.data_mut(|d| d.insert_temp(last_sel_id, (sel_a_ctx, sel_b_ctx)));
        } else if !ui.ctx().input(|i| i.pointer.any_down()) && !had_toolbar_action {
            ui.data_mut(|d| d.remove::<(usize, usize)>(last_sel_id));
        }
    }

    // Floating Selection Mini-Toolbar (mouse selection only, so keyboard Shift+Arrows stays unobstructed)
    let sel_mouse_id = editor_id.with("sel_from_mouse");
    let mut sel_from_mouse = ui
        .data(|d| d.get_temp::<bool>(sel_mouse_id))
        .unwrap_or(false);
    if is_drag_selecting || output.response.double_clicked() || output.response.triple_clicked() {
        sel_from_mouse = true;
    } else if sel_a_ctx == sel_b_ctx
        || output.response.changed()
        || (output.response.has_focus()
            && ui.ctx().input(|i| {
                i.key_pressed(egui::Key::ArrowLeft)
                    || i.key_pressed(egui::Key::ArrowRight)
                    || i.key_pressed(egui::Key::ArrowUp)
                    || i.key_pressed(egui::Key::ArrowDown)
                    || ((i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::A))
            }))
    {
        sel_from_mouse = false;
    }
    ui.data_mut(|d| d.insert_temp(sel_mouse_id, sel_from_mouse));

    let mini_bar_rect_id = editor_id.with("sel_mini_toolbar_rect");
    let hovering_mini_bar = ui.ctx().pointer_hover_pos().is_some_and(|mp| {
        ui.data(|d| d.get_temp::<Rect>(mini_bar_rect_id))
            .is_some_and(|r| r.expand(8.0).contains(mp))
    });
    let active_sel = if (output.response.has_focus() || hovering_mini_bar)
        && (sel_from_mouse || hovering_mini_bar)
        && !is_drag_selecting
        && !was_popup_open
    {
        if sel_a_ctx < sel_b_ctx {
            Some((sel_a_ctx, sel_b_ctx))
        } else if hovering_mini_bar {
            ui.data(|d| d.get_temp::<(usize, usize)>(last_sel_id))
                .filter(|(a, b)| a < b)
        } else {
            None
        }
    } else {
        None
    };

    if let Some((sel_min, sel_max)) = active_sel {
        let r_start = output
            .galley
            .pos_from_cursor(egui::text::CCursor::new(sel_min))
            .translate(output.galley_pos.to_vec2());
        let r_end = output
            .galley
            .pos_from_cursor(egui::text::CCursor::new(sel_max))
            .translate(output.galley_pos.to_vec2());
        let screen = ui.ctx().viewport_rect();
        let bar_w = 204.0_f32;
        let cx = (r_start.left() + r_end.right()) * 0.5;
        let x = (cx - bar_w * 0.5).clamp(
            screen.left() + 8.0,
            (screen.right() - bar_w - 8.0).max(screen.left() + 8.0),
        );
        let mut y = r_start.top() - 36.0;
        if y < screen.top() + 8.0 {
            y = r_end.bottom() + 6.0;
        }
        let mut clicked_fmt: Option<InlineFmt> = None;
        let area_resp = egui::Area::new(editor_id.with("sel_mini_toolbar"))
            .order(egui::Order::Foreground)
            .fixed_pos(pos2(x, y))
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(8))
                    .shadow(p.shadow_floating)
                    .inner_margin(egui::Margin::symmetric(6, 4))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 3.0;
                            let items: [(InlineFmt, &str, &str); 5] = match lang {
                                Lang::Ru => [
                                    (InlineFmt::Bold, "B", "Жирный (Ctrl+B)"),
                                    (InlineFmt::Italic, "I", "Курсив (Ctrl+I)"),
                                    (InlineFmt::Code, "</>", "Код (Ctrl+E)"),
                                    (InlineFmt::WikiLink, "[[]]", "Ссылка [[…]]"),
                                    (InlineFmt::Task, "[ ]", "Задача"),
                                ],
                                Lang::En => [
                                    (InlineFmt::Bold, "B", "Bold (Ctrl+B)"),
                                    (InlineFmt::Italic, "I", "Italic (Ctrl+I)"),
                                    (InlineFmt::Code, "</>", "Code (Ctrl+E)"),
                                    (InlineFmt::WikiLink, "[[]]", "Wikilink [[…]]"),
                                    (InlineFmt::Task, "[ ]", "Task"),
                                ],
                            };
                            for (fmt, label, tip) in items {
                                let is_mono = matches!(
                                    fmt,
                                    InlineFmt::Code | InlineFmt::WikiLink | InlineFmt::Task
                                );
                                let font = if is_mono {
                                    FontId::monospace(11.5)
                                } else if matches!(fmt, InlineFmt::Bold) {
                                    font_bold(12.5)
                                } else {
                                    font_medium(12.5)
                                };
                                let btn = ui
                                    .add(
                                        egui::Button::new(
                                            egui::RichText::new(label)
                                                .font(font)
                                                .color(p.text_primary),
                                        )
                                        .fill(p.bg_hover)
                                        .corner_radius(CornerRadius::same(5))
                                        .min_size(vec2(32.0, 22.0)),
                                    )
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .on_hover_text(tip);
                                if btn.clicked() {
                                    clicked_fmt = Some(fmt);
                                }
                            }
                        });
                    });
            });
        ui.data_mut(|d| d.insert_temp(mini_bar_rect_id, area_resp.response.rect));
        if let Some(fmt) = clicked_fmt {
            let snap = body.clone();
            ui.data_mut(|d| d.insert_temp(last_sel_id, (sel_min, sel_max)));
            apply_toolbar_format(ui, editor_id, body, fmt, lang, today);
            undo_hist.checkpoint(&snap, sel_min);
            let nc = raw_state_selection_range(ui, editor_id, body).0;
            undo_hist.sync_after_mutation(body, nc);
            changed = true;
        }
    } else {
        ui.data_mut(|d| d.remove::<Rect>(mini_bar_rect_id));
    }

    let caret_char = output.state.cursor.char_range().map(|r| r.primary.index.0);
    let spell_ctx_id = editor_id.with("spell_ctx_word");
    let mut misspelled_rects: Vec<(SpellWordSpan, Vec<Rect>)> = Vec::new();
    let mut all_misspelled: Option<std::sync::Arc<Vec<SpellWordSpan>>> = None;
    let editor_focused_now =
        output.response.has_focus() || ui.ctx().memory(|m| m.has_focus(editor_id));

    if !is_drag_selecting && prefs.spellcheck && spellchecker.is_ready() {
        let spell_clip = ui.clip_rect().intersect(output.response.rect);
        let spell_painter = ui.painter().with_clip_rect(spell_clip);
        let wave_color = p.danger;
        let spell_cache_id = editor_id.with("spell_misspelled_cache");
        let spell_key = (fast_text_hash(body), body.len(), spellchecker.revision());
        let misspelled = if let Some((k, cached)) = ui.data(|d| {
            d.get_temp::<((u64, usize, u64), std::sync::Arc<Vec<SpellWordSpan>>)>(spell_cache_id)
        }) {
            if k == spell_key {
                cached
            } else {
                let list = std::sync::Arc::new(
                    extract_spell_spans(body)
                        .into_iter()
                        .filter(|sp| !spellchecker.is_word_correct(&sp.word))
                        .collect::<Vec<_>>(),
                );
                ui.data_mut(|d| d.insert_temp(spell_cache_id, (spell_key, list.clone())));
                list
            }
        } else {
            let list = std::sync::Arc::new(
                extract_spell_spans(body)
                    .into_iter()
                    .filter(|sp| !spellchecker.is_word_correct(&sp.word))
                    .collect::<Vec<_>>(),
            );
            ui.data_mut(|d| d.insert_temp(spell_cache_id, (spell_key, list.clone())));
            list
        };

        let top_cc = output.galley.cursor_from_pos(vec2(
            0.0,
            (spell_clip.top() - output.galley_pos.y - 24.0).max(0.0),
        ));
        let bot_cc = output.galley.cursor_from_pos(vec2(
            output.galley.size().x,
            (spell_clip.bottom() - output.galley_pos.y + 24.0).max(0.0),
        ));
        let vis_start = top_cc.index.0;
        let vis_end = bot_cc.index.0;

        for sp in misspelled.iter() {
            let in_visible = sp.char_end >= vis_start && sp.char_start <= vis_end;
            let cursor_inside = editor_focused_now
                && caret_char.is_some_and(|c| c >= sp.char_start && c <= sp.char_end);
            if !in_visible && !cursor_inside {
                continue;
            }
            let rects = word_galley_rects(
                &output.galley,
                output.galley_pos,
                sp.char_start,
                sp.char_end,
            );
            if !cursor_inside {
                for r in &rects {
                    draw_wavy_underline(
                        &spell_painter,
                        r.left(),
                        r.right(),
                        r.bottom() - 1.0,
                        wave_color,
                    );
                }
            }
            misspelled_rects.push((sp.clone(), rects));
        }
        all_misspelled = Some(misspelled);
    }

    if let Some((find_matches, active_find_idx, find_scroll_pending)) =
        crate::ui::editor_view::active_in_note_find_matches(ui.ctx(), prefs.pane_salt)
    {
        let find_clip = ui.clip_rect().intersect(output.response.rect);
        let find_painter = ui.painter().with_clip_rect(find_clip);
        let chunk_char_len = body.chars().count();
        let chunk_end = chunk_char_offset + chunk_char_len;
        let top_cc = output.galley.cursor_from_pos(vec2(
            0.0,
            (find_clip.top() - output.galley_pos.y - 24.0).max(0.0),
        ));
        let bot_cc = output.galley.cursor_from_pos(vec2(
            output.galley.size().x,
            (find_clip.bottom() - output.galley_pos.y + 24.0).max(0.0),
        ));
        let vis_start = top_cc.index.0;
        let vis_end = bot_cc.index.0;

        for (m_idx, &(ms, me)) in find_matches.iter().enumerate() {
            if me <= chunk_char_offset || ms >= chunk_end {
                continue;
            }
            let ls = ms.saturating_sub(chunk_char_offset);
            let le = me.saturating_sub(chunk_char_offset).min(chunk_char_len);
            if ls >= le {
                continue;
            }
            let is_active = m_idx == active_find_idx;
            if !is_active && (le < vis_start || ls > vis_end) {
                continue;
            }
            let rects = word_galley_rects(&output.galley, output.galley_pos, ls, le);
            for r in &rects {
                let hl = r.expand2(vec2(1.5, 0.5));
                if is_active {
                    find_painter.rect_filled(
                        hl,
                        CornerRadius::same(3),
                        with_alpha(p.warning, 0.34),
                    );
                    find_painter.rect_stroke(
                        hl,
                        CornerRadius::same(3),
                        Stroke::new(1.2_f32, with_alpha(p.warning, 0.85)),
                        egui::StrokeKind::Inside,
                    );
                } else {
                    find_painter.rect_filled(hl, CornerRadius::same(3), with_alpha(p.accent, 0.22));
                }
            }
            if is_active && find_scroll_pending {
                if let Some(first_r) = rects.first() {
                    ui.scroll_to_rect(first_r.expand2(vec2(16.0, 48.0)), None);
                }
                crate::ui::editor_view::clear_in_note_find_scroll(ui.ctx(), prefs.pane_salt);
            }
        }
    }

    if let Some(dsel) = doc_selection(ui.ctx(), doc_editor_id) {
        let (sel_a, sel_b) = dsel.range();
        let chunk_chars = body.chars().count();
        let chunk_end = chunk_char_offset + chunk_chars;
        if sel_b > chunk_char_offset && sel_a < chunk_end {
            let ls = sel_a.saturating_sub(chunk_char_offset);
            let le = sel_b.saturating_sub(chunk_char_offset).min(chunk_chars);
            if ls < le {
                let sel_clip = ui.clip_rect().intersect(output.response.rect);
                let sel_painter = ui.painter().with_clip_rect(sel_clip);
                for r in word_galley_rects(&output.galley, output.galley_pos, ls, le) {
                    sel_painter.rect_filled(
                        r.expand2(vec2(1.5, 0.5)),
                        CornerRadius::same(3),
                        with_alpha(p.accent, 0.20),
                    );
                }
            }
        }
    }

    if !ui.ctx().input(|i| i.pointer.any_down()) {
        if let Some(hp) = output.response.hover_pos() {
            let cc = output.galley.cursor_from_pos(hp - output.galley_pos);
            if let Some(target) =
                crate::ui::wikilink_peek::wikilink_at_char_index(body, cc.index.into())
            {
                let anchor = output
                    .galley
                    .pos_from_cursor(cc)
                    .translate(output.galley_pos.to_vec2())
                    .expand2(vec2(28.0, 2.0));
                crate::ui::wikilink_peek::report_wikilink_hover(ui.ctx(), &target, anchor);
            }
        }
    }

    if output.response.secondary_clicked() {
        let hit = ui.ctx().pointer_interact_pos().and_then(|mp| {
            misspelled_rects
                .iter()
                .find(|(_, rects)| rects.iter().any(|r| r.expand(2.0).contains(mp)))
                .map(|(sp, _)| {
                    let sugs = spellchecker.suggest(&sp.word, 3);
                    (sp.char_start, sp.char_end, sp.word.clone(), sugs)
                })
        });
        ui.data_mut(|d| {
            if let Some(data) = hit {
                d.insert_temp(spell_ctx_id, data);
            } else {
                d.remove::<(usize, usize, String, Vec<String>)>(spell_ctx_id);
            }
        });
    }

    let quick_fix_next = editor_focused_now
        && ui.ctx().input_mut(|i| {
            let cmd = i.modifiers.ctrl || i.modifiers.command;
            cmd && !i.modifiers.alt
                && !i.modifiers.shift
                && i.consume_key(
                    egui::Modifiers {
                        ctrl: i.modifiers.ctrl,
                        command: i.modifiers.command,
                        ..egui::Modifiers::NONE
                    },
                    egui::Key::Period,
                )
        });
    let quick_fix_prev = editor_focused_now
        && ui.ctx().input_mut(|i| {
            let cmd = i.modifiers.ctrl || i.modifiers.command;
            cmd && !i.modifiers.alt
                && i.modifiers.shift
                && i.consume_key(
                    egui::Modifiers {
                        ctrl: i.modifiers.ctrl,
                        command: i.modifiers.command,
                        shift: true,
                        ..egui::Modifiers::NONE
                    },
                    egui::Key::Period,
                )
        });
    let alt_enter = editor_focused_now
        && ui.ctx().input_mut(|i| {
            i.modifiers.alt
                && !i.modifiers.command
                && i.consume_key(egui::Modifiers::ALT, egui::Key::Enter)
        });

    let spell_screen = ui.ctx().viewport_rect();
    let clamp_spell_pos = |raw: Pos2| -> Pos2 {
        pos2(
            raw.x.clamp(
                spell_screen.left() + 8.0,
                (spell_screen.right() - 232.0).max(spell_screen.left() + 8.0),
            ),
            raw.y.clamp(
                spell_screen.top() + 8.0,
                (spell_screen.bottom() - 148.0).max(spell_screen.top() + 8.0),
            ),
        )
    };

    let open_spell_popup_for =
        |ui: &mut Ui, sp: &SpellWordSpan, spellchecker: &mut SpellChecker, select_word: bool| {
            if select_word {
                let mut st = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                    egui::text::CCursor::new(sp.char_start),
                    egui::text::CCursor::new(sp.char_end),
                )));
                st.store(ui.ctx(), editor_id);
                ui.memory_mut(|m| m.request_focus(editor_id));
            }
            let rects = word_galley_rects(
                &output.galley,
                output.galley_pos,
                sp.char_start,
                sp.char_end,
            );
            if select_word {
                if let Some(r) = rects.first() {
                    ui.scroll_to_rect(r.expand(24.0), None);
                }
            }
            let sugs = spellchecker.suggest(&sp.word, 3);
            let raw_pos = rects
                .first()
                .map(|r| pos2(r.left(), r.bottom() + 4.0))
                .unwrap_or_else(|| output.response.rect.left_top() + vec2(12.0, 24.0));
            let pos = clamp_spell_pos(raw_pos);
            ui.data_mut(|d| {
                d.insert_temp(
                    spell_alt_id,
                    SpellAltPopupState {
                        pos,
                        cs: sp.char_start,
                        ce: sp.char_end,
                        word: sp.word.clone(),
                        sugs,
                        selected: 0,
                    },
                );
            });
        };

    if quick_fix_prev {
        if let Some(ref list) = all_misspelled {
            let cur = caret_char.unwrap_or(0);
            if let Some(idx) = prev_misspelled_span_index(list, cur) {
                open_spell_popup_for(ui, &list[idx], spellchecker, true);
            }
        }
    } else if quick_fix_next || alt_enter {
        let hit = misspelled_rects
            .iter()
            .find(|(sp, _)| {
                (sp.char_start <= sel_b_ctx && sp.char_end >= sel_a_ctx)
                    || caret_char.is_some_and(|c| c >= sp.char_start && c <= sp.char_end)
            })
            .map(|(sp, _)| sp.clone());
        if let Some(sp) = hit {
            open_spell_popup_for(ui, &sp, spellchecker, false);
        } else if quick_fix_next {
            if let Some(ref list) = all_misspelled {
                let cur = caret_char.unwrap_or(0);
                if let Some(idx) = next_misspelled_span_index(list, cur) {
                    open_spell_popup_for(ui, &list[idx], spellchecker, true);
                }
            }
        }
    }

    if let Some(mut st) = ui.data(|d| d.get_temp::<SpellAltPopupState>(spell_alt_id)) {
        let total_rows = st.sugs.len() + 1;
        if sp_up {
            st.selected = step_popup_selection(st.selected, total_rows, -1);
            ui.data_mut(|d| d.insert_temp(spell_alt_id, st.clone()));
        } else if sp_down {
            st.selected = step_popup_selection(st.selected, total_rows, 1);
            ui.data_mut(|d| d.insert_temp(spell_alt_id, st.clone()));
        }

        let mut close_alt = sp_esc || ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        let word_rects = word_galley_rects(&output.galley, output.galley_pos, st.cs, st.ce);
        if let Some(wr) = word_rects.first() {
            let clip = ui.clip_rect();
            if wr.bottom() < clip.top() || wr.top() > clip.bottom() {
                close_alt = true;
            } else {
                st.pos = clamp_spell_pos(pos2(wr.left(), wr.bottom() + 4.0));
            }
        } else {
            st.pos = clamp_spell_pos(st.pos);
        }
        if let Some(digit_idx) = sp_digit {
            if let Some(sug) = st.sugs.get(digit_idx) {
                let snap = body.clone();
                replace_char_span_in_body(ui, editor_id, body, st.cs, st.ce, sug);
                if !is_chunked {
                    undo_hist.checkpoint(&snap, st.cs);
                    let nc = raw_state_selection_range(ui, editor_id, body).0;
                    undo_hist.sync_after_mutation(body, nc);
                }
                changed = true;
                close_alt = true;
            }
        } else if sp_enter || sp_tab {
            if let Some(sug) = st.sugs.get(st.selected) {
                let snap = body.clone();
                replace_char_span_in_body(ui, editor_id, body, st.cs, st.ce, sug);
                if !is_chunked {
                    undo_hist.checkpoint(&snap, st.cs);
                    let nc = raw_state_selection_range(ui, editor_id, body).0;
                    undo_hist.sync_after_mutation(body, nc);
                }
                changed = true;
                close_alt = true;
            } else {
                extra_action = Some(ShellAction::AddWordToDictionary(st.word.clone()).into());
                close_alt = true;
            }
        }

        let area_resp = egui::Area::new(spell_alt_id)
            .order(egui::Order::Foreground)
            .fixed_pos(st.pos)
            .show(ui.ctx(), |ui| {
                egui::Frame::NONE
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(8))
                    .shadow(p.shadow_floating)
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.set_width(210.0);
                        if st.sugs.is_empty() {
                            ui.label(
                                egui::RichText::new(s.spell_no_suggestions)
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                            );
                        } else {
                            for (idx, sug) in st.sugs.iter().enumerate() {
                                let label = format!("{}. {sug}", idx + 1);
                                if crate::ui::components::context_menu_row(
                                    ui,
                                    p,
                                    Icon::Check,
                                    &label,
                                    st.selected == idx,
                                )
                                .clicked()
                                {
                                    let snap = body.clone();
                                    replace_char_span_in_body(
                                        ui, editor_id, body, st.cs, st.ce, sug,
                                    );
                                    if !is_chunked {
                                        undo_hist.checkpoint(&snap, st.cs);
                                        let nc = raw_state_selection_range(ui, editor_id, body).0;
                                        undo_hist.sync_after_mutation(body, nc);
                                    }
                                    changed = true;
                                    close_alt = true;
                                }
                            }
                        }
                        crate::ui::components::hairline_h(ui, p);
                        if crate::ui::components::context_menu_row(
                            ui,
                            p,
                            Icon::Plus,
                            s.spell_add_to_dict,
                            st.selected == st.sugs.len(),
                        )
                        .clicked()
                        {
                            extra_action =
                                Some(ShellAction::AddWordToDictionary(st.word.clone()).into());
                            close_alt = true;
                        }
                    });
            });
        if ui.ctx().input(|i| i.pointer.any_pressed())
            && ui
                .ctx()
                .pointer_interact_pos()
                .is_some_and(|mp| !area_resp.response.rect.contains(mp))
        {
            close_alt = true;
        }
        if close_alt {
            ui.data_mut(|d| {
                d.remove::<SpellAltPopupState>(spell_alt_id);
            });
            ui.memory_mut(|m| m.request_focus(editor_id));
        }
    }

    output.response.context_menu(|ui| {
        if let Some((cs, ce, word, sugs)) =
            ui.data(|d| d.get_temp::<(usize, usize, String, Vec<String>)>(spell_ctx_id))
        {
            if sugs.is_empty() {
                ui.label(
                    egui::RichText::new(s.spell_no_suggestions)
                        .font(font_body(12.0))
                        .color(p.text_muted),
                );
            } else {
                for sug in &sugs {
                    if crate::ui::components::context_menu_row(ui, p, Icon::Check, sug, false)
                        .clicked()
                    {
                        let snap = body.clone();
                        replace_char_span_in_body(ui, editor_id, body, cs, ce, sug);
                        if !is_chunked {
                            undo_hist.checkpoint(&snap, cs);
                            let nc = raw_state_selection_range(ui, editor_id, body).0;
                            undo_hist.sync_after_mutation(body, nc);
                        }
                        changed = true;
                        ui.close();
                    }
                }
            }
            if crate::ui::components::context_menu_row(
                ui,
                p,
                Icon::Plus,
                s.spell_add_to_dict,
                false,
            )
            .clicked()
            {
                extra_action = Some(ShellAction::AddWordToDictionary(word).into());
                ui.close();
            }
            crate::ui::components::hairline_h(ui, p);
        }

        if crate::ui::components::context_menu_row(
            ui,
            p,
            Icon::Sparkles,
            s.toolbar_smart_cleanup,
            false,
        )
        .clicked()
        {
            if apply_smart_cleanup(ui, editor_id, body, cleanup_lang) {
                changed = true;
            }
            ui.close();
        }
        if sel_a_ctx < sel_b_ctx
            && crate::ui::components::context_menu_row(
                ui,
                p,
                Icon::FileOutput,
                s.toolbar_extract_note,
                false,
            )
            .clicked()
        {
            extra_action = Some(
                NoteAction::ExtractSelectionToNote {
                    start_char: chunk_char_offset + sel_a_ctx,
                    end_char: chunk_char_offset + sel_b_ctx,
                }
                .into(),
            );
            ui.close();
        }
    });

    if show_tail {
        // Quiet empty space below the last line: clicking places caret at end of note
        let (tail_rect, tail_resp) =
            ui.allocate_exact_size(vec2(ui.available_width().max(60.0), 110.0), Sense::click());
        let tail_press_inside = ui.ctx().input(|i| {
            i.pointer
                .press_origin()
                .is_some_and(|pos| tail_rect.contains(pos))
        });
        if tail_resp.on_hover_cursor(CursorIcon::Text).clicked()
            && tail_press_inside
            && sel_a_ctx == sel_b_ctx
            && !ui.ctx().input(|i| i.pointer.is_decidedly_dragging())
        {
            let end_c = body.chars().count();
            let cc = egui::text::CCursor::new(end_c);
            output
                .state
                .cursor
                .set_char_range(Some(egui::text::CCursorRange::one(cc)));
            output.state.clone().store(ui.ctx(), editor_id);
            ui.memory_mut(|m| m.request_focus(editor_id));
        }
        let _ = tail_rect;
    }

    if changed || !prev_body_existed {
        ui.data_mut(|d| d.insert_temp(prev_body_id, std::sync::Arc::new(body.clone())));
    }

    // Floating Slash / Wikilink Assist Popup near Caret
    let mut next_popup_open = false;
    let is_focused = output.response.has_focus() || ui.ctx().memory(|m| m.has_focus(editor_id));
    if is_focused && (prefs.md_slash_menu || prefs.md_wikilink_autocomplete) {
        let cursor_char = output
            .state
            .cursor
            .char_range()
            .map(|r| r.primary.index.0)
            .unwrap_or(0);

        if let Some(trigger) = detect_assist_trigger(
            body,
            cursor_char,
            prefs.md_slash_trigger.as_char(),
            prefs.md_slash_menu,
            prefs.md_wikilink_autocomplete,
        ) {
            let trig_start = match &trigger {
                AssistTrigger::Slash { start_char, .. } => *start_char,
                AssistTrigger::WikiLink { start_char, .. } => *start_char,
            };
            let dismissed_at = ui
                .data(|d| d.get_temp::<Option<usize>>(dismissed_at_id))
                .flatten();
            if dismissed_at != Some(trig_start) {
                ui.data_mut(|d| d.insert_temp::<Option<usize>>(dismissed_at_id, None));

                let slash_items = match &trigger {
                    AssistTrigger::Slash { query, .. } => filter_slash_commands(
                        lang,
                        prefs.md_slash_trigger.as_char(),
                        custom_snippets,
                        query,
                    ),
                    AssistTrigger::WikiLink { .. } => Vec::new(),
                };
                let note_items = match &trigger {
                    AssistTrigger::WikiLink { query, .. } => {
                        filter_wikilink_candidates(all_notes, query)
                    }
                    AssistTrigger::Slash { .. } => Vec::new(),
                };

                let has_candidates = !slash_items.is_empty() || !note_items.is_empty();
                if has_candidates {
                    let local_rect = output
                        .galley
                        .pos_from_cursor(egui::text::CCursor::new(cursor_char));
                    let anchor = output.galley_pos
                        + vec2(
                            local_rect.left(),
                            local_rect.bottom().max(local_rect.top() + font_size),
                        );

                    let mut sel_idx = ui.data(|d| d.get_temp::<usize>(popup_sel_id)).unwrap_or(0);
                    let act = render_assist_popup(
                        ui.ctx(),
                        p,
                        lang,
                        anchor,
                        (font_size * 1.6).round(),
                        &trigger,
                        &slash_items,
                        &note_items,
                        &mut sel_idx,
                        pop_enter,
                        pop_tab,
                        pop_esc,
                        pop_up,
                        pop_down,
                    );
                    ui.data_mut(|d| d.insert_temp(popup_sel_id, sel_idx));

                    match act {
                        Some(AssistPopupAction::AcceptSlash(cmd)) => {
                            undo_hist.checkpoint(body, cursor_char);
                            let new_c = if cmd.id == "table" {
                                let sb = char_to_byte(body, trig_start);
                                let eb = char_to_byte(body, cursor_char.max(trig_start));
                                insert_standalone_block(body, sb, eb, &cmd.insert_text)
                            } else {
                                apply_slash_replacement(
                                    body,
                                    trig_start,
                                    cursor_char,
                                    &cmd.insert_text,
                                    cmd.cursor_offset_chars,
                                )
                            };
                            undo_hist.sync_after_mutation(body, new_c);
                            let cc = egui::text::CCursor::new(new_c);
                            output
                                .state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::one(cc)));
                            output.state.clone().store(ui.ctx(), editor_id);
                            ui.memory_mut(|m| m.request_focus(editor_id));
                            changed = true;
                            if cmd.id == "image" {
                                extra_action = Some(NoteAction::PickImageForEditor.into());
                            } else if cmd.id == "kanban" {
                                extra_action =
                                    Some(CollectionAction::CreateLinkedBoardForCurrentNote.into());
                            }
                        }
                        Some(AssistPopupAction::AcceptWikiLink { target_title }) => {
                            undo_hist.checkpoint(body, cursor_char);
                            let has_close = matches!(
                                trigger,
                                AssistTrigger::WikiLink {
                                    has_closing_brackets: true,
                                    ..
                                }
                            );
                            let new_c = apply_wikilink_replacement(
                                body,
                                trig_start,
                                cursor_char,
                                has_close,
                                &target_title,
                            );
                            undo_hist.sync_after_mutation(body, new_c);
                            let cc = egui::text::CCursor::new(new_c);
                            output
                                .state
                                .cursor
                                .set_char_range(Some(egui::text::CCursorRange::one(cc)));
                            output.state.clone().store(ui.ctx(), editor_id);
                            ui.memory_mut(|m| m.request_focus(editor_id));
                            changed = true;
                        }
                        Some(AssistPopupAction::Dismiss) => {
                            ui.data_mut(|d| {
                                d.insert_temp::<Option<usize>>(dismissed_at_id, Some(trig_start))
                            });
                        }
                        None => {
                            next_popup_open = true;
                        }
                    }
                }
            }
        } else {
            ui.data_mut(|d| d.insert_temp::<Option<usize>>(dismissed_at_id, None));
        }
    }

    ui.data_mut(|d| d.insert_temp(popup_open_id, next_popup_open));
    let _ = resolved_titles;
    let _ = is_chunked;
    (changed, extra_action)
}
