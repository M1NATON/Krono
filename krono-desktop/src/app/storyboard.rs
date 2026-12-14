use super::{split::SplitContent, DirtyCaches, KronoApp, LocalCommit};
use crate::i18n::{strings, Lang};
use crate::storage::vault::{
    compute_text_blob_sha, create_note_with_tags, create_storyboard, delete_note, read_storyboard,
    read_storyboard_with_sha, save_storyboard,
};
use crate::storage::vault::{
    create_storyboard_with_template, full_vault_path, import_image_asset, read_note_with_sha,
    save_note,
};
use crate::ui::{components::ToastKind, NavTarget, StoryboardAction, ViewMode};
use krono_core::note::NoteDocument;
use krono_core::path::{unique_note_path, validate_vault_path};
use krono_core::path::{unique_vault_path, vault_file_stem, VaultFileKind};
use krono_core::storyboard::{
    apply_editable_markdown, shot_completion_counts, storyboard_content_json, to_editable_markdown,
    StoryboardDoc, StoryboardTemplate,
};
use krono_core::storyboard::{
    dominant_shot_kind, effective_scene_duration, export_to_markdown, total_duration_sec,
};
use std::collections::HashSet;
use std::time::Instant;

fn backlink(note: &NoteDocument) -> Option<&str> {
    note.frontmatter
        .extra_lines
        .iter()
        .find(|(key, _)| key.trim().eq_ignore_ascii_case("storyboard"))
        .map(|(_, path)| path.trim())
}
impl KronoApp {
    fn sync_warning(&self) -> String {
        strings(self.config.language).sb_conflict.into()
    }
    fn linked_path(&self, path: &str, kind: VaultFileKind) -> Result<std::path::PathBuf, String> {
        let (clean, actual) = validate_vault_path(path)?;
        if clean != path || actual != kind {
            return Err(self.sync_warning());
        }
        let full = full_vault_path(&self.config.vault_dir, path)?;
        let root = self
            .config
            .vault_dir
            .canonicalize()
            .map_err(|e| e.to_string())?;
        let parent = full
            .parent()
            .ok_or_else(|| self.sync_warning())?
            .canonicalize()
            .map_err(|e| e.to_string())?;
        if !parent.starts_with(root) || full.is_symlink() {
            return Err(self.sync_warning());
        }
        Ok(full)
    }
    fn linked_note_busy(&self, path: &str) -> bool {
        (self.note.selected_path.as_deref() == Some(path)
            && (self.note.dirty || self.note.external_conflict))
            || matches!(&self.split.right,Some(SplitContent::Note(n)) if n.path==path&&(n.dirty||n.external_conflict))
    }
    fn verify_unmodified_disk_target(&self, path: &str, sha: &str) -> Result<(), String> {
        if self.vault.conflict_disk_shas.contains_key(path)
            || self
                .vault
                .open_doc_saved_shas
                .get(path)
                .is_some_and(|saved| saved != sha)
            || !matches!(super::read_disk_file_state(&self.config.vault_dir, path)?, super::DiskFileState::Present {blob_sha, ..} if blob_sha == sha)
        {
            return Err(self.sync_warning());
        }
        Ok(())
    }
    fn persist_pair(
        &mut self,
        sb: &str,
        mut doc: StoryboardDoc,
        disk_sha: &str,
        md_sha: &str,
    ) -> Result<(), String> {
        doc.linked_md_sha = Some(md_sha.into());
        doc.linked_sb_content_sha = Some(compute_text_blob_sha(&storyboard_content_json(&doc)?));
        let new_sha = compute_text_blob_sha(&doc.serialize_pretty()?);
        let _guard = self.watcher.scoped_write_for([sb.to_owned()]);
        self.verify_unmodified_disk_target(sb, disk_sha)?;
        let active = self.active_storyboard.path.as_deref() == Some(sb);
        if new_sha != disk_sha {
            let (time, size) = save_storyboard(&self.config.vault_dir, sb, &doc)?;
            let failed = self.index.upsert_storyboard(sb, &doc, time, size).err();
            self.on_local_commit(LocalCommit::with_baseline(
                sb,
                new_sha,
                DirtyCaches::CANVAS_SAVE,
            ));
            if let Some(e) = failed {
                self.push_toast(e, ToastKind::Error);
                self.schedule_index_recovery(vec![sb.into()]);
            }
            self.active_storyboard.library_cache.remove(sb);
            if active {
                self.active_storyboard.modified = time;
            }
        }
        if active {
            self.active_storyboard.linked_md_sha = doc.linked_md_sha.clone();
            // Autosave can confirm a pair during a live edit. Keep the original scene snapshot.
            if let Some(base) = &mut self.active_storyboard.md_base_doc {
                base.linked_md_path.clone_from(&doc.linked_md_path);
                base.linked_md_sha.clone_from(&doc.linked_md_sha);
                base.linked_sb_content_sha
                    .clone_from(&doc.linked_sb_content_sha);
            }
            self.active_storyboard.doc = doc;
        }
        Ok(())
    }

