use super::caret::{caret_breath_alpha, step_smooth_caret, SmoothCaretState};
use super::render::render_markdown_editor;
use super::swap_selected_lines;
use super::toolbar::{
    next_misspelled_span_index, prev_misspelled_span_index, step_popup_selection,
};
use super::undo::{
    has_doc_undo_history, record_doc_undo_checkpoint, sync_doc_undo_after_mutation,
    sync_doc_undo_external, try_doc_undo_redo, EditorUndoHistory,
};
use crate::i18n::Lang;
use crate::spellcheck::{SpellChecker, SpellWordSpan};
use crate::ui::theme::ThemePalette;
use crate::ui::EditorPrefs;
use eframe::egui;
use eframe::egui::{pos2, vec2, Rect};
use krono_core::daily::SimpleDate;
use krono_core::smart_text::delete_word_backward;
use std::collections::HashSet;
use std::time::{Duration, Instant};

#[test]
fn undo_history_splits_words_and_restores_step_by_step() {
    let mut h = EditorUndoHistory::default();
    let t0 = Instant::now();
    h.sync_external("", 0);

    h.record_typing("", "П", 0, 1, t0);
    h.record_typing("П", "Пр", 1, 2, t0 + Duration::from_millis(50));
    h.record_typing("Пр", "При", 2, 3, t0 + Duration::from_millis(100));
    h.record_typing("При", "При ", 3, 4, t0 + Duration::from_millis(150));
    h.record_typing("При ", "При м", 4, 5, t0 + Duration::from_millis(200));
    h.record_typing("При м", "При ми", 5, 6, t0 + Duration::from_millis(230));
    h.record_typing("При ми", "При мир", 6, 7, t0 + Duration::from_millis(260));

    let (u1, _) = h.undo("При мир", 7).unwrap();
    assert_eq!(u1, "При");
    let (u2, _) = h.undo(&u1, 3).unwrap();
    assert_eq!(u2, "");
    assert!(h.undo(&u2, 0).is_none());
}

#[test]
fn undo_history_checkpoint_reverts_word_delete_and_redoes() {
    let mut h = EditorUndoHistory::default();
    h.sync_external("Привет мир", 10);

    let mut text = "Привет мир".to_string();
    h.checkpoint(&text, 10);
    let nc = delete_word_backward(&mut text, 10, 10).unwrap();
    h.sync_after_mutation(&text, nc);
    assert_eq!(text, "Привет ");

    let (reverted, rc) = h.undo(&text, nc).unwrap();
    assert_eq!(reverted, "Привет мир");
    assert_eq!(rc, 10);

    let (redone, rdc) = h.redo(&reverted, rc).unwrap();
    assert_eq!(redone, "Привет ");
    assert_eq!(rdc, nc);
}

#[test]
fn undo_history_checkpoint_reverts_wrap_link() {
    let mut h = EditorUndoHistory::default();
    h.sync_external("заметка", 7);

    h.checkpoint("заметка", 0);
    let next = "[[заметка]]".to_string();
    h.sync_after_mutation(&next, next.chars().count());

    let (reverted, rc) = h.undo(&next, 11).unwrap();
    assert_eq!(reverted, "заметка");
    assert_eq!(rc, 0);
}

#[test]
fn undo_history_reverts_image_insert_and_delete() {
    let mut h = EditorUndoHistory::default();
    let initial = "Привет\n\nМир".to_string();
    h.sync_external(&initial, 6);

    // Вставка картинки в середину (6-й символ)
    h.checkpoint(&initial, 6);
    let with_img = "Привет\n![img](assets/p.png)\n\nМир".to_string();
    h.sync_after_mutation(&with_img, 27);

    // Откат вставки картинки
    let (u1, c1) = h.undo(&with_img, 27).unwrap();
    assert_eq!(u1, initial);
    assert_eq!(c1, 6);

    // Повтор вставки картинки (Redo)
    let (r1, rc1) = h.redo(&u1, c1).unwrap();
    assert_eq!(r1, with_img);
    assert_eq!(rc1, 27);

    // Удаление картинки и откат удаления
    h.checkpoint(&with_img, 27);
    let deleted = "Привет\n\nМир".to_string();
    h.sync_after_mutation(&deleted, 6);
    let (u2, _) = h.undo(&deleted, 6).unwrap();
    assert_eq!(u2, with_img);
}

