use super::KronoApp;
use crate::i18n::{strings, Lang};
use crate::storage::vault::{
    full_vault_path, import_image_file_to_assets, read_canvas, read_collection, read_note,
    read_storyboard,
};
use crate::sync::{
    secrets::load_github_token,
    updater::{UpdateApplyOutcome, UpdateEvent},
    worker::SyncEvent,
};
use crate::ui::{
    components::ToastKind, image_cache::image_dimensions_from_bytes, SettingsTab, SyncAction,
    ViewMode,
};
use eframe::egui;
use krono_core::{
    crypto::decrypt_note_str,
    note::NoteDocument,
    path::{is_encrypted_note, vault_file_stem},
};
use std::{fs, path::Path, sync::mpsc};
use zeroize::Zeroize;

use crate::sync::secrets::delete_github_token;
use crate::sync::secrets::save_github_token;

#[derive(Debug, PartialEq)]
pub(super) enum EncryptedReloadOutcome {
    KeepDirtyConflict,
    Updated { doc: NoteDocument, modified: i64 },
    DeletedOnDisk,
    NeedsUnlock,
}

pub(super) fn reload_encrypted_note_from_disk(
    vault_dir: &Path,
    rel_path: &str,
    is_dirty: bool,
    master_password: Option<&str>,
) -> EncryptedReloadOutcome {
    if is_dirty {
        return EncryptedReloadOutcome::KeepDirtyConflict;
    }
    let Ok(full) = full_vault_path(vault_dir, rel_path) else {
        return EncryptedReloadOutcome::DeletedOnDisk;
    };
    if !full.exists() {
        return EncryptedReloadOutcome::DeletedOnDisk;
    }
    let Some(pw) = master_password else {
        return EncryptedReloadOutcome::NeedsUnlock;
    };
    let Ok(raw) = fs::read_to_string(&full) else {
        return EncryptedReloadOutcome::NeedsUnlock;
    };
    let Ok(plain) = decrypt_note_str(&raw, pw) else {
        return EncryptedReloadOutcome::NeedsUnlock;
    };
    let doc = NoteDocument::parse(&plain, vault_file_stem(rel_path));
    let modified = fs::metadata(&full)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    EncryptedReloadOutcome::Updated { doc, modified }
}

impl KronoApp {
    pub(super) fn trigger_sync(&mut self, ctx: &egui::Context) {
        self.flush_unsaved_documents();
        self.last_local_save_at = None;
        if !self
            .config
            .is_github_configured(self.settings_ui.has_saved_github_token)
        {
            if self.view_mode != ViewMode::Settings {
                self.previous_view_mode = self.view_mode;
            }
            self.view_mode = ViewMode::Settings;
            self.settings_ui.tab = SettingsTab::GitHub;
            let s = strings(self.config.language);
            self.push_toast(s.sync_not_configured, ToastKind::Info);
            return;
        }
        let token = match load_github_token() {
            Ok(Some(t)) => t,
            Ok(None) => {
                self.settings_ui.has_saved_github_token = false;
                let s = strings(self.config.language);
                self.push_toast(s.gh_token_missing_toast, ToastKind::Info);
                self.view_mode = ViewMode::Settings;
                self.settings_ui.tab = SettingsTab::GitHub;
                return;
            }
            Err(e) => {
                self.push_toast(e, ToastKind::Error);
                return;
            }
        };
        let base_hashes =
            crate::sync::github::reconcile_sync_checkpoint(&self.config.vault_dir, &mut self.index);
        self.sync_worker.start_sync(
            crate::sync::worker::SyncRequest {
                vault_dir: self.config.vault_dir.clone(),
                base_hashes,
                repo: self.config.github_repo.clone(),
                branch: self.config.github_branch.clone(),
                token,
                lang: self.config.language,
            },
            ctx.clone(),
        );
    }

