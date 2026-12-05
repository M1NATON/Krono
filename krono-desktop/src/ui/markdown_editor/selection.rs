use crate::ui::markdown_assist::char_to_byte;
use eframe::egui;
use eframe::egui::Ui;

pub(super) fn replace_char_span_in_body(
    ui: &Ui,
    editor_id: egui::Id,
    body: &mut String,
    start_char: usize,
    end_char: usize,
    replacement: &str,
) {
    let bs = char_to_byte(body, start_char);
    let be = char_to_byte(body, end_char);
    if bs <= be && be <= body.len() {
        body.replace_range(bs..be, replacement);
        let nc = start_char + replacement.chars().count();
        let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::one(
                egui::text::CCursor::new(nc),
            )));
        state.store(ui.ctx(), editor_id);
        ui.memory_mut(|m| m.request_focus(editor_id));
    }
}

pub(super) fn raw_state_selection_range(
    ui: &Ui,
    editor_id: egui::Id,
    body: &str,
) -> (usize, usize) {
    let total = body.chars().count();
    let state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
    state
        .cursor
        .char_range()
        .map(|r| {
            let a = r.primary.index.0.min(total);
            let b = r.secondary.index.0.min(total);
            if a <= b {
                (a, b)
            } else {
                (b, a)
            }
        })
        .unwrap_or((total, total))
}

pub(super) fn current_selection_char_range(
    ui: &Ui,
    editor_id: egui::Id,
    body: &str,
) -> (usize, usize) {
    let total = body.chars().count();
    let (a, b) = raw_state_selection_range(ui, editor_id, body);
    if a < b {
        return (a, b);
    }
    if let Some((la, lb)) =
        ui.data(|d| d.get_temp::<(usize, usize)>(editor_id.with("last_selection")))
    {
        let la = la.min(total);
        let lb = lb.min(total);
        if la < lb {
            return (la, lb);
        }
    }
    (a, b)
}

pub(super) fn replace_editor_selection(
    ui: &Ui,
    editor_id: egui::Id,
    body: &mut String,
    replacement: &str,
) {
    let (a, b) = current_selection_char_range(ui, editor_id, body);
    let bs = char_to_byte(body, a);
    let be = char_to_byte(body, b);
    body.replace_range(bs..be, replacement);
    let new_c = a + replacement.chars().count();
    let mut state = egui::TextEdit::load_state(ui.ctx(), editor_id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(egui::text::CCursorRange::one(
            egui::text::CCursor::new(new_c),
        )));
    state.store(ui.ctx(), editor_id);
    ui.memory_mut(|m| m.request_focus(editor_id));
}

pub(super) fn insert_standalone_block(
    body: &mut String,
    sb: usize,
    eb: usize,
    block: &str,
) -> usize {
    let lead = if sb == 0 || body[..sb].ends_with("\n\n") {
        ""
    } else if body[..sb].ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let trail = if eb >= body.len() || body[eb..].starts_with("\n\n") {
        ""
    } else if body[eb..].starts_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let replacement = format!("{lead}{block}{trail}");
    let caret_chars = body[..sb].chars().count() + lead.chars().count() + block.chars().count();
    body.replace_range(sb..eb, &replacement);
    caret_chars
}