#[test]
fn spell_popup_selection_and_next_error_wrap() {
    assert_eq!(step_popup_selection(0, 4, -1), 3);
    assert_eq!(step_popup_selection(3, 4, 1), 0);
    assert_eq!(step_popup_selection(0, 0, 1), 0);

    let spans = vec![
        SpellWordSpan {
            word: "ошипка".into(),
            byte_start: 5,
            byte_end: 17,
            char_start: 5,
            char_end: 11,
        },
        SpellWordSpan {
            word: "словоо".into(),
            byte_start: 26,
            byte_end: 38,
            char_start: 20,
            char_end: 26,
        },
    ];
    assert_eq!(next_misspelled_span_index(&spans, 0), Some(0));
    assert_eq!(next_misspelled_span_index(&spans, 7), Some(1));
    assert_eq!(next_misspelled_span_index(&spans, 25), Some(0));
    assert_eq!(next_misspelled_span_index(&[], 0), None);

    assert_eq!(prev_misspelled_span_index(&spans, 25), Some(0));
    assert_eq!(prev_misspelled_span_index(&spans, 5), Some(1));
    assert_eq!(prev_misspelled_span_index(&[], 0), None);
}

#[test]
fn smooth_caret_glides_and_breathes_without_nan() {
    let mut st = SmoothCaretState::default();
    let start = Rect::from_min_size(pos2(10.0, 20.0), vec2(1.0, 18.0));
    let (r0, a0, m0) = step_smooth_caret(&mut st, start, 1.0, 1.0 / 60.0);
    assert!(!m0);
    assert!((a0 - 1.0).abs() < 1e-5);
    assert!((r0.min.x - 10.0).abs() < 1e-3);

    let next = Rect::from_min_size(pos2(110.0, 20.0), vec2(1.0, 24.0));
    let (r1, a1, m1) = step_smooth_caret(&mut st, next, 1.02, 1.0 / 60.0);
    assert!(m1);
    assert!((a1 - 1.0).abs() < 1e-5);
    assert!(r1.min.x > 10.0 && r1.min.x < 110.0);
    assert!(r1.height() > 18.0 && r1.height() < 24.0);

    let a_idle = caret_breath_alpha(1.0);
    assert!(a_idle.is_finite() && (0.22..=1.0).contains(&a_idle));
}

#[test]
fn swap_selected_lines_moves_single_and_multi_line_blocks_up_and_down() {
    let doc = "Первая\nВторая\nТретья\n";
    // Cursor inside "Вторая" (char offset 9) -> move up
    let (up, ua, ub) = swap_selected_lines(doc, 9, 9, true).unwrap();
    assert_eq!(up, "Вторая\nПервая\nТретья\n");
    assert_eq!((ua, ub), (2, 2));
    // Already at top -> None
    assert!(swap_selected_lines(&up, ua, ub, true).is_none());

    // Move "Первая" + "Вторая" down? Move first line down:
    let (down, da, db) = swap_selected_lines("A\nB\nC", 0, 1, false).unwrap();
    assert_eq!(down, "B\nA\nC");
    assert_eq!((da, db), (2, 3));
    // Already at bottom -> None
    assert!(swap_selected_lines("A\nB", 2, 3, false).is_none());
}

fn test_editor_prefs() -> EditorPrefs {
    EditorPrefs {
        font_size: 14.0,
        heading_serif: false,
        max_width: 720.0,
        show_footer: false,
        md_slash_menu: false,
        md_wikilink_autocomplete: false,
        md_auto_lists: false,
        md_auto_pairs: false,
        spellcheck: false,
        md_show_toolbar: false,
        editor_toolbar_mode: crate::config::EditorToolbarMode::Hidden,
        md_show_minimap: false,
        md_slash_trigger: crate::config::SlashTrigger::Slash,
        zen_mode: false,
        pane_salt: "",
    }
}