    pub(super) fn poll_background_events(&mut self, ctx: &egui::Context) {
        if let Some((target, rx)) = self.pending_image_pick.take() {
            match rx.try_recv() {
                Ok(Some(src_path)) => {
                    let existing = self.existing_paths_set();
                    let _write_guard = self.watcher.scoped_write();
                    match import_image_file_to_assets(&self.config.vault_dir, &src_path, &existing)
                    {
                        Ok((rel_path, bytes, modified, size)) => {
                            let dims = image_dimensions_from_bytes(&bytes);
                            self.handle_imported_image(
                                ctx, target, rel_path, &bytes, modified, size, dims, 0,
                            );
                        }
                        Err(e) => self.push_toast(e, ToastKind::Error),
                    }
                }
                Ok(None) | Err(mpsc::TryRecvError::Disconnected) => {}
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending_image_pick = Some((target, rx));
                }
            }
        }
        if let Some(rx) = self.pending_export.take() {
            match rx.try_recv() {
                Ok(Ok(msg)) => self.push_toast(msg, ToastKind::Success),
                Ok(Err(err)) => self.push_toast(err, ToastKind::Error),
                Err(mpsc::TryRecvError::Disconnected) => {}
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending_export = Some(rx);
                }
            }
        }
        if self.watcher.poll_changed() {
            if let Ok(report) = self.index.sync_from_disk(&self.config.vault_dir) {
                if !report.is_empty() {
                    self.image_cache.invalidate_stat_checks();
                    self.reload_index_caches();
                    if self
                        .selected_path
                        .as_deref()
                        .is_some_and(|sel| report.touches(sel))
                    {
                        self.reload_selected_note_from_disk();
                    }
                    if let Some(col_path) = self.active_collection.path.clone() {
                        if report.touches(&col_path) {
                            if self.active_collection.dirty {
                                self.active_collection.external_conflict = true;
                            } else if let Ok((doc, modified, _, _)) =
                                read_collection(&self.config.vault_dir, &col_path)
                            {
                                self.active_collection.doc = doc;
                                self.active_collection.modified = modified;
                                self.active_collection.external_conflict = false;
                            } else {
                                self.active_collection.path = None;
                                if self.view_mode == ViewMode::Collection {
                                    self.view_mode = ViewMode::Editor;
                                }
                            }
                        }
                    }
                    if let Some(canvas_path) = self.active_canvas.path.clone() {
                        if report.touches(&canvas_path) {
                            if self.active_canvas.dirty {
                                self.active_canvas.external_conflict = true;
                            } else if let Ok((doc, modified, _)) =
                                read_canvas(&self.config.vault_dir, &canvas_path)
                            {
                                self.active_canvas.doc = doc;
                                self.active_canvas.modified = modified;
                                self.active_canvas.external_conflict = false;
                            } else {
                                self.active_canvas.path = None;
                                if self.view_mode == ViewMode::Canvas {
                                    self.view_mode = ViewMode::Editor;
                                }
                            }
                        }
                    }
                    if let Some(sb_path) = self.active_storyboard.path.clone() {
                        if report.touches(&sb_path) {
                            if self.active_storyboard.dirty {
                                self.active_storyboard.external_conflict = true;
                            } else if let Ok((doc, modified, _)) =
                                read_storyboard(&self.config.vault_dir, &sb_path)
                            {
                                self.active_storyboard.doc = doc;
                                self.active_storyboard.modified = modified;
                                self.active_storyboard.external_conflict = false;
                            } else {
                                self.active_storyboard.path = None;
                                if self.view_mode == ViewMode::Storyboard {
                                    self.view_mode = ViewMode::Editor;
                                }
                            }
                        }
                    }
                    if let Some(eng_path) = self.active_english.vocab_path.clone() {
                        if report.touches(&eng_path) {
                            if self.active_english.dirty {
                                self.active_english.external_conflict = true;
                            } else if let Ok(doc) = crate::storage::vault::read_english_vocab(
                                &self.config.vault_dir,
                                &eng_path,
                            ) {
                                self.active_english.doc = doc;
                                self.active_english.external_conflict = false;
                            }
                        }
                    }
                    if self
                        .split
                        .right
                        .as_ref()
                        .and_then(|r| r.path())
                        .is_some_and(|p| report.touches(p))
                    {
                        self.reload_split_pane_from_disk();
                    }
                    self.refresh_document_derivations();
                    self.refresh_embedded_boards();
                }
            }
        }

        for ev in self.sync_worker.poll() {
            match ev {
                SyncEvent::TestResult(Ok(info)) => {
                    let msg = match self.config.language {
                        Lang::Ru => format!(
                            "Подключено к {} ({}, ветка: {})",
                            info.full_name,
                            if info.private {
                                "приватный"
                            } else {
                                "публичный"
                            },
                            info.default_branch
                        ),
                        Lang::En => format!(
                            "Connected to {} ({}, default branch: {})",
                            info.full_name,
                            if info.private { "private" } else { "public" },
                            info.default_branch
                        ),
                    };
                    self.settings_ui.test_feedback = Some((true, msg.clone()));
                    self.push_toast(msg, ToastKind::Success);
                }
                SyncEvent::TestResult(Err(err)) => {
                    self.settings_ui.test_feedback = Some((false, err.clone()));
                    self.push_toast(err, ToastKind::Error);
                }
                SyncEvent::SyncResult(Ok(summary)) => {
                    self.watcher.mark_internal_change();
                    if self.index.save_sync_state(&summary.new_base_hashes).is_ok() {
                        crate::sync::github::clear_sync_checkpoint(&self.config.vault_dir);
                    }
                    let now = chrono::Utc::now().timestamp();
                    let _ = self.index.set_meta("last_sync_time", &now.to_string());
                    let _ = self.index.set_meta("last_sync_commit", &summary.head_sha);
                    self.sync_ui.last_sync_ts = Some(now);
                    self.sync_ui.last_sync_commit = Some(summary.head_sha.clone());

                    let _ = self.index.sync_from_disk(&self.config.vault_dir);
                    self.reload_index_caches();
                    self.reload_selected_note_from_disk();
                    if let Some(col_path) = self.active_collection.path.clone() {
                        if self.active_collection.dirty {
                            self.active_collection.external_conflict = true;
                        } else if let Ok((doc, modified, _, _)) =
                            read_collection(&self.config.vault_dir, &col_path)
                        {
                            self.active_collection.doc = doc;
                            self.active_collection.modified = modified;
                            self.active_collection.external_conflict = false;
                        } else {
                            self.active_collection.path = None;
                            if self.view_mode == ViewMode::Collection {
                                self.view_mode = ViewMode::Editor;
                            }
                        }
                    }
                    if let Some(canvas_path) = self.active_canvas.path.clone() {
                        if self.active_canvas.dirty {
                            self.active_canvas.external_conflict = true;
                        } else if let Ok((doc, modified, _)) =
                            read_canvas(&self.config.vault_dir, &canvas_path)
                        {
                            self.active_canvas.doc = doc;
                            self.active_canvas.modified = modified;
                            self.active_canvas.external_conflict = false;
                        } else {
                            self.active_canvas.path = None;
                            if self.view_mode == ViewMode::Canvas {
                                self.view_mode = ViewMode::Editor;
                            }
                        }
                    }
                    if let Some(sb_path) = self.active_storyboard.path.clone() {
                        if self.active_storyboard.dirty {
                            self.active_storyboard.external_conflict = true;
                        } else if let Ok((doc, modified, _)) =
                            read_storyboard(&self.config.vault_dir, &sb_path)
                        {
                            self.active_storyboard.doc = doc;
                            self.active_storyboard.modified = modified;
                            self.active_storyboard.external_conflict = false;
                        } else {
                            self.active_storyboard.path = None;
                            if self.view_mode == ViewMode::Storyboard {
                                self.view_mode = ViewMode::Editor;
                            }
                        }
                    }
                    if let Some(eng_path) = self.active_english.vocab_path.clone() {
                        if self.active_english.dirty {
                            self.active_english.external_conflict = true;
                        } else if let Ok(doc) = crate::storage::vault::read_english_vocab(
                            &self.config.vault_dir,
                            &eng_path,
                        ) {
                            self.active_english.doc = doc;
                            self.active_english.external_conflict = false;
                        }
                    }
                    self.reload_split_pane_from_disk();
                    self.refresh_document_derivations();
                    self.refresh_embedded_boards();
                    self.last_local_save_at = None;

                    let removed = summary.deleted_local + summary.deleted_remote;
                    let msg = match self.config.language {
                        Lang::Ru => format!(
                            "GitHub Sync: +{} / ↓{} / -{} · конфликты: {}",
                            summary.pushed,
                            summary.pulled,
                            removed,
                            summary.conflicts.len()
                        ),
                        Lang::En => format!(
                            "GitHub Sync: +{} / ↓{} / -{} · conflicts: {}",
                            summary.pushed,
                            summary.pulled,
                            removed,
                            summary.conflicts.len()
                        ),
                    };
                    let kind = if summary.conflicts.is_empty() {
                        ToastKind::Success
                    } else {
                        ToastKind::Info
                    };
                    self.settings_ui.test_feedback = Some((true, msg.clone()));
                    self.push_toast(msg, kind);
                }
                SyncEvent::SyncResult(Err(err)) => {
                    self.settings_ui.test_feedback = Some((false, err.clone()));
                    self.push_toast(err, ToastKind::Error);
                }
            }
        }

        for ev in self.update_worker.poll() {
            let s = strings(self.config.language);
            match ev {
                UpdateEvent::CheckFinished {
                    update: Ok(Some(upd)),
                    silent: _,
                } => {
                    let msg = format!("{}: {}", s.update_available_badge, upd.tag_name);
                    self.update_status_msg = None;
                    self.available_update = Some(*upd);
                    self.push_toast(msg, ToastKind::Info);
                }
                UpdateEvent::CheckFinished {
                    update: Ok(None),
                    silent,
                } => {
                    self.available_update = None;
                    self.update_status_msg = Some(s.update_up_to_date.to_string());
                    if !silent {
                        self.push_toast(s.update_up_to_date, ToastKind::Success);
                    }
                }
                UpdateEvent::CheckFinished {
                    update: Err(err),
                    silent,
                } => {
                    self.update_status_msg = Some(err.clone());
                    if !silent {
                        self.push_toast(err, ToastKind::Error);
                    }
                }
                UpdateEvent::InstallFinished(Ok(outcome)) => match outcome {
                    UpdateApplyOutcome::LaunchedInstallerExitApp(msg)
                    | UpdateApplyOutcome::ReplacedAppImageExitApp(msg) => {
                        self.push_toast(msg, ToastKind::Success);
                        self.flush_unsaved_documents();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                    UpdateApplyOutcome::OpenedPackage(msg) => {
                        self.update_status_msg = Some(msg.clone());
                        self.push_toast(msg, ToastKind::Success);
                    }
                },
                UpdateEvent::InstallFinished(Err(err)) => {
                    self.update_status_msg = Some(err.clone());
                    self.push_toast(err, ToastKind::Error);
                }
            }
        }
    }

    fn reload_selected_note_from_disk(&mut self) {
        let Some(sel) = self.selected_path.clone() else {
            return;
        };
        if is_encrypted_note(&sel) {
            let outcome = reload_encrypted_note_from_disk(
                &self.config.vault_dir,
                &sel,
                self.dirty,
                self.vault_crypto.master_password(),
            );
            match outcome {
                EncryptedReloadOutcome::KeepDirtyConflict => {
                    self.external_conflict_open_note = true;
                }
                EncryptedReloadOutcome::Updated { doc, modified } => {
                    if doc != self.current_doc {
                        self.current_doc = doc;
                    }
                    self.current_modified = modified;
                    self.external_conflict_open_note = false;
                    self.vault_crypto.locked_note_path = None;
                }
                EncryptedReloadOutcome::NeedsUnlock => {
                    self.current_doc.body.zeroize();
                    self.current_doc.frontmatter.title.zeroize();
                    self.current_doc = NoteDocument::default();
                    self.dirty = false;
                    self.external_conflict_open_note = false;
                    self.vault_crypto.locked_note_path = Some(sel.clone());
                    if self.vault_crypto.is_unlocked() {
                        self.open_unlock_modal(&sel);
                    }
                }
                EncryptedReloadOutcome::DeletedOnDisk => {
                    self.current_doc.body.zeroize();
                    self.current_doc.frontmatter.title.zeroize();
                    self.current_doc = NoteDocument::default();
                    self.dirty = false;
                    self.external_conflict_open_note = false;
                    self.vault_crypto.locked_note_path = None;
                    self.selected_path = None;
                    if let Some(first) = self.notes.first().map(|n| n.path.clone()) {
                        self.open_note(&first);
                    }
                }
            }
            return;
        }

        if self.dirty {
            self.external_conflict_open_note = true;
        } else if let Ok((doc, modified, _)) = read_note(&self.config.vault_dir, &sel) {
            if doc != self.current_doc {
                self.current_doc = doc;
            }
            self.current_modified = modified;
            self.external_conflict_open_note = false;
        } else {
            self.current_doc = NoteDocument::default();
            self.dirty = false;
            self.external_conflict_open_note = false;
            self.selected_path = None;
            if let Some(first) = self.notes.first().map(|n| n.path.clone()) {
                self.open_note(&first);
            }
        }
    }
}