    fn sync_storyboard_to_linked_markdown(&mut self, create: bool) -> Result<(), String> {
        let Some(path) = self.active_storyboard.doc.linked_md_path.clone() else {
            return Ok(());
        };
        let sb = self
            .active_storyboard
            .path
            .clone()
            .ok_or_else(|| self.sync_warning())?;
        let full = self.linked_path(&path, VaultFileKind::Markdown)?;
        let sb_sha = self
            .vault
            .open_doc_saved_shas
            .get(&sb)
            .cloned()
            .ok_or_else(|| self.sync_warning())?;
        self.verify_unmodified_disk_target(&sb, &sb_sha)?;
        if self.linked_note_busy(&path) {
            return Err(self.sync_warning());
        }
        let (mut note, old_sha, mut modified) = if create {
            if full.try_exists().map_err(|e| e.to_string())? {
                return Err(self.sync_warning());
            }
            (NoteDocument::default(), None, 0)
        } else {
            let (note, modified, _, sha) = read_note_with_sha(&self.config.vault_dir, &path)?;
            if backlink(&note) != Some(&sb) {
                return Err(self.sync_warning());
            }
            if self.active_storyboard.doc.linked_md_sha.as_deref() != Some(sha.as_str()) {
                return Err(self.sync_warning());
            }
            self.verify_unmodified_disk_target(&path, &sha)?;
            (note, Some(sha), modified)
        };
        if backlink(&note).is_none() {
            note.frontmatter
                .extra_lines
                .push(("storyboard".into(), sb.clone()));
        }
        note.frontmatter.title = self.active_storyboard.doc.title.clone();
        note.body = to_editable_markdown(&self.active_storyboard.doc);
        let sha = compute_text_blob_sha(&note.serialize());
        let mut index_failed = false;
        if old_sha.as_ref() != Some(&sha) {
            let _guard = self.watcher.scoped_write_for([path.clone()]);
            if let Some(old) = old_sha {
                self.verify_unmodified_disk_target(&path, &old)?;
            } else if full.try_exists().map_err(|e| e.to_string())? {
                return Err(self.sync_warning());
            }
            let (time, size) = save_note(&self.config.vault_dir, &path, &note)?;
            modified = time;
            if let Err(e) = self.index.upsert_note(&path, &note, time, size) {
                index_failed = true;
                self.push_toast(e, ToastKind::Error);
            }
            self.on_local_commit(LocalCommit::with_baseline(
                &path,
                sha.clone(),
                DirtyCaches::NOTE_CONTENT_SAVE,
            ));
        }
        let result = self.persist_pair(&sb, self.active_storyboard.doc.clone(), &sb_sha, &sha);
        if index_failed {
            self.schedule_index_recovery(vec![path.clone()]);
        }
        if self.note.selected_path.as_deref() == Some(&path) {
            self.note.current_doc = note.clone();
            self.note.current_modified = modified;
            self.refresh_document_derivations();
        }
        if let Some(SplitContent::Note(n)) = &mut self.split.right {
            if n.path == path {
                n.doc = note;
                n.modified = modified;
            }
        }
        result
    }