#[test]
fn chunked_bubble_preserves_selection_and_modal_blocks_undo() {
    let (ctx, mut body) = chunked_document();
    let id = crate::ui::editor_view::editor_pane_id("");
    let original = body.clone();
    let sel = super::DocSelection::new(1, body.chars().count() - 1);
    super::set_doc_selection(&ctx, id, sel);
    for _ in 0..3 {
        chunk_frame(&ctx, &mut body, vec![]);
    }
    let rect = ctx
        .data(|d| d.get_temp::<Rect>(id.with("doc_floating_bubble_rect")))
        .unwrap();
    let pos = rect.left_center() + vec2(20.0, 0.0);
    let click = |pressed| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    chunk_frame(&ctx, &mut body, vec![egui::Event::PointerMoved(pos)]);
    chunk_frame(&ctx, &mut body, click(true));
    assert_eq!(super::doc_selection(&ctx, id), Some(sel));
    chunk_frame(&ctx, &mut body, click(false));
    let marked = format!(
        "А**{}**я",
        super::selection_text(&original, sel.anchor, sel.head)
    );
    assert_eq!(body, marked);
    assert!(super::doc_selection(&ctx, id).is_none());
    if let Some(fid) = ctx.memory(|m| m.focused()) {
        ctx.memory_mut(|m| m.surrender_focus(fid));
    }
    assert!(ctx.memory(|m| m.focused()).is_none());
    crate::ui::set_frame_modal_open(&ctx, true);
    chunk_frame(&ctx, &mut body, vec![editor_command(egui::Key::Z)]);
    assert_eq!(body, marked);
    crate::ui::set_frame_modal_open(&ctx, false);
    chunk_frame(&ctx, &mut body, vec![editor_command(egui::Key::Z)]);
    assert_eq!(body, original);
}

fn editor_command(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    }
}

fn chunked_document() -> (egui::Context, String) {
    let ctx = egui::Context::default();
    crate::ui::theme::setup_fonts(&ctx);
    let mut body = "Альфа\n\n| A | B |\n| --- | --- |\n| a | b |\n\nЗемля".to_owned();
    chunk_frame(&ctx, &mut body, vec![]);
    (ctx, body)
}

fn chunk_frame(ctx: &egui::Context, body: &mut String, events: Vec<egui::Event>) {
    use crate::ui::{EditorDocState, EditorMode, LayoutClass};
    let p = ThemePalette::for_preset(
        crate::config::ThemePreset::Graphite,
        crate::config::AccentPreset::SteelBlue,
    );
    let path = std::path::Path::new(".");
    let mut spellchecker = SpellChecker::new(path);
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(1100.0, 800.0))),
            events,
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                crate::ui::editor_view::render_editor_view(
                    ui,
                    &p,
                    Lang::En,
                    LayoutClass::Desktop,
                    EditorDocState {
                        selected_path: Some("test.md"),
                        title: &mut "Test".to_owned(),
                        status: &mut None,
                        tags: &mut vec![],
                        pinned: &mut false,
                        extra_lines: &mut vec![],
                        body,
                        modified: 0,
                        external_conflict: false,
                    },
                    &mut String::new(),
                    &mut false,
                    EditorMode::Edit,
                    EditorPrefs {
                        editor_toolbar_mode: crate::config::EditorToolbarMode::FloatingOnSelection,
                        ..test_editor_prefs()
                    },
                    &[],
                    &[],
                    &mut false,
                    &mut false,
                    1.0,
                    &HashSet::new(),
                    None,
                    path,
                    &mut Default::default(),
                    &Default::default(),
                    &[],
                    &Default::default(),
                    &mut spellchecker,
                    SimpleDate::from_ymd(2026, 1, 1).unwrap(),
                );
            });
        },
    );
    output.textures_delta.clear();
}

