use super::KronoApp;
use crate::i18n::strings;
use crate::storage::vault::{read_collection, read_note, save_collection, save_note};
use crate::ui::{
    collection_view::CollectionEditorState, components::ToastKind, CollectionAction, EditorMode,
    NavTarget, NoteAction, ShellAction, TaskAction, UiAction, VaultAction, ViewMode,
};
use eframe::egui;
use krono_core::{
    note::NoteDocument,
    path::{conflict_path, is_encrypted_note, VaultFileKind},
    tasks::toggle_task_in_markdown,
};
use std::time::Instant;

/// Views that can host the left side of a split: canvas keeps drawing on the left.
pub(crate) fn split_capable(view: ViewMode) -> bool {
    matches!(
        view,
        ViewMode::Editor | ViewMode::Collection | ViewMode::Canvas
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SplitPane {
    Left,
    Right,
}

pub struct SplitNoteState {
    pub path: String,
    pub doc: NoteDocument,
    pub modified: i64,
    pub dirty: bool,
    pub external_conflict: bool,
    pub last_edit_at: Option<Instant>,
    pub editor_mode: EditorMode,
    pub new_tag_input: String,
    pub adding_tag: bool,
    pub focus_title_next: bool,
    pub focus_body_next: bool,
}

#[allow(clippy::large_enum_variant)]
pub enum SplitContent {
    Note(SplitNoteState),
    Collection(Box<CollectionEditorState>),
}

impl SplitContent {
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Note(n) => Some(n.path.as_str()),
            Self::Collection(c) => c.path.as_deref(),
        }
    }

    pub fn is_dirty(&self) -> bool {
        match self {
            Self::Note(n) => n.dirty,
            Self::Collection(c) => c.dirty,
        }
    }

    pub fn has_external_conflict(&self) -> bool {
        match self {
            Self::Note(n) => n.external_conflict,
            Self::Collection(c) => c.external_conflict,
        }
    }

    pub fn last_edit_at(&self) -> Option<Instant> {
        match self {
            Self::Note(n) => n.last_edit_at,
            Self::Collection(c) => c.last_edit_at,
        }
    }
}

pub struct SplitViewState {
    pub right: Option<SplitContent>,
    pub ratio: f32,
    pub active_pane: SplitPane,
}

impl Default for SplitViewState {
    fn default() -> Self {
        Self {
            right: None,
            ratio: 0.50,
            active_pane: SplitPane::Left,
        }
    }
}

impl KronoApp {
    pub(super) fn primary_active_file_path(&self) -> Option<&str> {
        match self.view_mode {
            ViewMode::Editor => self.note.selected_path.as_deref(),
            ViewMode::Collection => self.active_collection.path.as_deref(),
            ViewMode::Canvas => self.active_canvas.path.as_deref(),
            _ => self.note.selected_path.as_deref(),
        }
    }