    pub(super) fn sync_linked_storyboard_from_note(
        &mut self,
        path: &str,
        note: &NoteDocument,
        prev_md_sha: Option<&str>,
        new_md_sha: &str,
    ) {
        if let Err(e) = self.apply_linked_note(path, note, prev_md_sha, new_md_sha, false) {
            self.push_toast(e, ToastKind::Info);
        }
    }
    fn apply_linked_note(
        &mut self,
        path: &str,
        note: &NoteDocument,
        prev_md_sha: Option<&str>,
        new_md_sha: &str,
        force_pull: bool,
    ) -> Result<(), String> {
        let Some(sb) = backlink(note) else {
            return Ok(());
        };
        self.linked_path(path, VaultFileKind::Markdown)?;
        self.linked_path(sb, VaultFileKind::Storyboard)?;
        let active = self.active_storyboard.path.as_deref() == Some(sb);
        if active
            && (self.active_storyboard.dirty
                || self.active_storyboard.external_conflict
                || self.active_storyboard.md_draft_dirty)
        {
            return Err(self.sync_warning());
        }
        let (mut doc, _, _, sha) = read_storyboard_with_sha(&self.config.vault_dir, sb)?;
        if doc.linked_md_path.as_deref().is_some_and(|old| old != path) {
            return Err(self.sync_warning());
        }
        if !force_pull {
            let content_sha = compute_text_blob_sha(&storyboard_content_json(&doc)?);
            let confirmed = doc.linked_md_sha.as_deref();
            if doc.linked_sb_content_sha.as_ref() != Some(&content_sha)
                || confirmed.is_none()
                || (confirmed != prev_md_sha && confirmed != Some(new_md_sha))
            {
                return Err(self.sync_warning());
            }
        }
        apply_editable_markdown(&mut doc, &note.body)?;
        doc.linked_md_path = Some(path.into());
        self.persist_pair(sb, doc, &sha, new_md_sha)?;
        if active {
            self.active_storyboard.sync_md_draft_from_doc();
        }
        Ok(())
    }
    fn pull_linked(&mut self) -> Result<(), String> {
        let path = self
            .active_storyboard
            .doc
            .linked_md_path
            .clone()
            .ok_or_else(|| self.sync_warning())?;
        self.linked_path(&path, VaultFileKind::Markdown)?;
        if self.linked_note_busy(&path) {
            return Err(self.sync_warning());
        }
        let (note, modified, _, sha) = read_note_with_sha(&self.config.vault_dir, &path)?;
        if backlink(&note) != self.active_storyboard.path.as_deref() {
            return Err(self.sync_warning());
        }
        self.apply_linked_note(&path, &note, None, &sha, true)?;
        self.set_doc_baseline_sha(&path, sha);
        if self.note.selected_path.as_deref() == Some(&path) {
            self.note.current_doc = note.clone();
            self.note.current_modified = modified;
            self.refresh_document_derivations();
        }
        if let Some(SplitContent::Note(n)) = &mut self.split.right {
            if n.path == path {
                n.doc = note;
                n.modified = modified;
            }
        }
        Ok(())
    }
    fn open_linked(&mut self, split: bool) -> Result<(), String> {
        let sb = self
            .active_storyboard
            .path
            .clone()
            .ok_or_else(|| self.sync_warning())?;
        self.linked_path(&sb, VaultFileKind::Storyboard)?;
        if self.active_storyboard.dirty {
            self.save_current_storyboard_guarded(false)
                .map_err(|_| self.sync_warning())?;
        }
        self.verify_safe_to_overwrite(&sb, false)
            .map_err(|_| self.sync_warning())?;
        let existing = self.active_storyboard.doc.linked_md_path.clone();
        let mut missing = true;
        if let Some(path) = &existing {
            missing = !self
                .linked_path(path, VaultFileKind::Markdown)?
                .try_exists()
                .map_err(|e| e.to_string())?;
            if self.linked_note_busy(path) {
                return Err(self.sync_warning());
            }
        }
        if missing {
            let folder = sb.rsplit_once('/').map(|(dir, _)| dir);
            let mut paths = self.existing_paths_set();
            let path = loop {
                let p = unique_note_path(folder, vault_file_stem(&sb), &paths);
                if !self
                    .linked_path(&p, VaultFileKind::Markdown)?
                    .try_exists()
                    .map_err(|e| e.to_string())?
                {
                    break p;
                }
                if !paths.insert(p) {
                    return Err(self.sync_warning());
                }
            };
            self.active_storyboard.doc.linked_md_path = Some(path);
            if let Err(e) = self.sync_storyboard_to_linked_markdown(true) {
                self.active_storyboard.doc.linked_md_path = existing;
                return Err(e);
            }
        } else {
            self.sync_storyboard_to_linked_markdown(false)?;
        }
        let path = self
            .active_storyboard
            .doc
            .linked_md_path
            .clone()
            .ok_or_else(|| self.sync_warning())?;
        if split {
            self.open_in_split(NavTarget::Note(path));
        } else {
            self.open_note(&path);
        }
        Ok(())
    }
    fn set_shot_image(&mut self, scene_idx: usize, shot_idx: usize, pick: bool) {
        let image = if pick {
            let Some(file) = rfd::FileDialog::new()
                .add_filter("PNG/JPEG/WebP/GIF", &["png", "jpg", "jpeg", "webp", "gif"])
                .pick_file()
            else {
                return;
            };
            let _guard = self.watcher.scoped_write();
            match import_image_asset(&self.config.vault_dir, &file, &self.existing_paths_set()) {
                Ok((path, _, _, _)) => Some(path),
                Err(e) => {
                    self.push_toast(e, ToastKind::Error);
                    return;
                }
            }
        } else {
            None
        };
        if let Some(shot) = self
            .active_storyboard
            .doc
            .scenes
            .get_mut(scene_idx)
            .and_then(|s| s.shots.get_mut(shot_idx))
        {
            shot.image_path = image;
            self.active_storyboard.dirty = true;
            self.active_storyboard.last_edit_at = Some(Instant::now());
        }
    }