#[test]
fn chunk_format_and_typing_have_separate_undo_steps() {
    let (ctx, mut body) = chunked_document();
    let original = body.clone();
    let id = crate::ui::editor_view::editor_pane_id("").with(("live_chunk", 0usize));
    let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(1),
        )));
    state.store(&ctx, id);
    ctx.memory_mut(|m| m.request_focus(id));
    chunk_frame(&ctx, &mut body, vec![egui::Event::Text("x".into())]);
    let typed = body.clone();
    assert!(typed.starts_with("Аx"));
    chunk_frame(&ctx, &mut body, vec![editor_command(egui::Key::B)]);
    assert!(body.contains("****"), "{body}");
    chunk_frame(&ctx, &mut body, vec![editor_command(egui::Key::Z)]);
    assert_eq!(body, typed);
    chunk_frame(&ctx, &mut body, vec![editor_command(egui::Key::Z)]);
    assert_eq!(body, original);
}

#[test]
fn floating_bubble_flips_and_clamps() {
    use super::toolbar::compute_floating_bubble_pos;
    let viewport = Rect::from_min_size(pos2(10.0, 20.0), vec2(600.0, 500.0));
    let cursor = |x, y| Rect::from_min_size(pos2(x, y), vec2(0.0, 20.0));
    let place = |a, b| compute_floating_bubble_pos(a, b, vec2(200.0, 34.0), viewport);
    assert_eq!(
        place(cursor(250.0, 200.0), cursor(350.0, 200.0)),
        pos2(200.0, 162.0)
    );
    assert_eq!(
        place(cursor(250.0, 100.0), cursor(450.0, 120.0)),
        pos2(210.0, 148.0)
    );
    assert_eq!(place(cursor(10.0, 30.0), cursor(20.0, 30.0)).x, 22.0);
    assert_eq!(place(cursor(580.0, 30.0), cursor(600.0, 30.0)).x, 398.0);
}

#[test]
fn toolbar_modes_respond_to_selection_and_clicks() {
    use crate::config::EditorToolbarMode::*;
    use crate::ui::{ShellAction, UiAction};
    let ctx = egui::Context::default();
    crate::ui::theme::setup_fonts(&ctx);
    let p = ThemePalette::for_preset(
        crate::config::ThemePreset::Graphite,
        crate::config::AccentPreset::SteelBlue,
    );
    let id = egui::Id::unique("toolbar_modes");
    let mut spellchecker = SpellChecker::new(std::path::Path::new("."));
    let mut body = "Привет мир".to_string();
    let bubble = || ctx.data(|d| d.get_temp::<Rect>(id.with("floating_fmt_bubble").with("rect")));
    let mut frame = |mode, focus, events, body: &mut String| {
        let mut result = (false, None);
        let mut help_pos = egui::Pos2::ZERO;
        let mut height = 0.0;
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(850.0, 500.0))),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    help_pos = ui.max_rect().right_top() + vec2(-14.0, 14.0);
                    result = render_markdown_editor(
                        ui,
                        &p,
                        Lang::En,
                        SimpleDate::from_ymd(2026, 12, 2).unwrap(),
                        body,
                        id,
                        EditorPrefs {
                            md_show_toolbar: true,
                            editor_toolbar_mode: mode,
                            ..test_editor_prefs()
                        },
                        &[],
                        &[],
                        &HashSet::new(),
                        focus,
                        &mut spellchecker,
                    );
                    height = ui.min_rect().height();
                });
            },
        );
        output.textures_delta.clear();
        (height, help_pos, result)
    };
    let click = |pos, pressed| {
        vec![
            egui::Event::PointerMoved(pos),
            egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            },
        ]
    };
    let (top, _, _) = frame(FloatingOnSelection, true, vec![], &mut body);
    assert!(bubble().is_none());
    let mut state = egui::TextEdit::load_state(&ctx, id).unwrap();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(6),
        )));
    state.store(&ctx, id);
    assert_eq!(frame(Hidden, false, vec![], &mut body).0, top);
    assert!(bubble().is_none());
    for _ in 0..2 {
        frame(FloatingOnSelection, false, vec![], &mut body);
    }
    let bold = bubble().unwrap().left_center() + vec2(20.0, 0.0);
    frame(
        FloatingOnSelection,
        false,
        vec![egui::Event::PointerMoved(bold)],
        &mut body,
    );
    frame(FloatingOnSelection, false, click(bold, true), &mut body);
    assert!(
        bubble().is_some(),
        "press lost bubble at {bold:?}, selection {:?}",
        egui::TextEdit::load_state(&ctx, id)
            .unwrap()
            .cursor
            .char_range()
    );
    let (_, _, (changed, _)) = frame(FloatingOnSelection, false, click(bold, false), &mut body);
    assert!(
        changed,
        "click at {bold:?}, bubble {:?}, body {body}",
        bubble()
    );
    assert_eq!(body, "**Привет** мир");
    frame(FloatingOnSelection, false, vec![], &mut body);
    assert!(ctx.memory(|m| m.has_focus(id)));
    let undo = egui::Event::Key {
        key: egui::Key::Z,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::COMMAND,
    };
    frame(FloatingOnSelection, false, vec![undo], &mut body);
    assert_eq!(body, "Привет мир");
    let (static_top, help, _) = frame(QuietStatic, false, vec![], &mut body);
    assert!(static_top > top && bubble().is_none());
    frame(QuietStatic, false, click(help, true), &mut body);
    let (_, _, (_, action)) = frame(QuietStatic, false, click(help, false), &mut body);
    assert!(matches!(
        action,
        Some(UiAction::Shell(ShellAction::OpenMarkdownHelp))
    ));
}

