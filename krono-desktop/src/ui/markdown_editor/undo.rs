use crate::ui::markdown_assist::char_to_byte;
use eframe::egui;
use std::time::{Duration, Instant};

pub(super) const MAX_UNDO_STEPS: usize = 150;

#[derive(Clone, Default)]
pub(super) struct EditorUndoHistory {
    pub(super) undo: Vec<(String, usize)>,
    pub(super) redo: Vec<(String, usize)>,
    pub(super) last_text: String,
    pub(super) last_cursor: usize,
    pub(super) last_edit_at: Option<Instant>,
    pub(super) last_op_was_delete: bool,
}

impl EditorUndoHistory {
    pub(super) fn sync_external(&mut self, body: &str, cursor: usize) {
        if self.last_text != body {
            self.undo.clear();
            self.redo.clear();
            self.last_text = body.to_string();
            self.last_cursor = cursor;
            self.last_edit_at = None;
            self.last_op_was_delete = false;
        }
    }

    pub(super) fn checkpoint(&mut self, body: &str, cursor: usize) {
        if self.undo.last().map(|(t, _)| t.as_str()) != Some(body) {
            self.undo.push((body.to_string(), cursor));
            if self.undo.len() > MAX_UNDO_STEPS {
                let overflow = self.undo.len() - MAX_UNDO_STEPS;
                self.undo.drain(0..overflow);
            }
        }
        self.redo.clear();
        self.last_text = body.to_string();
        self.last_cursor = cursor;
        self.last_edit_at = None;
    }

    pub(super) fn sync_after_mutation(&mut self, body: &str, cursor: usize) {
        self.last_text = body.to_string();
        self.last_cursor = cursor;
        self.last_edit_at = None;
    }

    pub(super) fn record_typing(
        &mut self,
        prev_body: &str,
        new_body: &str,
        prev_cursor: usize,
        new_cursor: usize,
        now: Instant,
    ) {
        if prev_body == new_body {
            return;
        }
        let is_delete = new_body.len() < prev_body.len();
        let pause = self
            .last_edit_at
            .is_none_or(|t| now.duration_since(t) >= Duration::from_millis(450));
        let kind_changed = is_delete != self.last_op_was_delete;
        let big_delta = prev_body.chars().count().abs_diff(new_body.chars().count()) > 2;
        let inserted_word_sep = !is_delete
            && new_body.len() == prev_body.len() + 1
            && new_cursor > 0
            && matches!(
                new_body
                    .as_bytes()
                    .get(char_to_byte(new_body, new_cursor.saturating_sub(1))),
                Some(b' ' | b'\n')
            );

        if self.undo.is_empty() || pause || kind_changed || big_delta || inserted_word_sep {
            if self.undo.last().map(|(t, _)| t.as_str()) != Some(prev_body) {
                self.undo.push((prev_body.to_string(), prev_cursor));
                if self.undo.len() > MAX_UNDO_STEPS {
                    let overflow = self.undo.len() - MAX_UNDO_STEPS;
                    self.undo.drain(0..overflow);
                }
            }
            self.redo.clear();
        }
        self.last_text = new_body.to_string();
        self.last_cursor = new_cursor;
        self.last_edit_at = Some(now);
        self.last_op_was_delete = is_delete;
    }

    pub(super) fn undo(
        &mut self,
        current_body: &str,
        current_cursor: usize,
    ) -> Option<(String, usize)> {
        let (prev_text, prev_cursor) = self.undo.pop()?;
        self.redo.push((current_body.to_string(), current_cursor));
        self.last_text = prev_text.clone();
        self.last_cursor = prev_cursor;
        self.last_edit_at = None;
        Some((prev_text, prev_cursor))
    }

    pub(super) fn redo(
        &mut self,
        current_body: &str,
        current_cursor: usize,
    ) -> Option<(String, usize)> {
        let (next_text, next_cursor) = self.redo.pop()?;
        self.undo.push((current_body.to_string(), current_cursor));
        self.last_text = next_text.clone();
        self.last_cursor = next_cursor;
        self.last_edit_at = None;
        Some((next_text, next_cursor))
    }
}

pub(super) fn doc_undo_id(doc_editor_id: egui::Id) -> egui::Id {
    doc_editor_id.with("doc_undo_history")
}

#[derive(Clone, Default)]
pub(super) struct UndoHistRef(std::sync::Arc<std::sync::Mutex<EditorUndoHistory>>);

impl UndoHistRef {
    pub(super) fn get_or_init(ctx: &egui::Context, id: egui::Id) -> Self {
        if let Some(existing) = ctx.data(|d| d.get_temp::<Self>(id)) {
            return existing;
        }
        let fresh = Self::default();
        ctx.data_mut(|d| d.insert_temp(id, fresh.clone()));
        fresh
    }