    pub(crate) fn open_storyboard(&mut self, rel_path: &str) {
        if self.active_storyboard.path.as_deref() == Some(rel_path) {
            self.focus_storyboard(rel_path);
            return;
        }
        if !self.ensure_flushed_or_toast() {
            return;
        }
        match read_storyboard_with_sha(&self.config.vault_dir, rel_path) {
            Ok((doc, modified, _, blob_sha)) => {
                self.active_storyboard.path = Some(rel_path.to_string());
                self.active_storyboard.linked_md_sha = doc.linked_md_sha.clone();
                self.active_storyboard.doc = doc;
                self.active_storyboard.modified = modified;
                self.active_storyboard.dirty = false;
                self.active_storyboard.last_edit_at = None;
                self.active_storyboard.external_conflict = false;
                self.set_doc_baseline_sha(rel_path, blob_sha);
                self.active_storyboard.reset_transient();
                self.focus_storyboard(rel_path);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    fn focus_storyboard(&mut self, rel_path: &str) {
        self.expand_parents(rel_path);
        if self.view_mode != ViewMode::Storyboard {
            self.input.view_anim_at = Some(Instant::now());
        }
        self.view_mode = ViewMode::Storyboard;
        self.previous_view_mode = ViewMode::Storyboard;
        self.responsive.last_notes_tab_mode = ViewMode::Storyboard;
        self.responsive.last_notes_showing_list = false;
        self.record_nav(NavTarget::Storyboard(rel_path.to_string()));
    }

    pub(super) fn save_current_storyboard(&mut self) {
        let _ = self.save_current_storyboard_guarded(false);
    }

    pub(super) fn save_current_storyboard_guarded(
        &mut self,
        force_overwrite_shown: bool,
    ) -> Result<(), super::FlushFailureReason> {
        let Some(rel_path) = self.active_storyboard.path.clone() else {
            return Ok(());
        };
        if self.active_storyboard.external_conflict && !force_overwrite_shown {
            return Err(super::FlushFailureReason::Conflict);
        }
        match self.verify_safe_to_overwrite(&rel_path, force_overwrite_shown) {
            Ok(()) => {}
            Err(super::FlushFailureReason::Conflict) => {
                self.active_storyboard.external_conflict = true;
                return Err(super::FlushFailureReason::Conflict);
            }
            Err(super::FlushFailureReason::DiskReadError(e)) => {
                self.push_toast(e.clone(), ToastKind::Error);
                return Err(super::FlushFailureReason::DiskReadError(e));
            }
            Err(r) => return Err(r),
        }
        if self.active_storyboard.doc.title.trim().is_empty() {
            let stem = vault_file_stem(&rel_path).to_string();
            self.active_storyboard.doc.title = if stem.is_empty() {
                "Untitled".to_string()
            } else {
                stem
            };
        }
        let serialized = self
            .active_storyboard
            .doc
            .serialize_pretty()
            .map_err(super::FlushFailureReason::WriteError)?;
        let blob_sha = compute_text_blob_sha(&serialized);
        if self.vault.open_doc_saved_shas.get(&rel_path) == Some(&blob_sha)
            && !force_overwrite_shown
        {
            self.active_storyboard.dirty = false;
            self.active_storyboard.last_edit_at = None;
            if let Err(e) = self.sync_storyboard_to_linked_markdown(false) {
                self.push_toast(e, ToastKind::Info);
            }
            return Ok(());
        }
        let _write_guard = self.watcher.scoped_write_for([rel_path.clone()]);
        let (modified, size) = match save_storyboard(
            &self.config.vault_dir,
            &rel_path,
            &self.active_storyboard.doc,
        ) {
            Ok(result) => result,
            Err(e) => {
                self.push_toast(e.clone(), ToastKind::Error);
                return Err(super::FlushFailureReason::WriteError(e));
            }
        };
        self.active_storyboard.modified = modified;
        self.active_storyboard.dirty = false;
        self.active_storyboard.external_conflict = false;
        self.active_storyboard.last_edit_at = None;
        self.active_storyboard.library_cache.remove(&rel_path);

        let mut index_failed = false;
        if let Err(e) =
            self.index
                .upsert_storyboard(&rel_path, &self.active_storyboard.doc, modified, size)
        {
            index_failed = true;
            eprintln!("failed to index storyboard {rel_path}: {e}");
            self.push_toast(e.to_string(), ToastKind::Error);
        }
        self.on_local_commit(LocalCommit::with_baseline(
            &rel_path,
            blob_sha,
            DirtyCaches::CANVAS_SAVE,
        ));
        if let Err(e) = self.sync_storyboard_to_linked_markdown(false) {
            self.push_toast(e, ToastKind::Info);
        }
        if index_failed {
            self.schedule_index_recovery(vec![rel_path]);
        }
        Ok(())
    }
    pub(super) fn create_new_storyboard(&mut self) {
        self.create_from_template(StoryboardTemplate::Blank);
    }
    fn create_from_template(&mut self, template: StoryboardTemplate) {
        if !self.ensure_flushed_or_toast() {
            return;
        }
        let is_ru = self.config.language == Lang::Ru;
        let folder = if is_ru { "Сценарии" } else { "Scripts" };
        let base_title = if is_ru {
            "Новый сценарий"
        } else {
            "New Script"
        };
        let raw_path = format!("{folder}/{base_title}");
        let existing = self.existing_paths_set();
        let _write_guard = self.watcher.scoped_write();
        let created = if template == StoryboardTemplate::Blank {
            create_storyboard(&self.config.vault_dir, &raw_path, is_ru, &existing)
        } else {
            create_storyboard_with_template(
                &self.config.vault_dir,
                &raw_path,
                template,
                is_ru,
                &existing,
            )
        };
        match created {
            Ok((rel_path, doc, modified, size)) => {
                let mut index_failed = false;
                if let Err(e) = self
                    .index
                    .upsert_storyboard(&rel_path, &doc, modified, size)
                {
                    index_failed = true;
                    self.push_toast(e, ToastKind::Error);
                }
                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                if index_failed {
                    self.schedule_index_recovery(vec![rel_path.clone()]);
                }
                self.open_storyboard(&rel_path);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn duplicate_storyboard(&mut self, rel_path: &str) {
        let _ = self.flush_unsaved_documents();
        match read_storyboard(&self.config.vault_dir, rel_path) {
            Ok((mut doc, _, _)) => {
                let folder = rel_path.rsplit_once('/').map(|(d, _)| d);
                let suffix = if self.config.language == Lang::Ru {
                    " (Копия)"
                } else {
                    " (Copy)"
                };
                let copy_title = format!("{}{}", doc.title.trim(), suffix);
                doc.title = copy_title.clone();
                doc.linked_md_path = None;
                doc.linked_md_sha = None;
                doc.linked_sb_content_sha = None;
                let existing = self.existing_paths_set();
                let new_path = unique_vault_path(
                    folder,
                    &copy_title,
                    VaultFileKind::Storyboard.extension(),
                    &existing,
                );
                let _write_guard = self.watcher.scoped_write();
                match save_storyboard(&self.config.vault_dir, &new_path, &doc) {
                    Ok((modified, size)) => {
                        let mut index_failed = false;
                        if let Err(e) = self
                            .index
                            .upsert_storyboard(&new_path, &doc, modified, size)
                        {
                            index_failed = true;
                            self.push_toast(e, ToastKind::Error);
                        }
                        self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                        if index_failed {
                            self.schedule_index_recovery(vec![new_path.clone()]);
                        }
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                }
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn delete_storyboard(&mut self, rel_path: &str) {
        let _ = self.flush_unsaved_documents();
        let _write_guard = self.watcher.scoped_write();
        match delete_note(&self.config.vault_dir, rel_path) {
            Ok(_) => {
                let _ = self.index.remove_collection(rel_path);
                self.active_storyboard.library_cache.remove(rel_path);
                if self.active_storyboard.path.as_deref() == Some(rel_path) {
                    self.active_storyboard.path = None;
                    self.active_storyboard.dirty = false;
                    self.active_storyboard.reset_transient();
                }
                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                let msg = strings(self.config.language)
                    .toast_moved_to_trash
                    .to_string();
                self.push_toast(msg, ToastKind::Info);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn export_active_storyboard_to_markdown(&mut self) {
        if self.active_storyboard.dirty {
            self.save_current_storyboard();
        }
        let Some(sb_path) = self.active_storyboard.path.clone() else {
            return;
        };
        let md_body = export_to_markdown(&self.active_storyboard.doc);
        let base_title = if self.active_storyboard.doc.title.trim().is_empty() {
            vault_file_stem(&sb_path).to_string()
        } else {
            self.active_storyboard.doc.title.trim().to_string()
        };
        let folder = sb_path.rsplit_once('/').map(|(d, _)| d.to_string());
        let raw_path = match folder {
            Some(dir) if !dir.is_empty() => format!("{dir}/{base_title}"),
            _ => base_title.clone(),
        };
        let existing = self.existing_paths_set();
        let _write_guard = self.watcher.scoped_write();
        match create_note_with_tags(
            &self.config.vault_dir,
            &raw_path,
            None,
            Vec::new(),
            &md_body,
            &existing,
        ) {
            Ok((rel_path, doc, modified, size)) => {
                let mut index_failed = false;
                if let Err(e) = self.index.upsert_note(&rel_path, &doc, modified, size) {
                    index_failed = true;
                    self.push_toast(e, ToastKind::Error);
                }
                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                if index_failed {
                    self.schedule_index_recovery(vec![rel_path.clone()]);
                }
                self.open_note(&rel_path);
                let msg = strings(self.config.language).sb_exported_toast.to_string();
                self.push_toast(msg, ToastKind::Success);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn handle_storyboard_action(&mut self, action: StoryboardAction) {
        match action {
            StoryboardAction::OpenStoryboard(path) => self.open_storyboard(&path),
            StoryboardAction::CreateStoryboard => self.create_new_storyboard(),
            StoryboardAction::CreateStoryboardFromTemplate(t) => self.create_from_template(t),
            StoryboardAction::PickShotImage {
                scene_idx,
                shot_idx,
            } => self.set_shot_image(scene_idx, shot_idx, true),
            StoryboardAction::ClearShotImage {
                scene_idx,
                shot_idx,
            } => self.set_shot_image(scene_idx, shot_idx, false),
            StoryboardAction::SyncOrOpenLinkedMarkdown
            | StoryboardAction::OpenLinkedMarkdownInSplit
            | StoryboardAction::PullLinkedMarkdown => {
                let result = match action {
                    StoryboardAction::PullLinkedMarkdown => self.pull_linked(),
                    _ => self.open_linked(matches!(
                        action,
                        StoryboardAction::OpenLinkedMarkdownInSplit
                    )),
                };
                match result {
                    Ok(()) => self.push_toast(
                        strings(self.config.language).sb_synced.to_string(),
                        ToastKind::Success,
                    ),
                    Err(e) => self.push_toast(e, ToastKind::Info),
                }
            }
            StoryboardAction::BackToLibrary => {
                if !self.ensure_flushed_or_toast() {
                    return;
                }
                self.active_storyboard.path = None;
                self.active_storyboard.reset_transient();
            }
            StoryboardAction::DuplicateStoryboard(path) => self.duplicate_storyboard(&path),
            StoryboardAction::DeleteStoryboard(path) => self.delete_storyboard(&path),
            StoryboardAction::MarkStoryboardDirty => {
                self.active_storyboard.dirty = true;
                self.active_storyboard.last_edit_at = Some(Instant::now());
            }
            StoryboardAction::ExportStoryboardToMarkdown => {
                self.export_active_storyboard_to_markdown();
            }
        }
    }

    pub(super) fn ensure_storyboard_library_summaries(&mut self) {
        let active_paths: HashSet<&str> = self
            .vault
            .collections
            .iter()
            .filter(|c| c.kind == VaultFileKind::Storyboard)
            .map(|c| c.path.as_str())
            .collect();
        self.active_storyboard
            .library_cache
            .retain(|path, _| active_paths.contains(path.as_str()));

        for sb in self
            .vault
            .collections
            .iter()
            .filter(|c| c.kind == VaultFileKind::Storyboard)
        {
            if self
                .active_storyboard
                .library_cache
                .get(&sb.path)
                .is_some_and(|(m, _)| *m == sb.modified)
            {
                continue;
            }
            let summary =
                read_storyboard(&self.config.vault_dir, &sb.path)
                    .ok()
                    .map(|(doc, _, _)| {
                        let preview = doc
                            .scenes
                            .iter()
                            .find_map(|sc| {
                                let sp = sc.speech.trim();
                                if !sp.is_empty() {
                                    Some(sp.to_string())
                                } else if !sc.title.trim().is_empty() {
                                    Some(sc.title.trim().to_string())
                                } else {
                                    None
                                }
                            })
                            .unwrap_or_default();
                        let rhythm = doc
                            .scenes
                            .iter()
                            .map(|sc| {
                                (
                                    dominant_shot_kind(sc),
                                    effective_scene_duration(sc, doc.wpm).max(3),
                                )
                            })
                            .collect();
                        let (shots_done, shots_total) = shot_completion_counts(&doc);
                        crate::ui::storyboard::state::StoryboardCardSummary {
                            stage: doc.brief.stage,
                            target_sec: doc.brief.target_sec,
                            linked_md_path: doc.linked_md_path.clone(),
                            shots_done,
                            shots_total,
                            total_sec: total_duration_sec(&doc),
                            scene_count: doc.scenes.len(),
                            preview,
                            rhythm,
                        }
                    });
            self.active_storyboard
                .library_cache
                .insert(sb.path.clone(), (sb.modified, summary));
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn test_board() -> (KronoApp, std::path::PathBuf, String) {
        let dir = std::env::temp_dir().join(format!(
            "krono_storyboard_{:?}_{}_{}",
            std::thread::current().id(),
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = KronoApp::new_for_test(dir.clone());
        app.handle_storyboard_action(StoryboardAction::CreateStoryboardFromTemplate(
            StoryboardTemplate::YouTubeEssay,
        ));
        let sb = app.active_storyboard.path.clone().unwrap();
        (app, dir, sb)
    }

    #[test]
    fn reopening_preserves_unsaved_document_and_draft() {
        let (mut app, dir, sb) = test_board();
        let other = "Scripts/other.storyboard.json".to_string();
        save_storyboard(&dir, &other, &StoryboardDoc::new("Other Board", false)).unwrap();
        app.active_storyboard.doc.title = "Unsaved".into();
        app.active_storyboard.dirty = true;
        app.active_storyboard.md_draft = "## Broken\n- **[A".into();
        app.active_storyboard.md_draft_dirty = true;
        app.open_storyboard(&sb);
        assert!(app.active_storyboard.dirty);
        assert_eq!(app.active_storyboard.doc.title, "Unsaved");
        // Switching to a real existing second storyboard must also be blocked while md_draft_dirty.
        app.open_storyboard(&other);
        assert!(app.active_storyboard.md_draft_dirty);
        assert_eq!(app.active_storyboard.md_draft, "## Broken\n- **[A");
        assert_eq!(app.active_storyboard.path, Some(sb));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn rejected_push_blocks_stale_save_until_explicit_pull() {
        let (mut app, dir, sb) = test_board();
        app.open_linked(false).unwrap();
        let stamp = app
            .active_storyboard
            .doc
            .linked_sb_content_sha
            .clone()
            .unwrap();
        app.note.current_doc.body.push_str("\nStale edit");
        app.note.dirty = true;
        app.active_storyboard.doc.title = "New board".into();
        app.active_storyboard.dirty = true;
        app.save_current_storyboard_guarded(false).unwrap();
        let newer = read_storyboard(&dir, &sb).unwrap().0;
        assert_eq!(newer.title, "New board");
        assert_ne!(
            compute_text_blob_sha(&storyboard_content_json(&newer).unwrap()),
            stamp
        );
        assert_eq!(newer.linked_sb_content_sha, Some(stamp));
        app.save_current_note_guarded(false, false).unwrap();
        assert_eq!(read_storyboard(&dir, &sb).unwrap().0, newer);
        app.pull_linked().unwrap();
        assert!(app
            .active_storyboard
            .doc
            .search_text()
            .contains("Stale edit"));
        app.note.current_doc.body.push_str("\nFresh edit");
        app.note.dirty = true;
        app.save_current_note_guarded(false, false).unwrap();
        assert!(read_storyboard(&dir, &sb)
            .unwrap()
            .0
            .search_text()
            .contains("Fresh edit"));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn external_edit_of_closed_board_is_never_adopted() {
        let (mut app, dir, sb) = test_board();
        app.open_linked(false).unwrap();
        app.active_storyboard.path = None;
        app.vault.open_doc_saved_shas.remove(&sb);
        let mut external = read_storyboard(&dir, &sb).unwrap().0;
        external.title = "External".into();
        save_storyboard(&dir, &sb, &external).unwrap();
        app.note.current_doc.body.push_str("\nStale edit");
        app.note.dirty = true;
        app.save_current_note_guarded(false, false).unwrap();
        assert_eq!(read_storyboard(&dir, &sb).unwrap().0, external);
        assert!(!app.vault.open_doc_saved_shas.contains_key(&sb));
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn failed_upsert_schedules_post_commit_recovery() {
        let (mut app, dir, sb) = test_board();
        app.index.exec_test_sql("CREATE TRIGGER fail_storyboard BEFORE INSERT ON collections BEGIN SELECT RAISE(ABORT, 'forced failure'); END;").unwrap();
        app.active_storyboard.doc.title = "Saved despite index failure".into();
        app.active_storyboard.dirty = true;
        app.save_current_storyboard_guarded(false).unwrap();
        let start = Instant::now();
        let result = loop {
            if let Some(result) = app
                .index_refresh_worker
                .poll()
                .into_iter()
                .find(|r| r.hinted_paths.contains(&sb))
            {
                break result;
            }
            assert!(start.elapsed().as_secs() < 5, "missing recovery job");
            std::thread::sleep(std::time::Duration::from_millis(10));
        };
        assert!(result.force_full_hash_check && !result.reload_active_docs);
        assert_eq!(result.base_mutation_seq, app.index.mutation_seq());
        assert!(result.result.is_ok());
        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn linked_markdown_roundtrip() {
        let (mut app, dir, sb) = test_board();
        let sc = &mut app.active_storyboard.doc.scenes[0];
        sc.shots[0].image_path = Some("assets/test.png".into());
        sc.speech = "Before".into();
        app.active_storyboard.dirty = true;
        app.handle_storyboard_action(StoryboardAction::SyncOrOpenLinkedMarkdown);
        let md = app.active_storyboard.doc.linked_md_path.clone().unwrap();
        assert_eq!(app.note.selected_path.as_ref(), Some(&md));
        let note = &mut app.note.current_doc;
        assert_eq!(backlink(note), Some(sb.as_str()));
        note.frontmatter.tags = vec!["video".into()];
        note.frontmatter.status = Some(krono_core::note::NoteStatus::Done);
        note.frontmatter.pinned = true;
        note.frontmatter
            .extra_lines
            .push(("creator".into(), "Test".into()));
        let preamble = "First [[Topic]]\n\nSecond\n\n- one\n- two";
        note.body = note
            .body
            .replacen("## ", &format!("{preamble}\n\n## "), 1)
            .replacen("[ ]", "[x]", 1)
            .replace("Before", "- **[B-roll]** New shot\n\nAfter");
        app.note.dirty = true;
        app.save_current_note_guarded(false, false).unwrap();
        let (d, _, _) = read_storyboard(&dir, &sb).unwrap();
        assert_eq!(d, app.active_storyboard.doc);
        assert_eq!(d.scenes[0].speech, "After");
        assert!(d.scenes[0].shots[0].done);
        assert_eq!(d.scenes[0].shots.len(), 2);
        assert_eq!(
            d.scenes[0].shots[0].image_path.as_deref(),
            Some("assets/test.png")
        );
        app.active_storyboard.doc.scenes[0].speech = "Updated".into();
        app.active_storyboard.dirty = true;
        app.save_current_storyboard_guarded(false).unwrap();
        let (note, _, _, sha) = read_note_with_sha(&dir, &md).unwrap();
        assert!(note.body.contains("Updated"));
        assert_eq!(d.md_preamble, preamble);
        assert!(note.body.contains(preamble));
        assert_eq!(note.frontmatter.tags, ["video"]);
        assert!(note.frontmatter.pinned);
        assert_eq!(
            note.frontmatter.status,
            Some(krono_core::note::NoteStatus::Done)
        );
        assert!(note
            .frontmatter
            .extra_lines
            .contains(&("creator".into(), "Test".into())));
        let rev = app.input.save_revision;
        app.save_current_storyboard_guarded(false).unwrap();
        assert_eq!(rev, app.input.save_revision);
        assert_eq!(read_note_with_sha(&dir, &md).unwrap().3, sha);
        app.active_storyboard.dirty = true;
        app.active_storyboard.doc.title = "Board change".into();
        app.note.current_doc.body = app.note.current_doc.body.replace("Updated", "Note change");
        app.note.dirty = true;
        app.save_current_note_guarded(false, false).unwrap();
        app.save_current_storyboard_guarded(false).unwrap();
        assert!(read_note_with_sha(&dir, &md)
            .unwrap()
            .0
            .body
            .contains("Note change"));
        app.pull_linked().unwrap();
        assert_eq!(app.active_storyboard.doc.scenes[0].speech, "Note change");
        app.open_storyboard(&sb);
        assert!(app.active_storyboard.linked_md_sha.is_some());
        app.note.selected_path = None;
        app.open_in_split(NavTarget::Note(md.clone()));
        let Some(SplitContent::Note(right)) = &mut app.split.right else {
            panic!("expected split note")
        };
        right.doc.body = right.doc.body.replace("Note change", "Split change");
        right.dirty = true;
        app.save_split_pane_guarded(false).unwrap();
        assert_eq!(app.active_storyboard.doc.scenes[0].speech, "Split change");
        assert_eq!(
            read_storyboard(&dir, &sb).unwrap().0,
            app.active_storyboard.doc
        );
        assert!(app
            .linked_path("../script.md", VaultFileKind::Markdown)
            .is_err());
        assert!(app
            .linked_path("script.md.enc", VaultFileKind::Markdown)
            .is_err());
        // Close the linked MD note and externally edit it while keeping a valid backlink.
        app.note.selected_path = None;
        app.split.right = None;
        app.vault.open_doc_saved_shas.remove(&md);
        let (mut ext_note, _, _, _) = read_note_with_sha(&dir, &md).unwrap();
        ext_note.frontmatter.title = "External Frontmatter Title".into();
        ext_note.body.push_str("\nExternal note edit");
        save_note(&dir, &md, &ext_note).unwrap();
        let ext_raw = std::fs::read_to_string(dir.join(&md)).unwrap();
        app.active_storyboard.doc.title = "Change".into();
        app.active_storyboard.dirty = true;
        app.save_current_storyboard_guarded(false).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(&md)).unwrap(), ext_raw);

        // Legacy board missing linked_md_sha must also fail closed even when MD body matches the exact saved doc (only frontmatter changed).
        app.active_storyboard.doc.linked_md_sha = None;
        app.active_storyboard.linked_md_sha = None;
        app.active_storyboard.doc.title = "Push Attempt".into();
        let (mut legacy_note, _, _, _) = read_note_with_sha(&dir, &md).unwrap();
        legacy_note.body = to_editable_markdown(&app.active_storyboard.doc);
        legacy_note.frontmatter.title = "External Legacy Title".into();
        save_note(&dir, &md, &legacy_note).unwrap();
        let legacy_raw = std::fs::read_to_string(dir.join(&md)).unwrap();
        app.active_storyboard.dirty = true;
        app.save_current_storyboard_guarded(false).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join(&md)).unwrap(), legacy_raw);

        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn external_reload_updates_md_base_doc_when_clean_and_conflicts_when_md_draft_dirty() {
        let (mut app, dir, sb) = test_board();
        let mut external = read_storyboard(&dir, &sb).unwrap().0;
        external.title = "External Reload Title".into();
        external.scenes[0].speech = "From disk".into();
        save_storyboard(&dir, &sb, &external).unwrap();

        // Clean reload must refresh doc, md_draft, AND md_base_doc together.
        app.reload_active_documents_from_disk(|p| p == sb);
        assert_eq!(app.active_storyboard.doc.title, "External Reload Title");
        assert!(app.active_storyboard.md_draft.contains("From disk"));
        assert_eq!(
            app.active_storyboard
                .md_base_doc
                .as_ref()
                .map(|d| d.title.as_str()),
            Some("External Reload Title")
        );

        // Dirty Live MD draft must NOT be overwritten by external reload; external_conflict must be set.
        app.active_storyboard.md_draft = "## Broken\n- **[A".into();
        app.active_storyboard.md_draft_dirty = true;
        external.title = "Second External Change".into();
        save_storyboard(&dir, &sb, &external).unwrap();
        app.reload_active_documents_from_disk(|p| p == sb);
        assert!(app.active_storyboard.external_conflict);
        assert!(app.active_storyboard.md_draft_dirty);
        assert_eq!(app.active_storyboard.doc.title, "External Reload Title");
        assert_eq!(app.active_storyboard.md_draft, "## Broken\n- **[A");

        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn create_duplicate_and_export_schedule_index_recovery_on_upsert_failure() {
        let (mut app, dir, sb) = test_board();
        let wait_recovery = |app: &mut KronoApp, expected: &str| {
            let start = Instant::now();
            loop {
                if let Some(res) = app
                    .index_refresh_worker
                    .poll()
                    .into_iter()
                    .find(|r| r.hinted_paths.iter().any(|p| p == expected))
                {
                    assert!(res.force_full_hash_check && !res.reload_active_docs);
                    assert_eq!(res.base_mutation_seq, app.index.mutation_seq());
                    return;
                }
                assert!(
                    start.elapsed().as_secs() < 5,
                    "missing recovery for {expected}; sb={sb}; toasts={:?}",
                    app.modals
                        .toasts
                        .iter()
                        .map(|t| &t.message)
                        .collect::<Vec<_>>()
                );
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        };

        // Fail collections upsert -> duplicate_storyboard + create_from_template must schedule recovery.
        app.index
            .exec_test_sql("CREATE TRIGGER fail_col BEFORE INSERT ON collections BEGIN SELECT RAISE(ABORT, 'forced'); END;")
            .unwrap();
        app.duplicate_storyboard(&sb);
        let folder = sb.rsplit_once('/').map(|(d, _)| d).unwrap();
        let dup_path = dir
            .join(folder)
            .read_dir()
            .unwrap()
            .filter_map(|e| e.ok())
            .map(|e| format!("{folder}/{}", e.file_name().to_string_lossy()))
            .find(|p| p.ends_with(".storyboard.json") && p != &sb)
            .unwrap();
        wait_recovery(&mut app, &dup_path);

        app.create_from_template(StoryboardTemplate::Blank);
        let created_path = app.active_storyboard.path.clone().unwrap();
        assert_ne!(created_path, sb);
        wait_recovery(&mut app, &created_path);

        // Fail notes upsert -> export_active_storyboard_to_markdown must schedule recovery.
        app.index
            .exec_test_sql("CREATE TRIGGER fail_notes BEFORE INSERT ON notes BEGIN SELECT RAISE(ABORT, 'forced'); END;")
            .unwrap();
        app.export_active_storyboard_to_markdown();
        let exported_path = app.note.selected_path.clone().unwrap();
        wait_recovery(&mut app, &exported_path);

        drop(app);
        let _ = std::fs::remove_dir_all(dir);
    }
}