#[test]
fn markdown_editor_supports_copy_cut_and_paste_events() {
    let ctx = egui::Context::default();
    crate::ui::theme::setup_fonts(&ctx);
    let p = ThemePalette::for_preset(
        crate::config::ThemePreset::Graphite,
        crate::config::AccentPreset::SteelBlue,
    );
    let ed_id = egui::Id::unique("test_md_clipboard_ed");
    let mut body = "Привет мир".to_string();
    let mut spellchecker = SpellChecker::new(std::path::Path::new("."));
    let prefs = test_editor_prefs();
    let today = SimpleDate::from_ymd(2026, 12, 2).unwrap();
    let resolved = HashSet::new();

    // Frame 1: initialize editor & gain focus
    let mut out1 = ctx.run_ui(egui::RawInput::default(), |ui| {
        egui::CentralPanel::default().show(ui, |ui| {
            render_markdown_editor(
                ui,
                &p,
                Lang::Ru,
                today,
                &mut body,
                ed_id,
                prefs,
                &[],
                &[],
                &resolved,
                true,
                &mut spellchecker,
            );
        });
    });
    out1.textures_delta.clear();

    // Select "Привет" (0..6) and send Event::Copy
    let mut st = egui::TextEdit::load_state(&ctx, ed_id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(0),
        egui::text::CCursor::new(6),
    )));
    st.store(&ctx, ed_id);
    let mut out_copy = ctx.run_ui(
        egui::RawInput {
            events: vec![egui::Event::Copy],
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                render_markdown_editor(
                    ui,
                    &p,
                    Lang::Ru,
                    today,
                    &mut body,
                    ed_id,
                    prefs,
                    &[],
                    &[],
                    &resolved,
                    false,
                    &mut spellchecker,
                );
            });
        },
    );
    out_copy.textures_delta.clear();
    assert!(
        out_copy
            .platform_output
            .commands
            .contains(&egui::OutputCommand::CopyText("Привет".to_string())),
        "expected CopyText(\"Привет\"), got {:?}",
        out_copy.platform_output.commands
    );

    // Send Event::Paste("Здравствуй") replacing "Привет"
    let mut out_paste = ctx.run_ui(
        egui::RawInput {
            events: vec![egui::Event::Paste("Здравствуй".to_string())],
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                render_markdown_editor(
                    ui,
                    &p,
                    Lang::Ru,
                    today,
                    &mut body,
                    ed_id,
                    prefs,
                    &[],
                    &[],
                    &resolved,
                    false,
                    &mut spellchecker,
                );
            });
        },
    );
    out_paste.textures_delta.clear();
    assert_eq!(body, "Здравствуй мир");

    // Select "Здравствуй" (0..10) and send Event::Cut
    let mut st2 = egui::TextEdit::load_state(&ctx, ed_id).unwrap_or_default();
    st2.cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(0),
            egui::text::CCursor::new(10),
        )));
    st2.store(&ctx, ed_id);
    let mut out_cut = ctx.run_ui(
        egui::RawInput {
            events: vec![egui::Event::Cut],
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                render_markdown_editor(
                    ui,
                    &p,
                    Lang::Ru,
                    today,
                    &mut body,
                    ed_id,
                    prefs,
                    &[],
                    &[],
                    &resolved,
                    false,
                    &mut spellchecker,
                );
            });
        },
    );
    out_cut.textures_delta.clear();
    assert!(
        out_cut
            .platform_output
            .commands
            .contains(&egui::OutputCommand::CopyText("Здравствуй".to_string())),
        "expected CopyText(\"Здравствуй\") on cut, got {:?}",
        out_cut.platform_output.commands
    );
    assert_eq!(body, " мир");
}