impl KronoApp {
    pub(super) fn handle_sync_action(&mut self, ctx: &egui::Context, action: SyncAction) {
        match action {
            SyncAction::SyncNow => self.trigger_sync(ctx),
            SyncAction::TestGitHubConnection => {
                let _ = self.config.save();
                match load_github_token() {
                    Ok(Some(token)) => {
                        self.sync_worker.start_test(
                            self.config.github_repo.clone(),
                            token,
                            self.config.language,
                            ctx.clone(),
                        );
                    }
                    Ok(None) => {
                        self.settings_ui.has_saved_github_token = false;
                        let s = strings(self.config.language);
                        self.settings_ui.test_feedback =
                            Some((false, s.gh_token_missing_toast.to_string()));
                    }
                    Err(e) => {
                        self.settings_ui.test_feedback = Some((false, e));
                    }
                }
            }
            SyncAction::SaveGitHubToken => {
                let trimmed = self.settings_ui.token_draft.trim().to_string();
                if !trimmed.is_empty() {
                    match save_github_token(&trimmed) {
                        Ok(()) => {
                            self.settings_ui.token_draft.zeroize();
                            self.settings_ui.token_draft.clear();
                            self.settings_ui.has_saved_github_token = true;
                            self.settings_ui.token_replace_mode = false;
                            self.settings_ui.test_feedback = None;
                            self.reload_index_caches();
                            let s = strings(self.config.language);
                            self.push_toast(s.gh_token_saved_toast, ToastKind::Success);
                        }
                        Err(e) => {
                            self.push_toast(e, ToastKind::Error);
                        }
                    }
                }
            }
            SyncAction::DeleteGitHubToken => match delete_github_token() {
                Ok(()) => {
                    self.settings_ui.token_draft.zeroize();
                    self.settings_ui.token_draft.clear();
                    self.settings_ui.has_saved_github_token = false;
                    self.settings_ui.token_replace_mode = false;
                    self.settings_ui.test_feedback = None;
                    self.reload_index_caches();
                    let s = strings(self.config.language);
                    self.push_toast(s.gh_token_deleted_toast, ToastKind::Info);
                }
                Err(e) => {
                    self.push_toast(e, ToastKind::Error);
                }
            },
            SyncAction::SaveTmdbToken => {
                let trimmed = self.settings_ui.tmdb_token_draft.trim().to_string();
                if !trimmed.is_empty() {
                    match crate::sync::secrets::save_tmdb_token(&trimmed) {
                        Ok(()) => {
                            self.settings_ui.tmdb_token_draft.zeroize();
                            self.settings_ui.tmdb_token_draft.clear();
                            self.settings_ui.has_saved_tmdb_token = true;
                            self.settings_ui.tmdb_token_replace_mode = false;
                            let s = strings(self.config.language);
                            self.push_toast(s.tmdb_token_saved_toast, ToastKind::Success);
                        }
                        Err(e) => self.push_toast(e, ToastKind::Error),
                    }
                }
            }
            SyncAction::DeleteTmdbToken => match crate::sync::secrets::delete_tmdb_token() {
                Ok(()) => {
                    self.settings_ui.tmdb_token_draft.zeroize();
                    self.settings_ui.tmdb_token_draft.clear();
                    self.settings_ui.has_saved_tmdb_token = false;
                    self.settings_ui.tmdb_token_replace_mode = false;
                    let s = strings(self.config.language);
                    self.push_toast(s.tmdb_token_deleted_toast, ToastKind::Info);
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            },
            SyncAction::CheckForUpdates => {
                self.update_status_msg = None;
                self.update_worker.start_check(
                    self.config.include_prerelease_updates,
                    false,
                    self.config.language,
                    ctx.clone(),
                );
            }
            SyncAction::InstallUpdate => {
                if let Some(upd) = self.available_update.clone() {
                    self.flush_unsaved_documents();
                    self.update_worker
                        .start_install(upd, self.config.language, ctx.clone());
                }
            }
            SyncAction::LoadNoteHistory(path) => {
                self.request_note_history(&path);
            }
            SyncAction::SelectHistoryVersion { path, sha } => {
                self.request_history_version(&path, &sha);
            }
            SyncAction::RestoreHistoryVersion { path, content } => {
                self.restore_history_version(&path, &content);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use krono_core::crypto::encrypt_note_str;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SYNC_TEST_ID: AtomicU64 = AtomicU64::new(0);

    fn temp_vault_dir() -> std::path::PathBuf {
        let id = SYNC_TEST_ID.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("krono_sync_enc_test_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn encrypted_reload_updates_doc_with_valid_password() {
        let dir = temp_vault_dir();
        let mut doc = NoteDocument::default();
        doc.frontmatter.title = "Vault Secret".into();
        doc.body = "updated secret body\n".into();
        let enc = encrypt_note_str(&doc.serialize(), "pw-1").unwrap();
        fs::write(dir.join("secret.md.enc"), enc).unwrap();

        let res = reload_encrypted_note_from_disk(&dir, "secret.md.enc", false, Some("pw-1"));
        match res {
            EncryptedReloadOutcome::Updated { doc: loaded, .. } => {
                assert_eq!(loaded.frontmatter.title, "Vault Secret");
                assert_eq!(loaded.body, "updated secret body\n");
            }
            other => panic!("expected Updated, got {other:?}"),
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn encrypted_reload_requests_unlock_when_reencrypted_with_other_password() {
        let dir = temp_vault_dir();
        let enc = encrypt_note_str("# Secret\nnew\n", "other-pw").unwrap();
        fs::write(dir.join("secret.md.enc"), enc).unwrap();

        let res = reload_encrypted_note_from_disk(&dir, "secret.md.enc", false, Some("pw-1"));
        assert_eq!(res, EncryptedReloadOutcome::NeedsUnlock);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn encrypted_reload_marks_conflict_when_dirty() {
        let dir = temp_vault_dir();
        let res = reload_encrypted_note_from_disk(&dir, "secret.md.enc", true, Some("pw-1"));
        assert_eq!(res, EncryptedReloadOutcome::KeepDirtyConflict);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn encrypted_reload_detects_deleted_encrypted_file() {
        let dir = temp_vault_dir();
        let res = reload_encrypted_note_from_disk(&dir, "missing.md.enc", false, Some("pw-1"));
        assert_eq!(res, EncryptedReloadOutcome::DeletedOnDisk);
        let _ = fs::remove_dir_all(&dir);
    }
}