    pub(super) fn sync_external(&self, body: &str, cursor: usize) {
        if let Ok(mut h) = self.0.lock() {
            h.sync_external(body, cursor);
        }
    }

    pub(super) fn checkpoint(&self, body: &str, cursor: usize) {
        if let Ok(mut h) = self.0.lock() {
            h.checkpoint(body, cursor);
        }
    }

    pub(super) fn sync_after_mutation(&self, body: &str, cursor: usize) {
        if let Ok(mut h) = self.0.lock() {
            h.sync_after_mutation(body, cursor);
        }
    }

    pub(super) fn record_typing(
        &self,
        prev_body: &str,
        new_body: &str,
        prev_cursor: usize,
        new_cursor: usize,
        now: Instant,
    ) {
        if let Ok(mut h) = self.0.lock() {
            h.record_typing(prev_body, new_body, prev_cursor, new_cursor, now);
        }
    }

    pub(super) fn undo(
        &self,
        current_body: &str,
        current_cursor: usize,
    ) -> Option<(String, usize)> {
        self.0.lock().ok()?.undo(current_body, current_cursor)
    }

    pub(super) fn redo(
        &self,
        current_body: &str,
        current_cursor: usize,
    ) -> Option<(String, usize)> {
        self.0.lock().ok()?.redo(current_body, current_cursor)
    }

    pub(super) fn has_history(&self) -> bool {
        self.0
            .lock()
            .ok()
            .is_some_and(|h| !h.undo.is_empty() || !h.redo.is_empty())
    }
}

pub(super) fn global_cursor_id(doc_editor_id: egui::Id) -> egui::Id {
    doc_editor_id.with("global_cursor_char")
}

pub fn get_global_cursor_char(ctx: &egui::Context, doc_editor_id: egui::Id) -> Option<usize> {
    ctx.data(|d| d.get_temp::<usize>(global_cursor_id(doc_editor_id)))
}

pub fn set_global_cursor_char(ctx: &egui::Context, doc_editor_id: egui::Id, char_pos: usize) {
    ctx.data_mut(|d| d.insert_temp(global_cursor_id(doc_editor_id), char_pos));
}

pub fn sync_doc_undo_external(
    ctx: &egui::Context,
    doc_editor_id: egui::Id,
    body: &str,
    cursor_char: usize,
) {
    UndoHistRef::get_or_init(ctx, doc_undo_id(doc_editor_id)).sync_external(body, cursor_char);
}

pub fn record_doc_undo_checkpoint(
    ctx: &egui::Context,
    doc_editor_id: egui::Id,
    prev_body: &str,
    prev_cursor_char: usize,
) {
    UndoHistRef::get_or_init(ctx, doc_undo_id(doc_editor_id))
        .checkpoint(prev_body, prev_cursor_char);
}

pub fn sync_doc_undo_after_mutation(
    ctx: &egui::Context,
    doc_editor_id: egui::Id,
    new_body: &str,
    new_cursor_char: usize,
) {
    UndoHistRef::get_or_init(ctx, doc_undo_id(doc_editor_id))
        .sync_after_mutation(new_body, new_cursor_char);
}

pub fn record_doc_typing(
    ctx: &egui::Context,
    doc_editor_id: egui::Id,
    prev_body: &str,
    new_body: &str,
    prev_cursor_char: usize,
    new_cursor_char: usize,
) {
    UndoHistRef::get_or_init(ctx, doc_undo_id(doc_editor_id)).record_typing(
        prev_body,
        new_body,
        prev_cursor_char,
        new_cursor_char,
        Instant::now(),
    );
}

pub fn try_doc_undo_redo(
    ctx: &egui::Context,
    doc_editor_id: egui::Id,
    body: &mut String,
    current_cursor_char: usize,
    redo: bool,
) -> Option<usize> {
    let h = UndoHistRef::get_or_init(ctx, doc_undo_id(doc_editor_id));
    let res = if redo {
        h.redo(body, current_cursor_char)
    } else {
        h.undo(body, current_cursor_char)
    };
    if let Some((next_text, next_cursor)) = res {
        *body = next_text;
        Some(next_cursor.min(body.chars().count()))
    } else {
        None
    }
}

pub fn has_doc_undo_history(ctx: &egui::Context, doc_editor_id: egui::Id) -> bool {
    ctx.data(|d| d.get_temp::<UndoHistRef>(doc_undo_id(doc_editor_id)))
        .is_some_and(|h| h.has_history())
}