#[test]
fn doc_undo_restores_deleted_last_table() {
    let ctx = egui::Context::default();
    let ed_id = egui::Id::unique("test_doc_undo_last_table");
    let original = "Intro\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\nOutro".to_string();
    let mut body = original.clone();

    sync_doc_undo_external(&ctx, ed_id, &body, 0);
    record_doc_undo_checkpoint(&ctx, ed_id, &body, 7);
    body = "Intro\n\nOutro".to_string();
    sync_doc_undo_after_mutation(&ctx, ed_id, &body, 7);

    assert!(has_doc_undo_history(&ctx, ed_id));
    let restored = try_doc_undo_redo(&ctx, ed_id, &mut body, 7, false);
    assert!(restored.is_some());
    assert_eq!(body, original);
}

#[test]
fn snapshot_reports_doc_caret_and_range() {
    use super::undo::set_global_cursor_char;
    let ctx = egui::Context::default();
    let ed_id = egui::Id::unique("test_find_snapshot_range");
    let mut st = egui::TextEdit::load_state(&ctx, ed_id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
        egui::text::CCursor::new(2),
        egui::text::CCursor::new(7),
    )));
    st.store(&ctx, ed_id);
    set_global_cursor_char(&ctx, ed_id, 7);

    let (cursor, range) = crate::ui::editor_view::snapshot_editor_selection(&ctx, ed_id);
    assert_eq!(cursor, Some(7));
    assert_eq!(range, Some((2, 7)), "Ctrl+F must restore the selection too");
}

#[test]
fn snapshot_maps_selection_through_chunk_offsets() {
    use super::undo::set_global_cursor_char;
    let ctx = egui::Context::default();
    let ed_id = egui::Id::unique("test_find_snapshot_chunks");
    let first = ed_id.with(("live_chunk", 0));
    let second = ed_id.with(("live_chunk", 1));
    let mut st0 = egui::TextEdit::load_state(&ctx, first).unwrap_or_default();
    st0.cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(3),
        )));
    st0.store(&ctx, first);
    // Second chunk starts at doc char 12; selecting chars 1..4 there is 13..16 in the doc.
    let mut st1 = egui::TextEdit::load_state(&ctx, second).unwrap_or_default();
    st1.cursor
        .set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(1),
            egui::text::CCursor::new(4),
        )));
    st1.store(&ctx, second);
    ctx.data_mut(|d| {
        d.insert_temp(ed_id.with("active_chunk_ids"), vec![first, second]);
        d.insert_temp(ed_id.with("chunk_offsets"), vec![0usize, 12usize]);
    });
    set_global_cursor_char(&ctx, ed_id, 16);

    let (cursor, range) = crate::ui::editor_view::snapshot_editor_selection(&ctx, ed_id);
    assert_eq!(cursor, Some(16));
    assert_eq!(range, Some((13, 16)));
}

