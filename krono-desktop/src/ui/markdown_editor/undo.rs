use crate::ui::markdown_assist::char_to_byte;
use eframe::egui;
use std::time::{Duration, Instant};

pub(super) const MAX_UNDO_STEPS: usize = 150;
pub(super) const MAX_UNDO_BYTES: usize = 8 * 1024 * 1024;

fn fast_text_hash(text: &str) -> u64 {
    text.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    })
}

#[derive(Clone, Default)]
pub(super) struct EditorUndoHistory {
    pub(super) undo: Vec<(String, usize)>,
    pub(super) redo: Vec<(String, usize)>,
    pub(super) last_len: usize,
    pub(super) last_hash: u64,
    pub(super) last_cursor: usize,
    pub(super) last_edit_at: Option<Instant>,
    pub(super) last_op_was_delete: bool,
    pub(super) last_doc_identity: String,
}

impl EditorUndoHistory {
    fn trim_history(&mut self) {
        while self.undo.len() > MAX_UNDO_STEPS {
            self.undo.remove(0);
        }
        while self.undo.len() > 1
            && self
                .undo
                .iter()
                .chain(self.redo.iter())
                .map(|(text, _)| text.len())
                .sum::<usize>()
                > MAX_UNDO_BYTES
        {
            self.undo.remove(0);
        }
        while self
            .undo
            .iter()
            .chain(self.redo.iter())
            .map(|(text, _)| text.len())
            .sum::<usize>()
            > MAX_UNDO_BYTES
            && self.redo.len() > 1
        {
            self.redo.remove(0);
        }
    }

    pub(super) fn sync_external(&mut self, body: &str, cursor: usize) {
        self.sync_external_for_doc(&self.last_doc_identity.clone(), body, cursor);
    }

    pub(super) fn sync_external_for_doc(&mut self, doc_identity: &str, body: &str, cursor: usize) {
        let hash = fast_text_hash(body);
        if doc_identity != self.last_doc_identity {
            self.undo.clear();
            self.redo.clear();
            self.last_doc_identity = doc_identity.to_string();
            self.last_len = body.len();
            self.last_hash = hash;
            self.last_cursor = cursor;
            self.last_edit_at = None;
            self.last_op_was_delete = false;
        } else if (self.last_len, self.last_hash) != (body.len(), hash) {
            self.undo.clear();
            self.redo.clear();
            self.last_len = body.len();
            self.last_hash = fast_text_hash(body);
            self.last_cursor = cursor;
            self.last_edit_at = None;
            self.last_op_was_delete = false;
        }
    }

    pub(super) fn checkpoint(&mut self, body: &str, cursor: usize) {
        if self.undo.last().map(|(t, _)| t.as_str()) != Some(body) {
            self.undo.push((body.to_string(), cursor));
            self.trim_history();
        }
        self.redo.clear();
        self.last_len = body.len();
        self.last_hash = fast_text_hash(body);
        self.last_cursor = cursor;
        self.last_edit_at = None;
    }

    pub(super) fn sync_after_mutation(&mut self, body: &str, cursor: usize) {
        self.last_len = body.len();
        self.last_hash = fast_text_hash(body);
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
        let big_delta = prev_body.len().abs_diff(new_body.len()) > 8;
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
                self.trim_history();
            }
            self.redo.clear();
        }
        self.last_len = new_body.len();
        self.last_hash = fast_text_hash(new_body);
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
        self.trim_history();
        self.last_len = prev_text.len();
        self.last_hash = fast_text_hash(&prev_text);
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
        self.trim_history();
        self.last_len = next_text.len();
        self.last_hash = fast_text_hash(&next_text);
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

    pub(super) fn sync_external_for_doc(&self, doc_identity: &str, body: &str, cursor: usize) {
        if let Ok(mut h) = self.0.lock() {
            h.sync_external_for_doc(doc_identity, body, cursor);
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

#[cfg(test)]
pub fn sync_doc_undo_external(
    ctx: &egui::Context,
    doc_editor_id: egui::Id,
    body: &str,
    cursor_char: usize,
) {
    UndoHistRef::get_or_init(ctx, doc_undo_id(doc_editor_id)).sync_external(body, cursor_char);
}

pub fn sync_doc_undo_external_for_path(
    ctx: &egui::Context,
    doc_editor_id: egui::Id,
    doc_identity: &str,
    body: &str,
    cursor_char: usize,
) {
    UndoHistRef::get_or_init(ctx, doc_undo_id(doc_editor_id)).sync_external_for_doc(
        doc_identity,
        body,
        cursor_char,
    );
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_burst_coalesces_without_cloning_per_keystroke() {
        let mut history = EditorUndoHistory::default();
        let start = Instant::now();
        let mut body = String::new();
        for (idx, ch) in ["a", "б", "😀", "c", "д", "🚀", "e", "ж", "f", "я"]
            .iter()
            .enumerate()
        {
            let next = format!("{body}{ch}");
            history.record_typing(
                &body,
                &next,
                idx,
                idx + 1,
                start + Duration::from_millis(idx as u64 * 5),
            );
            body = next;
        }
        assert_eq!(history.undo.len(), 1);
        let (restored, cursor) = history.undo(&body, body.chars().count()).unwrap();
        assert_eq!(restored, "");
        assert_eq!(cursor, 0);
        let (redone, _) = history.redo(&restored, cursor).unwrap();
        assert_eq!(redone, body);
    }

    #[test]
    fn byte_budget_evicts_old_entries_and_keeps_latest_step() {
        let mut history = EditorUndoHistory::default();
        for idx in 0..3 {
            history.checkpoint(&"x".repeat(4 * 1024 * 1024 + idx), idx);
        }
        assert!(!history.undo.is_empty());
        assert_eq!(history.undo.last().unwrap().0.len(), 4 * 1024 * 1024 + 2);
        assert!(history.undo.len() <= 1);
    }

    #[test]
    fn sync_external_resets_history_even_on_same_length_document() {
        let mut history = EditorUndoHistory::default();
        history.sync_external("abcd", 4);
        history.checkpoint("abcd", 4);
        history.sync_after_mutation("abcde", 5);
        history.sync_external("wxyz", 4);
        assert!(history.undo.is_empty());
        assert!(history.redo.is_empty());
    }

    #[test]
    fn switching_between_two_notes_with_identical_text_resets_undo_history() {
        let mut history = EditorUndoHistory::default();
        history.sync_external_for_doc("vault::a.md", "hello", 5);
        history.checkpoint("hello", 5);
        history.sync_after_mutation("same", 4);
        assert!(!history.undo.is_empty());

        history.sync_external_for_doc("vault::b.md", "same", 4);
        assert!(
            history.undo("same", 4).is_none(),
            "switching to a different note with identical text must not leak Note A's undo stack"
        );
    }

    #[test]
    fn byte_budget_preserves_latest_undo_and_latest_redo_for_large_doc() {
        let mut history = EditorUndoHistory::default();
        let big_a = "a".repeat(5 * 1024 * 1024);
        let big_b = "b".repeat(5 * 1024 * 1024);
        history.checkpoint(&big_a, 1);
        history.sync_after_mutation(&big_b, 2);
        let (restored, _) = history.undo(&big_b, 2).expect("undo available");
        assert_eq!(restored.len(), big_a.len());
        assert_eq!(history.redo.len(), 1, "latest redo must survive byte trim");
        let (redone, _) = history.redo(&restored, 1).expect("redo available");
        assert_eq!(redone.len(), big_b.len());
    }
}
