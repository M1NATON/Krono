use super::{DirtyCaches, KronoApp, LocalCommit};
use crate::i18n::strings;
use crate::storage::vault::{
    read_collection_with_sha, read_note_with_sha, save_collection, save_note,
};
use crate::ui::actions::ActionPane;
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
                if self.save_split_pane_guarded(false).is_err() {
                    self.push_toast(s.toast_action_blocked_unsaved, ToastKind::Error);
                    return;
                }
                let read_result = if is_encrypted_note(&path) {
                    if !self.vault_crypto.is_unlocked() {
                        self.open_unlock_modal(&path);
                        self.push_toast(s.toast_encrypted_locked_save, ToastKind::Error);
                        return;
                    }
                    self.read_encrypted_note_with_sha(&path)
                } else {
                    read_note_with_sha(&self.config.vault_dir, &path)
                        .map(|(doc, modified, _, sha)| (doc, modified, sha))
                };
                match read_result {
                    Ok((doc, modified, blob_sha)) => {
                        self.split.right = Some(SplitContent::Note(SplitNoteState {
                            path: path.clone(),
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
                        self.set_doc_baseline_sha(&path, blob_sha);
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
                if self.save_split_pane_guarded(false).is_err() {
                    self.push_toast(s.toast_action_blocked_unsaved, ToastKind::Error);
                    return;
                }
                match read_collection_with_sha(&self.config.vault_dir, &path) {
                    Ok((doc, modified, _, _, blob_sha)) => {
                        let st = CollectionEditorState {
                            path: Some(path.clone()),
                            active_view: doc.default_view,
                            doc,
                            modified,
                            ..Default::default()
                        };
                        self.split.right = Some(SplitContent::Collection(Box::new(st)));
                        self.set_doc_baseline_sha(&path, blob_sha);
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
        if self.save_split_pane_guarded(false).is_err() {
            self.push_toast(
                strings(self.config.language).toast_action_blocked_unsaved,
                ToastKind::Error,
            );
            return;
        }
        self.split.right = None;
        self.split.active_pane = SplitPane::Left;
    }

    pub(super) fn reload_split_pane_from_disk(&mut self) {
        use super::sync::{reload_disk_document, OpenDiskDocument};
        use super::vault_crypto::{read_encrypted_note_from_vault, wipe_encrypted_document};

        let Some(content) = self.split.right.as_mut() else {
            return;
        };
        let vault_dir = &self.config.vault_dir;
        let mut needs_unlock = false;
        let deleted = match content {
            SplitContent::Note(note) => {
                let path = &note.path;
                let encrypted = is_encrypted_note(path);
                let deleted = reload_disk_document(
                    vault_dir,
                    &mut self.vault,
                    path,
                    OpenDiskDocument {
                        doc: &mut note.doc,
                        modified: &mut note.modified,
                        dirty: note.dirty,
                        external_conflict: &mut note.external_conflict,
                    },
                    |current_doc| {
                        if encrypted {
                            if let Some(loaded) =
                                self.vault_crypto.master_password().and_then(|pw| {
                                    read_encrypted_note_from_vault(vault_dir, path, pw).ok()
                                })
                            {
                                return Ok(loaded);
                            }
                            needs_unlock = true;
                            wipe_encrypted_document(current_doc);
                            Err("encrypted note requires unlock".to_string())
                        } else {
                            read_note_with_sha(vault_dir, path)
                                .map(|(doc, modified, _, sha)| (doc, modified, sha))
                        }
                    },
                    |doc| (!encrypted).then(|| doc.serialize()),
                );
                if encrypted && deleted {
                    wipe_encrypted_document(&mut note.doc);
                }
                deleted
            }
            SplitContent::Collection(col) => {
                let Some(path) = col.path.as_deref() else {
                    return;
                };
                reload_disk_document(
                    vault_dir,
                    &mut self.vault,
                    path,
                    OpenDiskDocument {
                        doc: &mut col.doc,
                        modified: &mut col.modified,
                        dirty: col.dirty,
                        external_conflict: &mut col.external_conflict,
                    },
                    |_| {
                        read_collection_with_sha(vault_dir, path)
                            .map(|(doc, modified, _, _, sha)| (doc, modified, sha))
                    },
                    |doc| doc.serialize_pretty().ok(),
                )
            }
        };
        if deleted || needs_unlock {
            self.split.right = None;
            self.split.active_pane = SplitPane::Left;
        }
    }

    pub(super) fn force_reload_split_pane_from_disk(&mut self) -> Result<(), String> {
        let Some(content) = &self.split.right else {
            return Ok(());
        };
        let Some(path) = content.path().map(str::to_owned) else {
            return Ok(());
        };
        let result = match content {
            SplitContent::Note(_) => {
                self.read_note_for_reload(&path)
                    .map(|(doc, modified, sha)| {
                        if let Some(SplitContent::Note(n)) = &mut self.split.right {
                            n.doc = doc;
                            n.modified = modified;
                            n.dirty = false;
                            n.external_conflict = false;
                            n.last_edit_at = None;
                        }
                        sha
                    })
            }
            SplitContent::Collection(_) => read_collection_with_sha(&self.config.vault_dir, &path)
                .map(|(doc, modified, _, _, sha)| {
                    if let Some(SplitContent::Collection(c)) = &mut self.split.right {
                        c.doc = doc;
                        c.modified = modified;
                        c.dirty = false;
                        c.external_conflict = false;
                        c.last_edit_at = None;
                    }
                    sha
                }),
        };
        match result {
            Ok(sha) => {
                self.set_doc_baseline_sha(&path, sha);
                Ok(())
            }
            Err(e) => {
                self.push_toast(e.clone(), ToastKind::Error);
                Err(e)
            }
        }
    }

    pub(super) fn insert_markdown_into_split_note(&mut self, ctx: &egui::Context, md: &str) {
        use crate::ui::markdown_editor;
        let Some(SplitContent::Note(n)) = &mut self.split.right else {
            return;
        };
        let id = crate::ui::editor_view::editor_pane_id("right");
        let body = &mut n.doc.body;
        let len = body.chars().count();
        let pos = markdown_editor::get_global_cursor_char(ctx, id)
            .or_else(|| {
                egui::TextEdit::load_state(ctx, id)?
                    .cursor
                    .char_range()
                    .map(|r| r.primary.index.0)
            })
            .unwrap_or(len)
            .min(len);
        markdown_editor::record_doc_undo_checkpoint(ctx, id, body, pos);
        let byte = body.char_indices().nth(pos).map_or(body.len(), |(i, _)| i);
        body.insert_str(byte, md);
        let end = pos + md.chars().count();
        markdown_editor::sync_doc_undo_after_mutation(ctx, id, body, end);
        markdown_editor::set_global_cursor_char(ctx, id, end);
        ctx.data_mut(|d| d.insert_temp(id.with("pending_restore_cursor"), end));
        n.dirty = true;
        n.last_edit_at = Some(Instant::now());
        self.save_split_pane();
        ctx.request_repaint();
    }

    pub(super) fn save_split_pane(&mut self) {
        let _ = self.save_split_pane_guarded(false);
    }

    pub(super) fn save_split_pane_guarded(
        &mut self,
        force_overwrite_shown: bool,
    ) -> Result<(), super::FlushFailureReason> {
        let Some(content) = self.split.right.as_ref() else {
            return Ok(());
        };
        let Some(path) = content.path().map(str::to_owned) else {
            return Ok(());
        };
        if !content.is_dirty() && !content.has_external_conflict() {
            return Ok(());
        }
        if content.has_external_conflict() && !force_overwrite_shown {
            return Err(super::FlushFailureReason::Conflict);
        }
        match self.verify_safe_to_overwrite(&path, force_overwrite_shown) {
            Ok(()) => {}
            Err(super::FlushFailureReason::Conflict) => {
                if let Some(content) = self.split.right.as_mut() {
                    match content {
                        SplitContent::Note(n) => n.external_conflict = true,
                        SplitContent::Collection(c) => c.external_conflict = true,
                    }
                }
                return Err(super::FlushFailureReason::Conflict);
            }
            Err(super::FlushFailureReason::DiskReadError(e)) => {
                self.push_toast(e.clone(), ToastKind::Error);
                return Err(super::FlushFailureReason::DiskReadError(e));
            }
            Err(reason) => return Err(reason),
        }
        let Some(content) = self.split.right.as_mut() else {
            return Ok(());
        };
        let (saved_path, sha, caches);
        match content {
            SplitContent::Note(n) => {
                if !n.dirty {
                    return Ok(());
                }
                if krono_core::path::is_encrypted_note(&n.path) {
                    let Some(pw) = self
                        .vault_crypto
                        .master_password()
                        .map(|pw| zeroize::Zeroizing::new(pw.to_owned()))
                    else {
                        self.push_toast_with_key(
                            strings(self.config.language).toast_encrypted_locked_save,
                            ToastKind::Error,
                            "enc_locked_save",
                            None,
                        );
                        return Err(super::FlushFailureReason::LockedVault);
                    };
                    let doc_clone = n.doc.clone();
                    let path_clone = n.path.clone();
                    match self.save_encrypted_note_doc_with_sha(&path_clone, &doc_clone, &pw) {
                        Ok((modified, _, blob_sha)) => {
                            if let Some(SplitContent::Note(ref mut n2)) = self.split.right {
                                n2.modified = modified;
                                n2.dirty = false;
                                n2.external_conflict = false;
                                n2.last_edit_at = None;
                            }
                            self.on_local_commit(LocalCommit::with_baseline(
                                &path_clone,
                                blob_sha,
                                DirtyCaches::NOTE_CONTENT_SAVE,
                            ));
                        }
                        Err(e) => {
                            self.push_toast(e.clone(), ToastKind::Error);
                            return Err(super::FlushFailureReason::WriteError(e));
                        }
                    }
                    return Ok(());
                }
                let _write_guard = self.watcher.scoped_write_for([n.path.clone()]);
                match save_note(&self.config.vault_dir, &n.path, &n.doc) {
                    Ok((modified, size)) => {
                        let blob_sha =
                            crate::storage::vault::compute_text_blob_sha(&n.doc.serialize());
                        (saved_path, sha, caches) =
                            (n.path.clone(), blob_sha, DirtyCaches::NOTE_CONTENT_SAVE);
                        n.modified = modified;
                        n.dirty = false;
                        n.external_conflict = false;
                        n.last_edit_at = None;
                        let _ = self.index.upsert_note(&n.path, &n.doc, modified, size);
                    }
                    Err(e) => {
                        self.push_toast(e.clone(), ToastKind::Error);
                        return Err(super::FlushFailureReason::WriteError(e));
                    }
                }
            }
            SplitContent::Collection(c) => {
                if !c.dirty {
                    return Ok(());
                }
                let Some(ref path) = c.path else {
                    return Ok(());
                };
                let _write_guard = self.watcher.scoped_write_for([path.clone()]);
                match save_collection(&self.config.vault_dir, path, &c.doc) {
                    Ok((modified, size)) => {
                        let blob_sha = crate::storage::vault::compute_text_blob_sha(
                            &c.doc.serialize_pretty().unwrap_or_default(),
                        );
                        (saved_path, sha, caches) =
                            (path.clone(), blob_sha, DirtyCaches::COLLECTION_SAVE);
                        c.modified = modified;
                        c.dirty = false;
                        c.external_conflict = false;
                        c.last_edit_at = None;
                        let kind = VaultFileKind::from_path(path).unwrap_or(VaultFileKind::Board);
                        let _ = self
                            .index
                            .upsert_collection(path, kind, &c.doc, modified, size);
                    }
                    Err(e) => {
                        self.push_toast(e.clone(), ToastKind::Error);
                        return Err(super::FlushFailureReason::WriteError(e));
                    }
                }
            }
        }
        let prev_md_sha = self.vault.open_doc_saved_shas.get(&saved_path).cloned();
        self.on_local_commit(LocalCommit::with_baseline(&saved_path, sha.clone(), caches));
        if let Some(SplitContent::Note(n)) = &self.split.right {
            if n.doc
                .frontmatter
                .extra_lines
                .iter()
                .any(|(key, _)| key.trim().eq_ignore_ascii_case("storyboard"))
            {
                self.sync_linked_storyboard_from_note(
                    &saved_path,
                    &n.doc.clone(),
                    prev_md_sha.as_deref(),
                    &sha,
                );
            }
        }
        Ok(())
    }

    fn action_matches_split_document(&self, target_path: &str, action: &UiAction) -> bool {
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
                matches!(&self.split.right, Some(SplitContent::Note(n)) if n.path == target_path)
            }
            UiAction::Collection(_) => {
                matches!(&self.split.right, Some(SplitContent::Collection(c)) if c.path.as_deref() == Some(target_path))
            }
            _ => false,
        }
    }

    pub(super) fn handle_right_pane_actions(
        &mut self,
        ctx: &egui::Context,
        actions: Vec<UiAction>,
    ) {
        let mut forward = Vec::new();
        for act in actions {
            let act = match act {
                UiAction::Bound { target, action } => {
                    if target.pane != ActionPane::SplitRight
                        || !action.is_document_scoped()
                        || !self.action_matches_split_document(&target.path, &action)
                    {
                        continue;
                    }
                    *action
                }
                other => other,
            };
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
                UiAction::Note(NoteAction::PickImageForEditor) => {
                    if let Some(SplitContent::Note(n)) = &self.split.right {
                        let target = super::ImagePickTarget::Editor {
                            pane: ActionPane::SplitRight,
                            path: n.path.clone(),
                        };
                        self.spawn_image_picker(ctx, target);
                    }
                }
                UiAction::Vault(VaultAction::ExternalReloadFromDisk) => {
                    let _ = self.force_reload_split_pane_from_disk();
                }
                UiAction::Vault(VaultAction::ExternalKeepMine) => {
                    let _ = self.save_split_pane_guarded(true);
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
                            if let Some(pw) = self
                                .vault_crypto
                                .master_password()
                                .map(|pw| zeroize::Zeroizing::new(pw.to_owned()))
                            {
                                self.save_encrypted_note_doc(&copy_rel, &doc, &pw)
                                    .map(|(m, s)| (m, s, true))
                            } else {
                                Err(strings(self.config.language)
                                    .toast_encrypted_locked_save
                                    .to_string())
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
                                let _ = self.force_reload_split_pane_from_disk();
                                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                            }
                            Err(e) => self.push_toast(e, ToastKind::Error),
                        }
                    }
                }
                UiAction::Collection(CollectionAction::CollectionExternalReload) => {
                    let _ = self.force_reload_split_pane_from_disk();
                }
                UiAction::Collection(CollectionAction::CollectionExternalKeepMine) => {
                    let _ = self.save_split_pane_guarded(true);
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
                                let _ = self.force_reload_split_pane_from_disk();
                                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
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
                // Unsupported edits belong exclusively to the right document.
                other if other.is_document_scoped() => continue,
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
    fn bound_split_action_drops_when_split_path_changed_or_closed() {
        crate::app::actions::with_action_app(|app, ctx| {
            app.open_in_split(NavTarget::Note("right.md".into()));
            let dirty = UiAction::from(ShellAction::MarkDirty)
                .bind_to_document(ActionPane::SplitRight, "right.md");
            app.handle_right_pane_actions(
                ctx,
                vec![NoteAction::OpenNote("b.md".into()).into(), dirty.clone()],
            );
            assert!(
                matches!(&app.split.right,Some(SplitContent::Note(n)) if n.path == "b.md" && !n.dirty)
            );
            app.close_split();
            app.handle_actions(ctx, vec![dirty]);
            assert!(app.split.right.is_none() && !app.note.dirty);
        });
    }

    #[test]
    fn bound_split_unsupported_edit_never_leaks_to_main_pane() {
        crate::app::actions::with_action_app(|app, ctx| {
            app.open_in_split(NavTarget::Note("right.md".into()));
            let before = app.note.current_doc.body.clone();
            let extract = UiAction::from(NoteAction::ExtractSelectionToNote {
                start_char: 0,
                end_char: 4,
            });
            app.handle_actions(
                ctx,
                vec![extract
                    .clone()
                    .bind_to_document(ActionPane::SplitRight, "right.md")],
            );
            app.handle_right_pane_actions(ctx, vec![extract]);
            assert_eq!(app.note.current_doc.body, before);
            assert_eq!(app.note.selected_path.as_deref(), Some("a.md"));
            assert!(!app.note.dirty);
        });
    }

    #[test]
    fn bound_split_mark_dirty_and_toggle_task_only_affect_matching_right_note() {
        crate::app::actions::with_action_app(|app, ctx| {
            app.open_in_split(NavTarget::Note("right.md".into()));
            app.handle_actions(
                ctx,
                vec![UiAction::from(ShellAction::MarkDirty)
                    .bind_to_document(ActionPane::SplitRight, "right.md")],
            );
            assert!(matches!(&app.split.right,Some(SplitContent::Note(n)) if n.dirty));
            app.handle_actions(
                ctx,
                vec![UiAction::from(TaskAction::ToggleTask(0))
                    .bind_to_document(ActionPane::SplitRight, "right.md")],
            );
            assert!(
                matches!(&app.split.right,Some(SplitContent::Note(n)) if n.doc.body.contains("[x]"))
            );
            assert!(!app.note.dirty && app.note.current_doc.body.contains("[ ]"));
        });
    }

    #[test]
    fn async_image_pick_ignores_stale_path_or_vault_epoch_and_routes_split_right_to_right_pane() {
        crate::app::actions::with_action_app(|app, ctx| {
            app.open_in_split(NavTarget::Note("right.md".into()));
            app.split.active_pane = SplitPane::Right;
            app.view_mode = ViewMode::Collection;
            let target = app.active_image_target().unwrap();
            let epoch = app.watcher.vault_epoch();
            let src = app.config.vault_dir.join("pic.png");
            std::fs::write(
                &src,
                crate::ui::image_cache::encode_rgba_to_png(1, 1, &[255; 4]).unwrap(),
            )
            .unwrap();
            let before = app.note.current_doc.body.clone();
            let rev = app.input.save_revision;
            for (path, e) in [
                ("b.md", epoch),
                ("right.md", epoch.wrapping_add(1)),
                ("right.md", epoch),
            ] {
                let (tx, rx) = std::sync::mpsc::channel();
                tx.send(Some(src.clone())).unwrap();
                let pick = super::super::ImagePickTarget::Editor {
                    pane: ActionPane::SplitRight,
                    path: path.into(),
                };
                let valid = pick == target && e == epoch;
                app.pending_image_pick = Some((pick, e, rx));
                app.poll_background_events(ctx);
                assert_eq!(app.config.vault_dir.join("assets/pic.png").exists(), valid);
                assert_eq!(app.input.save_revision > rev, valid);
                assert_eq!(app.note.current_doc.body, before);
            }
            assert!(
                std::fs::read_to_string(app.config.vault_dir.join("right.md"))
                    .unwrap()
                    .contains("![")
            );
        });
    }

    #[test]
    fn split_and_main_reload_preserve_dirty_and_conflict_when_disk_read_fails() {
        crate::app::actions::with_action_app(|app, ctx| {
            app.open_in_split(NavTarget::Note("right.md".into()));
            app.note.dirty = true;
            app.note.external_conflict = true;
            if let Some(SplitContent::Note(n)) = &mut app.split.right {
                n.dirty = true;
                n.external_conflict = true;
            }
            for p in ["a.md", "right.md"] {
                std::fs::remove_file(app.config.vault_dir.join(p)).unwrap();
            }
            app.handle_vault_action(ctx, VaultAction::ExternalReloadFromDisk);
            app.handle_right_pane_actions(ctx, vec![VaultAction::ExternalReloadFromDisk.into()]);
            assert!(
                app.note.dirty
                    && app.note.external_conflict
                    && app.note.current_doc.body.contains("task")
            );
            assert!(
                matches!(&app.split.right, Some(SplitContent::Note(n)) if n.dirty && n.external_conflict && n.doc.body.contains("task"))
            );
            // A locked encrypted reload must also keep the unsaved buffers intact.
            app.note.selected_path = Some("locked.md.enc".into());
            if let Some(SplitContent::Note(n)) = &mut app.split.right {
                n.path = "right.md.enc".into();
            }
            app.handle_vault_action(ctx, VaultAction::ExternalReloadFromDisk);
            assert!(app.force_reload_split_pane_from_disk().is_err());
            assert!(app.note.dirty && app.note.external_conflict);
            assert!(
                matches!(&app.split.right, Some(SplitContent::Note(n)) if n.dirty && n.external_conflict)
            );
            app.active_collection.path = Some("missing.board".into());
            app.active_collection.dirty = true;
            app.active_collection.external_conflict = true;
            app.handle_collection_action(ctx, CollectionAction::CollectionExternalReload);
            assert!(app.active_collection.dirty && app.active_collection.external_conflict);
            app.active_canvas.path = Some("missing.canvas".into());
            app.active_canvas.dirty = true;
            app.active_canvas.external_conflict = true;
            app.handle_canvas_action(ctx, crate::ui::CanvasAction::CanvasExternalReload);
            assert!(app.active_canvas.dirty && app.active_canvas.external_conflict);
            app.split.right = Some(SplitContent::Collection(Box::new(std::mem::take(
                &mut app.active_collection,
            ))));
            assert!(app.force_reload_split_pane_from_disk().is_err());
            let right = app.split.right.as_ref().unwrap();
            assert!(right.is_dirty() && right.has_external_conflict());
        });
    }

    #[test]
    fn canvas_can_host_the_left_split_pane() {
        assert!(split_capable(ViewMode::Canvas));
        assert!(split_capable(ViewMode::Editor));
        assert!(split_capable(ViewMode::Collection));
        assert!(!split_capable(ViewMode::Graph));
        assert!(!split_capable(ViewMode::Settings));
    }
}