    pub(super) fn open_in_split(&mut self, target: NavTarget) {
        let s = strings(self.config.language);
        match target {
            NavTarget::Note(path) => {
                if self.primary_active_file_path() == Some(path.as_str()) {
                    self.push_toast(s.toast_split_same_file, ToastKind::Info);
                    return;
                }
                self.save_split_pane();
                match read_note(&self.config.vault_dir, &path) {
                    Ok((doc, modified, _)) => {
                        self.split.right = Some(SplitContent::Note(SplitNoteState {
                            path,
                            doc,
                            modified,
                            dirty: false,
                            external_conflict: false,
                            last_edit_at: None,
                            editor_mode: EditorMode::Edit,
                            new_tag_input: String::new(),
                            adding_tag: false,
                            focus_title_next: false,
                            focus_body_next: false,
                        }));
                        self.split.active_pane = SplitPane::Right;
                        if !split_capable(self.view_mode) {
                            self.view_mode = ViewMode::Editor;
                        }
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                }
            }
            NavTarget::Collection(path) => {
                if self.primary_active_file_path() == Some(path.as_str()) {
                    self.push_toast(s.toast_split_same_file, ToastKind::Info);
                    return;
                }
                self.save_split_pane();
                match read_collection(&self.config.vault_dir, &path) {
                    Ok((doc, modified, _, _)) => {
                        let st = CollectionEditorState {
                            path: Some(path),
                            active_view: doc.default_view,
                            doc,
                            modified,
                            ..Default::default()
                        };
                        self.split.right = Some(SplitContent::Collection(Box::new(st)));
                        self.split.active_pane = SplitPane::Right;
                        if !split_capable(self.view_mode) {
                            self.view_mode = ViewMode::Editor;
                        }
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                }
            }
            _ => {}
        }
    }

    pub(super) fn toggle_split_right(&mut self) {
        if self.split.right.is_some() {
            self.close_split();
            return;
        }
        let primary = self.primary_active_file_path().map(str::to_string);
        let candidate = self
            .nav
            .recent_tabs
            .iter()
            .rev()
            .find(|t| match t {
                NavTarget::Note(p) => primary.as_deref() != Some(p.as_str()),
                _ => false,
            })
            .cloned()
            .or_else(|| {
                self.vault
                    .notes
                    .iter()
                    .find(|n| primary.as_deref() != Some(n.path.as_str()))
                    .map(|n| NavTarget::Note(n.path.clone()))
            })
            .or_else(|| {
                self.vault
                    .collections
                    .iter()
                    .find(|c| {
                        c.kind != VaultFileKind::Canvas
                            && primary.as_deref() != Some(c.path.as_str())
                    })
                    .map(|c| NavTarget::Collection(c.path.clone()))
            });

        if let Some(target) = candidate {
            self.open_in_split(target);
        } else {
            let s = strings(self.config.language);
            self.push_toast(s.toast_split_no_other, ToastKind::Info);
        }
    }

    pub(super) fn close_split(&mut self) {
        self.save_split_pane();
        self.split.right = None;
        self.split.active_pane = SplitPane::Left;
    }

    pub(super) fn reload_split_pane_from_disk(&mut self) {
        let Some(content) = self.split.right.as_mut() else {
            return;
        };
        match content {
            SplitContent::Note(n) => {
                if is_encrypted_note(&n.path) {
                    match super::sync::reload_encrypted_note_from_disk(
                        &self.config.vault_dir,
                        &n.path,
                        n.dirty,
                        self.vault_crypto.master_password(),
                    ) {
                        super::sync::EncryptedReloadOutcome::KeepDirtyConflict => {
                            n.external_conflict = true;
                        }
                        super::sync::EncryptedReloadOutcome::Updated { doc, modified } => {
                            n.doc = doc;
                            n.modified = modified;
                            n.external_conflict = false;
                        }
                        super::sync::EncryptedReloadOutcome::DeletedOnDisk
                        | super::sync::EncryptedReloadOutcome::NeedsUnlock => {
                            self.split.right = None;
                        }
                    }
                    return;
                }
                if n.dirty {
                    n.external_conflict = true;
                } else if let Ok((doc, modified, _)) = read_note(&self.config.vault_dir, &n.path) {
                    n.doc = doc;
                    n.modified = modified;
                    n.external_conflict = false;
                } else {
                    self.split.right = None;
                }
            }
            SplitContent::Collection(c) => {
                let Some(ref path) = c.path else {
                    return;
                };
                if c.dirty {
                    c.external_conflict = true;
                } else if let Ok((doc, modified, _, _)) =
                    read_collection(&self.config.vault_dir, path)
                {
                    c.doc = doc;
                    c.modified = modified;
                    c.external_conflict = false;
                } else {
                    self.split.right = None;
                }
            }
        }
    }

    pub(super) fn save_split_pane(&mut self) {
        let Some(ref mut content) = self.split.right else {
            return;
        };
        match content {
            SplitContent::Note(n) => {
                if !n.dirty {
                    return;
                }
                if krono_core::path::is_encrypted_note(&n.path) {
                    let Some(pw) = self.vault_crypto.master_password().map(str::to_string) else {
                        return;
                    };
                    let doc_clone = n.doc.clone();
                    let path_clone = n.path.clone();
                    match self.save_encrypted_note_doc(&path_clone, &doc_clone, &pw) {
                        Ok((modified, _)) => {
                            if let Some(SplitContent::Note(ref mut n2)) = self.split.right {
                                n2.modified = modified;
                                n2.dirty = false;
                                n2.last_edit_at = None;
                            }
                            self.reload_dirty_caches(super::DirtyCaches::NOTE_CONTENT_SAVE);
                            self.input.last_local_save_at = Some(Instant::now());
                        }
                        Err(e) => self.push_toast(e, ToastKind::Error),
                    }
                    return;
                }
                let _write_guard = self.watcher.scoped_write();
                match save_note(&self.config.vault_dir, &n.path, &n.doc) {
                    Ok((modified, size)) => {
                        n.modified = modified;
                        n.dirty = false;
                        n.last_edit_at = None;
                        let _ = self.index.upsert_note(&n.path, &n.doc, modified, size);
                        self.reload_dirty_caches(super::DirtyCaches::NOTE_CONTENT_SAVE);
                        self.input.last_local_save_at = Some(Instant::now());
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                }
            }
            SplitContent::Collection(c) => {
                if !c.dirty {
                    return;
                }
                let Some(ref path) = c.path else {
                    return;
                };
                let _write_guard = self.watcher.scoped_write();
                match save_collection(&self.config.vault_dir, path, &c.doc) {
                    Ok((modified, size)) => {
                        c.modified = modified;
                        c.dirty = false;
                        c.last_edit_at = None;
                        let kind = VaultFileKind::from_path(path).unwrap_or(VaultFileKind::Board);
                        let _ = self
                            .index
                            .upsert_collection(path, kind, &c.doc, modified, size);
                        self.reload_dirty_caches(super::DirtyCaches::COLLECTION_SAVE);
                        self.input.last_local_save_at = Some(Instant::now());
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                }
            }
        }
    }

    pub(super) fn handle_right_pane_actions(
        &mut self,
        ctx: &egui::Context,
        actions: Vec<UiAction>,
    ) {
        let mut forward = Vec::new();
        for act in actions {
            match act {
                UiAction::Shell(ShellAction::MarkDirty) => {
                    if let Some(SplitContent::Note(ref mut n)) = self.split.right {
                        n.dirty = true;
                        n.last_edit_at = Some(Instant::now());
                    }
                }
                UiAction::Note(NoteAction::SaveCurrentNote)
                | UiAction::Collection(CollectionAction::SaveCurrentCollection) => {
                    self.save_split_pane();
                }
                UiAction::Note(NoteAction::CommitCurrentNoteTitle) => {
                    self.save_split_pane();
                }
                UiAction::Vault(VaultAction::ExternalReloadFromDisk) => {
                    if let Some(SplitContent::Note(ref mut n)) = self.split.right {
                        n.dirty = false;
                        n.external_conflict = false;
                    }
                    self.reload_split_pane_from_disk();
                }
                UiAction::Vault(VaultAction::ExternalKeepMine) => {
                    if let Some(SplitContent::Note(ref mut n)) = self.split.right {
                        n.external_conflict = false;
                    }
                    self.save_split_pane();
                }
                UiAction::Vault(VaultAction::ExternalSaveConflictCopy) => {
                    let info = match self.split.right {
                        Some(SplitContent::Note(ref n)) => Some((n.path.clone(), n.doc.clone())),
                        _ => None,
                    };
                    if let Some((path, doc)) = info {
                        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
                        let copy_rel = conflict_path(&path, &ts);
                        let res = if is_encrypted_note(&path) {
                            if let Some(pw) =
                                self.vault_crypto.master_password().map(str::to_string)
                            {
                                self.save_encrypted_note_doc(&copy_rel, &doc, &pw)
                                    .map(|(m, s)| (m, s, true))
                            } else {
                                Err("vault is locked".to_string())
                            }
                        } else {
                            let _write_guard = self.watcher.scoped_write();
                            save_note(&self.config.vault_dir, &copy_rel, &doc)
                                .map(|(m, s)| (m, s, false))
                        };
                        match res {
                            Ok((modified, size, encrypted)) => {
                                if !encrypted {
                                    let _ = self.index.upsert_note(&copy_rel, &doc, modified, size);
                                }
                                if let Some(SplitContent::Note(ref mut n)) = self.split.right {
                                    n.dirty = false;
                                    n.external_conflict = false;
                                }
                                self.reload_split_pane_from_disk();
                                self.reload_index_caches();
                            }
                            Err(e) => self.push_toast(e, ToastKind::Error),
                        }
                    }
                }
                UiAction::Collection(CollectionAction::CollectionExternalReload) => {
                    if let Some(SplitContent::Collection(ref mut c)) = self.split.right {
                        c.dirty = false;
                        c.external_conflict = false;
                    }
                    self.reload_split_pane_from_disk();
                }
                UiAction::Collection(CollectionAction::CollectionExternalKeepMine) => {
                    if let Some(SplitContent::Collection(ref mut c)) = self.split.right {
                        c.external_conflict = false;
                    }
                    self.save_split_pane();
                }
                UiAction::Collection(CollectionAction::CollectionExternalSaveConflictCopy) => {
                    let info = match self.split.right {
                        Some(SplitContent::Collection(ref c)) => {
                            c.path.clone().map(|p| (p, c.doc.clone()))
                        }
                        _ => None,
                    };
                    if let Some((path, doc)) = info {
                        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
                        let copy_rel = conflict_path(&path, &ts);
                        let _write_guard = self.watcher.scoped_write();
                        match save_collection(&self.config.vault_dir, &copy_rel, &doc) {
                            Ok((modified, size)) => {
                                let kind = VaultFileKind::from_path(&copy_rel)
                                    .unwrap_or(VaultFileKind::Board);
                                let _ = self
                                    .index
                                    .upsert_collection(&copy_rel, kind, &doc, modified, size);
                                if let Some(SplitContent::Collection(ref mut c)) = self.split.right
                                {
                                    c.dirty = false;
                                    c.external_conflict = false;
                                }
                                self.reload_split_pane_from_disk();
                                self.reload_index_caches();
                            }
                            Err(e) => self.push_toast(e, ToastKind::Error),
                        }
                    }
                }
                UiAction::Shell(ShellAction::SetEditorMode(mode)) => {
                    if let Some(SplitContent::Note(ref mut n)) = self.split.right {
                        n.editor_mode = mode;
                    }
                }
                UiAction::Task(TaskAction::ToggleTask(task_idx)) => {
                    if let Some(SplitContent::Note(ref mut n)) = self.split.right {
                        if let Some(updated) =
                            toggle_task_in_markdown(&n.doc.body, task_idx, super::today_local())
                        {
                            n.doc.body = updated;
                            n.dirty = true;
                            n.last_edit_at = Some(Instant::now());
                        }
                    }
                }
                UiAction::Collection(CollectionAction::MarkCollectionDirty) => {
                    if let Some(SplitContent::Collection(ref mut c)) = self.split.right {
                        c.dirty = true;
                        c.last_edit_at = Some(Instant::now());
                    }
                }
                UiAction::Collection(CollectionAction::SetCollectionView(v)) => {
                    if let Some(SplitContent::Collection(ref mut c)) = self.split.right {
                        c.active_view = v;
                    }
                }
                UiAction::Note(NoteAction::OpenNote(path)) => match VaultFileKind::from_path(&path)
                {
                    Some(VaultFileKind::Board | VaultFileKind::Table) => {
                        self.open_in_split(NavTarget::Collection(path));
                    }
                    _ => {
                        self.open_in_split(NavTarget::Note(path));
                    }
                },
                UiAction::Collection(CollectionAction::OpenCollection(path)) => {
                    self.open_in_split(NavTarget::Collection(path));
                }
                UiAction::Note(NoteAction::OpenOrCreateWikilink(target)) => {
                    if let Some(path) = self.find_note_by_wikilink(&target) {
                        self.open_in_split(NavTarget::Note(path));
                    } else {
                        forward.push(NoteAction::OpenOrCreateWikilink(target).into());
                    }
                }
                UiAction::Shell(ShellAction::CloseSplit) => {
                    self.close_split();
                }
                other => forward.push(other),
            }
        }
        if !forward.is_empty() {
            self.handle_actions(ctx, forward);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn canvas_can_host_the_left_split_pane() {
        assert!(split_capable(ViewMode::Canvas));
        assert!(split_capable(ViewMode::Editor));
        assert!(split_capable(ViewMode::Collection));
        assert!(!split_capable(ViewMode::Graph));
        assert!(!split_capable(ViewMode::Settings));
    }
}