#[test]
fn spell_popup_dismisses_without_refocus_or_input_under_modal() {
    use super::toolbar::SpellAltPopupState;
    let ctx = egui::Context::default();
    crate::ui::theme::setup_fonts(&ctx);
    let p = ThemePalette::for_preset(
        crate::config::ThemePreset::Graphite,
        crate::config::AccentPreset::SteelBlue,
    );
    let id = egui::Id::unique("spell_popup_under_modal");
    let spell_alt_id = id.with("spell_alt_popup");
    let mut spellchecker = SpellChecker::new(std::path::Path::new("."));
    let mut body = "helooo world".to_string();

    ctx.data_mut(|d| {
        d.insert_temp(
            spell_alt_id,
            SpellAltPopupState {
                pos: egui::pos2(40.0, 40.0),
                cs: 0,
                ce: 6,
                word: "helooo".into(),
                sugs: vec!["hello".into()],
                selected: 0,
            },
        );
    });
    crate::ui::set_frame_modal_open(&ctx, true);

    let mut escape_remaining = false;
    let mut output = ctx.run_ui(
        egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(600.0, 400.0))),
            events: vec![egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            }],
            ..Default::default()
        },
        |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let (changed, action) = render_markdown_editor(
                    ui,
                    &p,
                    Lang::En,
                    SimpleDate::from_ymd(2026, 12, 2).unwrap(),
                    &mut body,
                    id,
                    test_editor_prefs(),
                    &[],
                    &[],
                    &HashSet::new(),
                    false,
                    &mut spellchecker,
                );
                assert!(!changed);
                assert!(action.is_none());
            });
            escape_remaining = ui.ctx().input(|i| i.key_pressed(egui::Key::Escape));
        },
    );
    output.textures_delta.clear();
    assert!(ctx
        .data(|d| d.get_temp::<SpellAltPopupState>(spell_alt_id))
        .is_none());
    assert!(!ctx.memory(|m| m.has_focus(id)));
    assert!(escape_remaining);
    assert_eq!(body, "helooo world");
}

#[test]
fn doc_selection_extract_clears_selection_and_bubble() {
    use super::{doc_selection, set_doc_selection, DocSelection, SegHit};
    use crate::ui::{NoteAction, UiAction};
    let ctx = egui::Context::default();
    crate::ui::theme::setup_fonts(&ctx);
    let p = ThemePalette::for_preset(
        crate::config::ThemePreset::Graphite,
        crate::config::AccentPreset::SteelBlue,
    );
    let id = egui::Id::unique("doc_sel_extract_clear");
    let sel = DocSelection::new(0, 12);
    set_doc_selection(&ctx, id, sel);
    let hits = vec![SegHit::Block {
        char_start: 0,
        char_end: 12,
        rect: Rect::from_min_size(egui::pos2(80.0, 120.0), vec2(200.0, 24.0)),
    }];
    let mut body = "First\n\nSecond".to_string();
    let mut actions: Vec<UiAction> = Vec::new();
    let mut run_frame = |events: Vec<egui::Event>| -> Option<Rect> {
        let mut rect = None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800.0, 500.0))),
                events,
                ..Default::default()
            },
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    rect = sel.render_bubble(ui, &p, Lang::En, id, &hits, &mut body, &mut actions);
                });
            },
        );
        out.textures_delta.clear();
        rect
    };
    let _ = run_frame(vec![]);
    let rect = run_frame(vec![]).expect("bubble should render for non-empty DocSelection");
    // 5 formatting buttons (5 * 26 + 4 * 2) + 2 + 1px divider + 2 + extract center (13)
    let extract_pos = egui::pos2(rect.left() + 6.0 + 138.0 + 5.0 + 13.0, rect.center().y);
    let click = |pressed| {
        vec![
            egui::Event::PointerMoved(extract_pos),
            egui::Event::PointerButton {
                pos: extract_pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            },
        ]
    };
    let _ = run_frame(vec![egui::Event::PointerMoved(extract_pos)]);
    let _ = run_frame(click(true));
    let bubble_rect = run_frame(click(false));
    drop(run_frame);
    assert!(
        matches!(
            actions.as_slice(),
            [UiAction::Note(NoteAction::ExtractSelectionToNote {
                start_char: 0,
                end_char: 12
            })]
        ),
        "unexpected actions: {actions:?}, rect: {rect:?}, pos: {extract_pos:?}"
    );
    assert!(bubble_rect.is_none());
    assert!(doc_selection(&ctx, id).is_none());
}
