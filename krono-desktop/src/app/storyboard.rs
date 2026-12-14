use super::{DirtyCaches, KronoApp, LocalCommit};
use crate::i18n::{strings, Lang};
use crate::storage::vault::{
    compute_text_blob_sha, create_note_with_tags, create_storyboard, delete_note, read_storyboard,
    read_storyboard_with_sha, save_storyboard,
};
use crate::ui::{components::ToastKind, NavTarget, StoryboardAction, ViewMode};
use krono_core::path::{unique_vault_path, vault_file_stem, VaultFileKind};
use krono_core::storyboard::{
    dominant_shot_kind, effective_scene_duration, export_to_markdown, total_duration_sec,
};
use std::collections::HashSet;
use std::time::Instant;

impl KronoApp {
    pub(crate) fn open_storyboard(&mut self, rel_path: &str) {
        if self.active_storyboard.path.as_deref() != Some(rel_path)
            && !self.ensure_flushed_or_toast()
        {
            return;
        }
        match read_storyboard_with_sha(&self.config.vault_dir, rel_path) {
            Ok((doc, modified, _, blob_sha)) => {
                self.active_storyboard.path = Some(rel_path.to_string());
                self.active_storyboard.doc = doc;
                self.active_storyboard.modified = modified;
                self.active_storyboard.dirty = false;
                self.active_storyboard.last_edit_at = None;
                self.active_storyboard.external_conflict = false;
                self.set_doc_baseline_sha(rel_path, blob_sha);
                self.active_storyboard.reset_transient();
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
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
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
        let blob_sha = compute_text_blob_sha(
            &self
                .active_storyboard
                .doc
                .serialize_pretty()
                .unwrap_or_default(),
        );
        if let Err(e) =
            self.index
                .upsert_storyboard(&rel_path, &self.active_storyboard.doc, modified, size)
        {
            eprintln!("failed to index storyboard {rel_path}: {e}");
            self.push_toast(e.to_string(), ToastKind::Error);
        }
        self.on_local_commit(LocalCommit::with_baseline(
            &rel_path,
            blob_sha,
            DirtyCaches::CANVAS_SAVE,
        ));
        Ok(())
    }
    pub(super) fn create_new_storyboard(&mut self) {
        let _ = self.flush_unsaved_documents();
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
        match create_storyboard(&self.config.vault_dir, &raw_path, is_ru, &existing) {
            Ok((rel_path, doc, modified, size)) => {
                let _ = self
                    .index
                    .upsert_storyboard(&rel_path, &doc, modified, size);
                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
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
                        let _ = self
                            .index
                            .upsert_storyboard(&new_path, &doc, modified, size);
                        self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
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
                let _ = self.index.upsert_note(&rel_path, &doc, modified, size);
                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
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
                        crate::ui::storyboard::state::StoryboardCardSummary {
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
