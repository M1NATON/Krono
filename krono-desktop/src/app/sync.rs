use super::{state::VaultCaches, KronoApp, PendingLocalSyncCommit};
use crate::i18n::{strings, Lang};
use crate::storage::{
    index::DiskSyncReport,
    vault::{
        full_vault_path, import_image_file_to_assets, read_canvas_with_sha,
        read_collection_with_sha, read_disk_file_state, read_english_vocab_strict,
        read_note_with_sha, read_storyboard_with_sha, DiskFileState,
    },
};
use crate::sync::{
    github::{
        canonical_sync_target_repo, clear_sync_checkpoint_for_target,
        reconcile_sync_checkpoint_for_target, try_reconcile_pending_checkpoint_for_target,
        write_sync_checkpoint_with_meta, CheckpointReconcileOutcome, SyncSummary,
    },
    secrets::load_github_token,
    updater::{UpdateApplyOutcome, UpdateEvent},
    worker::{SyncEvent, SyncOrigin, SyncRequest, SyncRequestIdentity},
};
use crate::ui::{
    components::ToastKind, image_cache::image_dimensions_from_bytes, SettingsTab, SyncAction,
    ViewMode,
};
use eframe::egui;
use krono_core::{
    crypto::decrypt_note_str,
    hash::{git_blob_sha1, normalize_lf_bytes},
    note::NoteDocument,
    path::{is_encrypted_note, vault_file_stem},
};
use std::{
    fs,
    path::Path,
    sync::mpsc,
    time::{Duration, Instant},
};
use zeroize::Zeroize;

use crate::sync::secrets::delete_github_token;
use crate::sync::secrets::save_github_token;

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum DiskConflictCheck {
    Unchanged { modified: i64 },
    Changed { modified: i64, new_sha: String },
    Deleted,
    ReadError(String),
}

pub(crate) fn check_disk_against_baseline(
    vault_dir: &Path,
    rel_path: &str,
    expected_sha: Option<&str>,
) -> DiskConflictCheck {
    match read_disk_file_state(vault_dir, rel_path) {
        Ok(DiskFileState::Present {
            modified, blob_sha, ..
        }) => {
            if expected_sha == Some(blob_sha.as_str()) {
                DiskConflictCheck::Unchanged { modified }
            } else {
                DiskConflictCheck::Changed {
                    modified,
                    new_sha: blob_sha,
                }
            }
        }
        Ok(DiskFileState::Missing) => DiskConflictCheck::Deleted,
        Err(err) => DiskConflictCheck::ReadError(err),
    }
}

pub(super) struct OpenDiskDocument<'a, T> {
    pub(super) doc: &'a mut T,
    pub(super) modified: &'a mut i64,
    pub(super) dirty: bool,
    pub(super) external_conflict: &'a mut bool,
}

// Returns true when a clean document was deleted and its caller should close it.
pub(super) fn reload_disk_document<T>(
    vault_dir: &Path,
    caches: &mut VaultCaches,
    path: &str,
    state: OpenDiskDocument<'_, T>,
    read: impl FnOnce(&mut T) -> Result<(T, i64, String), String>,
    serialize: impl FnOnce(&T) -> Option<String>,
) -> bool {
    let expected_sha = caches.open_doc_saved_shas.get(path).map(String::as_str);
    match check_disk_against_baseline(vault_dir, path, expected_sha) {
        DiskConflictCheck::Unchanged { modified } => {
            *state.modified = modified;
            *state.external_conflict = false;
            caches.conflict_disk_shas.remove(path);
        }
        DiskConflictCheck::Changed { modified, new_sha } if state.dirty => {
            // Legacy open/save paths may not have recorded a baseline yet.
            let matches_buffer = expected_sha.is_none()
                && serialize(state.doc).is_some_and(|text| {
                    git_blob_sha1(&normalize_lf_bytes(text.as_bytes())) == new_sha
                });
            if matches_buffer {
                *state.modified = modified;
                *state.external_conflict = false;
                caches.open_doc_saved_shas.insert(path.to_owned(), new_sha);
                caches.conflict_disk_shas.remove(path);
            } else if expected_sha.is_some() || *state.modified != modified {
                *state.external_conflict = true;
                caches
                    .conflict_disk_shas
                    .insert(path.to_owned(), Some(new_sha));
            }
        }
        DiskConflictCheck::Changed {
            modified: _,
            new_sha: _,
        } => match read(state.doc) {
            Ok((doc, read_modified, blob_sha)) => {
                *state.doc = doc;
                *state.modified = read_modified;
                *state.external_conflict = false;
                caches.open_doc_saved_shas.insert(path.to_owned(), blob_sha);
                caches.conflict_disk_shas.remove(path);
            }
            Err(err) => eprintln!("reload '{path}' failed: {err}"),
        },
        DiskConflictCheck::Deleted if state.dirty => {
            *state.external_conflict = true;
            caches.conflict_disk_shas.insert(path.to_owned(), None);
        }
        DiskConflictCheck::Deleted => {
            caches.open_doc_saved_shas.remove(path);
            caches.conflict_disk_shas.remove(path);
            return true;
        }
        DiskConflictCheck::ReadError(err) => eprintln!("reload '{path}' failed: {err}"),
    }
    false
}

pub(super) fn read_encrypted_note_for_reload(
    vault_dir: &Path,
    rel_path: &str,
    master_password: Option<&str>,
) -> Result<Option<NoteDocument>, String> {
    let full = full_vault_path(vault_dir, rel_path)?;
    let raw = fs::read_to_string(full).map_err(|e| e.to_string())?;
    Ok(master_password
        .and_then(|pw| decrypt_note_str(&raw, pw).ok())
        .map(|plain| NoteDocument::parse(&plain, vault_file_stem(rel_path))))
}

#[allow(dead_code)]
#[derive(Debug, PartialEq)]
pub(super) enum EncryptedReloadOutcome {
    KeepDirtyConflict,
    Updated { doc: NoteDocument, modified: i64 },
    DeletedOnDisk,
    NeedsUnlock,
}

#[allow(dead_code)]
pub(super) fn reload_encrypted_note_from_disk(
    vault_dir: &Path,
    rel_path: &str,
    is_dirty: bool,
    master_password: Option<&str>,
) -> EncryptedReloadOutcome {
    if is_dirty {
        return EncryptedReloadOutcome::KeepDirtyConflict;
    }
    let full = match full_vault_path(vault_dir, rel_path) {
        Ok(path) => path,
        Err(_) => return EncryptedReloadOutcome::DeletedOnDisk,
    };
    if !full.exists() {
        return EncryptedReloadOutcome::DeletedOnDisk;
    }
    let Some(password) = master_password else {
        return EncryptedReloadOutcome::NeedsUnlock;
    };
    let Ok(raw) = fs::read_to_string(&full) else {
        return EncryptedReloadOutcome::NeedsUnlock;
    };
    let Ok(plain) = decrypt_note_str(&raw, password) else {
        return EncryptedReloadOutcome::NeedsUnlock;
    };
    let modified = fs::metadata(full)
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    EncryptedReloadOutcome::Updated {
        doc: NoteDocument::parse(&plain, vault_file_stem(rel_path)),
        modified,
    }
}

fn matches_sync_target(
    identity: &SyncRequestIdentity,
    epoch: u64,
    repo: &str,
    branch: &str,
) -> bool {
    identity.vault_epoch == epoch && identity.repo == repo && identity.branch == branch
}

impl KronoApp {
    pub(super) fn trigger_sync(&mut self, ctx: &egui::Context) {
        let _ = self.trigger_sync_with_origin(ctx, SyncOrigin::Manual);
    }

    pub(super) fn trigger_sync_with_origin(
        &mut self,
        ctx: &egui::Context,
        origin: SyncOrigin,
    ) -> bool {
        if self.sync_worker.is_busy() {
            return false;
        }
        self.refresh_sync_vault_epoch();
        if self.has_pending_local_sync_reconcile() {
            if !self.try_reconcile_pending_local_sync() {
                if origin == SyncOrigin::Manual {
                    self.push_toast_with_key(
                        strings(self.config.language).sync_index_updating_status,
                        ToastKind::Info,
                        "sync_index_updating",
                        None,
                    );
                }
                return false;
            }
            if origin == SyncOrigin::Auto {
                return false;
            }
        }
        let outcome = self.flush_unsaved_documents();
        if !outcome.is_ok() {
            if origin == SyncOrigin::Manual {
                self.push_toast(
                    strings(self.config.language).toast_action_blocked_unsaved,
                    ToastKind::Error,
                );
            }
            return false;
        }
        if !self
            .config
            .is_github_configured(self.settings_ui.has_saved_github_token)
        {
            if origin == SyncOrigin::Manual {
                if self.view_mode != ViewMode::Settings {
                    self.previous_view_mode = self.view_mode;
                }
                self.view_mode = ViewMode::Settings;
                self.settings_ui.tab = SettingsTab::GitHub;
                let s = strings(self.config.language);
                self.push_toast(s.sync_not_configured, ToastKind::Info);
            }
            return false;
        }
        self.sync_ui.last_sync_attempt_at = Some(Instant::now());
        let reconciled = match reconcile_sync_checkpoint_for_target(
            &self.config.vault_dir,
            &mut self.index,
            &self.config.github_repo,
            &self.config.github_branch,
        ) {
            Ok(reconciled) => reconciled,
            Err(err) => {
                let status = strings(self.config.language).toast_sync_db_read_failed;
                self.record_sync_failure(origin, err, self.watcher.vault_epoch(), Some(status));
                ctx.request_repaint();
                return false;
            }
        };
        if reconciled.synced_at.is_some() || reconciled.head_sha.is_some() {
            self.refresh_last_sync_metadata(reconciled.synced_at, reconciled.head_sha);
            self.reload_dirty_caches(super::DirtyCaches::SYNC);
        }
        let token = match load_github_token() {
            Ok(Some(t)) => t,
            Ok(None) => {
                self.settings_ui.has_saved_github_token = false;
                if origin == SyncOrigin::Manual {
                    let s = strings(self.config.language);
                    self.push_toast(s.gh_token_missing_toast, ToastKind::Info);
                    self.view_mode = ViewMode::Settings;
                    self.settings_ui.tab = SettingsTab::GitHub;
                }
                return false;
            }
            Err(err) => {
                self.record_sync_failure(origin, err, self.watcher.vault_epoch(), None);
                ctx.request_repaint();
                return false;
            }
        };
        self.sync_ui.last_save_at_sync_start = self.input.last_local_save_at();
        self.sync_worker
            .start_sync(
                SyncRequest {
                    vault_dir: self.config.vault_dir.clone(),
                    base_hashes: reconciled.base_hashes,
                    repo: self.config.github_repo.clone(),
                    branch: self.config.github_branch.clone(),
                    token,
                    lang: self.config.language,
                    vault_epoch: self.watcher.vault_epoch(),
                    origin,
                    save_revision: self.input.save_revision,
                },
                ctx.clone(),
            )
            .is_some()
    }

    pub(super) fn poll_background_events(&mut self, ctx: &egui::Context) {
        self.refresh_sync_vault_epoch();
        if let Some((target, epoch, rx)) = self.pending_image_pick.take() {
            match rx.try_recv() {
                Ok(Some(src_path)) if self.is_image_pick_target_current(&target, Some(epoch)) => {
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
                Ok(_) | Err(mpsc::TryRecvError::Disconnected) => {}
                Err(mpsc::TryRecvError::Empty) => {
                    self.pending_image_pick = Some((target, epoch, rx));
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
        for res in self.index_refresh_worker.poll() {
            if res.vault_epoch != self.watcher.vault_epoch() {
                continue;
            }
            if res.base_mutation_seq != self.index.mutation_seq() {
                // Local SQLite write occurred while background prepare was in flight;
                // re-prepare against fresh fingerprints instead of overwriting newer rows.
                self.schedule_background_index_refresh(
                    ctx,
                    res.hinted_paths,
                    res.force_full_hash_check,
                    res.reload_active_docs,
                    res.from_github_sync,
                );
                continue;
            }
            match res.result {
                Ok(batch) => match self.index.apply_prepared_disk_sync(batch) {
                    Ok(report) if !report.is_empty() => {
                        self.apply_disk_sync_report(report, res.reload_active_docs);
                    }
                    Ok(_) if res.from_github_sync => {
                        self.reload_dirty_caches(super::DirtyCaches::SYNC)
                    }
                    Ok(_) => {}
                    Err(err) => eprintln!("background index refresh apply failed: {err}"),
                },
                Err(err) => eprintln!("background index refresh failed: {err}"),
            }
        }
        if let Some(update) = self.watcher.poll_update() {
            if update.vault_epoch == self.watcher.vault_epoch() {
                self.schedule_background_index_refresh(
                    ctx,
                    update.changed_paths,
                    update.full_rescan,
                    true,
                    false,
                );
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
                SyncEvent::SyncResult { identity, result } => {
                    self.handle_sync_result(ctx, identity, result);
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
                        let flush = self.flush_unsaved_documents();
                        if flush.is_ok() {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        } else {
                            self.modals.confirm_close_dirty = true;
                            self.push_toast_with_key(
                                s.toast_close_blocked_unsaved,
                                ToastKind::Error,
                                "close_blocked",
                                None,
                            );
                        }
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

    fn handle_sync_result(
        &mut self,
        ctx: &egui::Context,
        identity: SyncRequestIdentity,
        result: Result<SyncSummary, String>,
    ) {
        if !matches_sync_target(
            &identity,
            self.watcher.vault_epoch(),
            &self.config.github_repo,
            &self.config.github_branch,
        ) {
            eprintln!(
                "Ignoring stale SyncResult from previous vault/repo/branch (req #{})",
                identity.request_id
            );
            return;
        }
        let summary = match result {
            Ok(summary) => summary,
            Err(err) => {
                self.record_sync_failure(identity.origin, err, identity.request_id, None);
                return;
            }
        };
        let now = chrono::Utc::now().timestamp();
        let saved = self.index.save_sync_commit_metadata_for_target(
            &identity.repo,
            &identity.branch,
            &summary.new_base_hashes,
            Some(now),
            Some(&summary.head_sha),
        );
        if summary.pulled > 0 || summary.deleted_local > 0 || !summary.conflicts.is_empty() {
            self.schedule_background_index_refresh(ctx, Vec::new(), false, true, true);
        } else if saved.is_ok() {
            self.reload_dirty_caches(super::DirtyCaches::SYNC);
        }
        if self.input.save_revision == identity.save_revision
            && self.input.last_local_save_at() == self.sync_ui.last_save_at_sync_start
        {
            self.input.clear_last_local_save();
        }
        let key = (
            canonical_sync_target_repo(&identity.repo),
            identity.branch.trim().to_owned(),
        );
        if let Err(err) = saved {
            eprintln!("save sync metadata failed: {err}");
            let pending = PendingLocalSyncCommit {
                repo: identity.repo,
                branch: identity.branch,
                base_hashes: summary.new_base_hashes,
                head_sha: summary.head_sha,
                synced_at: now,
            };
            let mut details = err;
            if let Err(checkpoint_err) = write_sync_checkpoint_with_meta(
                &self.config.vault_dir,
                &pending.repo,
                &pending.branch,
                &pending.base_hashes,
                Some(&pending.head_sha),
                Some(pending.synced_at),
            ) {
                eprintln!("save sync checkpoint metadata failed: {checkpoint_err}");
                details.push_str(&format!("\n{checkpoint_err}"));
            }
            self.sync_ui.pending_local_sync_commits.insert(key, pending);
            self.sync_ui.pending_local_sync_reconcile = true;
            self.sync_ui.consecutive_sync_failures = 1;
            self.sync_ui.next_sync_attempt_at = Some(Instant::now() + Duration::from_secs(5));
            let status = strings(self.config.language)
                .sync_index_updating_status
                .to_owned();
            self.sync_ui.last_bg_sync_error = Some(status.clone());
            self.settings_ui.test_feedback = Some((false, status.clone()));
            self.push_toast_with_key(
                status,
                ToastKind::Info,
                "sync_index_updating",
                Some(details),
            );
            return;
        }

        self.clear_local_sync_checkpoint(&identity.repo, &identity.branch);
        self.sync_ui.pending_local_sync_commits.remove(&key);
        self.sync_ui.pending_local_sync_reconcile = false;
        self.sync_ui.consecutive_sync_failures = 0;
        self.sync_ui.next_sync_attempt_at = None;
        if self
            .settings_ui
            .test_feedback
            .as_ref()
            .is_some_and(|(_, msg)| self.sync_ui.last_bg_sync_error.as_ref() == Some(msg))
        {
            self.settings_ui.test_feedback = None;
        }
        self.sync_ui.last_bg_sync_error = None;
        self.sync_ui.last_sync_ts = Some(now);
        self.sync_ui.last_sync_commit = Some(summary.head_sha);

        let removed = summary.deleted_local + summary.deleted_remote;
        if identity.origin == SyncOrigin::Auto
            && summary.conflicts.is_empty()
            && summary.pulled == 0
            && summary.pushed == 0
            && removed == 0
        {
            return;
        }
        let conflict_label = match self.config.language {
            Lang::Ru => "конфликты",
            Lang::En => "conflicts",
        };
        let msg = format!(
            "GitHub Sync: +{} / ↓{} / -{removed} · {conflict_label}: {}",
            summary.pushed,
            summary.pulled,
            summary.conflicts.len()
        );
        let kind = if summary.conflicts.is_empty() {
            ToastKind::Success
        } else {
            ToastKind::Info
        };
        self.settings_ui.test_feedback = Some((true, msg.clone()));
        self.push_toast(msg, kind);
    }

    pub(super) fn refresh_last_sync_metadata(
        &mut self,
        synced_at: Option<i64>,
        head_sha: Option<String>,
    ) {
        self.sync_ui.last_sync_ts = synced_at.or_else(|| {
            self.index
                .get_meta("last_sync_time")
                .ok()
                .flatten()?
                .parse()
                .ok()
        });
        self.sync_ui.last_sync_commit =
            head_sha.or_else(|| self.index.get_meta("last_sync_commit").ok().flatten());
    }

    fn clear_local_sync_checkpoint(&self, repo: &str, branch: &str) {
        if let Err(err) = clear_sync_checkpoint_for_target(&self.config.vault_dir, repo, branch) {
            eprintln!("clear local sync checkpoint failed: {err}");
        }
    }

    pub(super) fn try_reconcile_pending_local_sync(&mut self) -> bool {
        let key = self.current_sync_target_key();
        let recovered =
            if let Some(pending) = self.sync_ui.pending_local_sync_commits.get(&key).cloned() {
                self.index
                    .save_sync_commit_metadata_for_target(
                        &pending.repo,
                        &pending.branch,
                        &pending.base_hashes,
                        Some(pending.synced_at),
                        Some(&pending.head_sha),
                    )
                    .map(|()| {
                        self.sync_ui.pending_local_sync_commits.remove(&key);
                        self.clear_local_sync_checkpoint(&pending.repo, &pending.branch);
                        CheckpointReconcileOutcome::Applied {
                            base_hashes: pending.base_hashes,
                            head_sha: Some(pending.head_sha),
                            synced_at: Some(pending.synced_at),
                        }
                    })
            } else {
                try_reconcile_pending_checkpoint_for_target(
                    &self.config.vault_dir,
                    &mut self.index,
                    &self.config.github_repo,
                    &self.config.github_branch,
                )
            };
        match recovered {
            Ok(recovered) => {
                self.sync_ui.pending_local_sync_reconcile = false;
                self.sync_ui.consecutive_sync_failures = 0;
                self.sync_ui.next_sync_attempt_at = None;
                let is_updating_status = |msg: &str| {
                    msg == strings(Lang::En).sync_index_updating_status
                        || msg == strings(Lang::Ru).sync_index_updating_status
                };
                if self
                    .sync_ui
                    .last_bg_sync_error
                    .as_deref()
                    .is_some_and(is_updating_status)
                {
                    self.sync_ui.last_bg_sync_error = None;
                }
                if self
                    .settings_ui
                    .test_feedback
                    .as_ref()
                    .is_some_and(|(_, msg)| is_updating_status(msg))
                {
                    self.settings_ui.test_feedback = None;
                }
                if let CheckpointReconcileOutcome::Applied {
                    synced_at,
                    head_sha,
                    ..
                } = recovered
                {
                    self.refresh_last_sync_metadata(synced_at, head_sha);
                    self.reload_dirty_caches(super::DirtyCaches::SYNC);
                }
                true
            }
            Err(err) => {
                eprintln!("local sync checkpoint reconciliation failed: {err}");
                self.sync_ui.pending_local_sync_reconcile = true;
                let failures = self.sync_ui.consecutive_sync_failures.saturating_add(1);
                self.sync_ui.consecutive_sync_failures = failures;
                let delay = [5, 15, 30, 60][failures.saturating_sub(1).min(3) as usize];
                self.sync_ui.next_sync_attempt_at =
                    Some(Instant::now() + Duration::from_secs(delay));
                false
            }
        }
    }

    fn record_sync_failure(
        &mut self,
        origin: SyncOrigin,
        err: String,
        salt: u64,
        status: Option<&str>,
    ) {
        self.sync_ui.consecutive_sync_failures =
            self.sync_ui.consecutive_sync_failures.saturating_add(1);
        let delay = Self::compute_sync_backoff_secs(self.sync_ui.consecutive_sync_failures, salt);
        self.sync_ui.next_sync_attempt_at = Some(Instant::now() + Duration::from_secs(delay));
        match origin {
            SyncOrigin::Manual => {
                let message = status.unwrap_or(&err).to_owned();
                self.sync_ui.last_bg_sync_error = Some(message.clone());
                self.settings_ui.test_feedback = Some((false, message.clone()));
                let details = status.map(|_| err);
                self.push_toast_with_key(message, ToastKind::Error, "github_sync_err", details);
            }
            SyncOrigin::Auto => {
                eprintln!("background sync failed: {err}");
                let localized = status
                    .unwrap_or(strings(self.config.language).toast_sync_bg_failed_status)
                    .to_owned();
                if status.is_some() || self.settings_ui.test_feedback.is_none() {
                    self.settings_ui.test_feedback = Some((false, localized.clone()));
                }
                self.sync_ui.last_bg_sync_error = Some(localized);
            }
        }
    }

    fn apply_disk_sync_report(&mut self, report: DiskSyncReport, reload_active_docs: bool) {
        if !report.is_empty() {
            self.image_cache.invalidate_stat_checks();
            self.reload_index_caches();
        }
        if !report.metadata_only_paths.is_empty() {
            self.refresh_metadata_only_timestamps(&report.metadata_only_paths);
        }
        if reload_active_docs
            && (!report.changed_paths.is_empty() || !report.deleted_paths.is_empty())
        {
            self.reload_active_documents_from_disk(|p| report.touches(p));
        }
    }

    fn refresh_metadata_only_timestamps(&mut self, paths: &[String]) {
        use super::split::SplitContent;

        let vault_dir = &self.config.vault_dir;
        let refresh = |path: Option<&str>, modified: &mut i64| {
            if let Some(path) = path.filter(|path| paths.iter().any(|p| p == path)) {
                match read_disk_file_state(vault_dir, path) {
                    Ok(DiskFileState::Present {
                        modified: disk_modified,
                        ..
                    }) => *modified = disk_modified,
                    Ok(DiskFileState::Missing) => {}
                    Err(err) => eprintln!("refresh timestamp for '{path}' failed: {err}"),
                }
            }
        };
        refresh(
            self.note.selected_path.as_deref(),
            &mut self.note.current_modified,
        );
        refresh(
            self.active_collection.path.as_deref(),
            &mut self.active_collection.modified,
        );
        refresh(
            self.active_canvas.path.as_deref(),
            &mut self.active_canvas.modified,
        );
        refresh(
            self.active_storyboard.path.as_deref(),
            &mut self.active_storyboard.modified,
        );
        match self.split.right.as_mut() {
            Some(SplitContent::Note(note)) => refresh(Some(&note.path), &mut note.modified),
            Some(SplitContent::Collection(col)) => refresh(col.path.as_deref(), &mut col.modified),
            None => {}
        }
    }

    pub(super) fn reload_active_documents_from_disk(&mut self, touches: impl Fn(&str) -> bool) {
        if self.note.selected_path.as_deref().is_some_and(&touches) {
            self.reload_selected_note_from_disk();
        }
        let vault_dir = &self.config.vault_dir;
        let col = &mut self.active_collection;
        if let Some(path) = col.path.as_deref().filter(|p| touches(p)) {
            let deleted = reload_disk_document(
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
            );
            if deleted {
                *col = Default::default();
                if self.view_mode == ViewMode::Collection {
                    self.view_mode = ViewMode::Editor;
                }
            }
        }
        let canvas = &mut self.active_canvas;
        if let Some(path) = canvas.path.as_deref().filter(|p| touches(p)) {
            let deleted = reload_disk_document(
                vault_dir,
                &mut self.vault,
                path,
                OpenDiskDocument {
                    doc: &mut canvas.doc,
                    modified: &mut canvas.modified,
                    dirty: canvas.dirty,
                    external_conflict: &mut canvas.external_conflict,
                },
                |_| {
                    read_canvas_with_sha(vault_dir, path)
                        .map(|(doc, modified, _, sha)| (doc, modified, sha))
                },
                |doc| doc.serialize_pretty().ok(),
            );
            if deleted {
                *canvas = Default::default();
                if self.view_mode == ViewMode::Canvas {
                    self.view_mode = ViewMode::Editor;
                }
            }
        }
        let storyboard = &mut self.active_storyboard;
        if let Some(path) = storyboard.path.as_deref().filter(|p| touches(p)) {
            let mut reloaded = false;
            let deleted = reload_disk_document(
                vault_dir,
                &mut self.vault,
                path,
                OpenDiskDocument {
                    doc: &mut storyboard.doc,
                    modified: &mut storyboard.modified,
                    dirty: storyboard.dirty || storyboard.md_draft_dirty,
                    external_conflict: &mut storyboard.external_conflict,
                },
                |_| {
                    read_storyboard_with_sha(vault_dir, path).map(|(doc, modified, _, sha)| {
                        reloaded = true;
                        (doc, modified, sha)
                    })
                },
                |doc| doc.serialize_pretty().ok(),
            );
            if deleted {
                *storyboard = Default::default();
                if self.view_mode == ViewMode::Storyboard {
                    self.view_mode = ViewMode::Editor;
                }
            } else if reloaded {
                storyboard.linked_md_sha = storyboard.doc.linked_md_sha.clone();
                storyboard.sync_md_draft_from_doc();
            }
        }
        let english = &mut self.active_english;
        if let Some(path) = english.vocab_path.as_deref().filter(|p| touches(p)) {
            // Vocab has no editor timestamp, so legacy opens use the serialized buffer fallback.
            let mut modified = 0;
            if reload_disk_document(
                vault_dir,
                &mut self.vault,
                path,
                OpenDiskDocument {
                    doc: &mut english.doc,
                    modified: &mut modified,
                    dirty: english.dirty,
                    external_conflict: &mut english.external_conflict,
                },
                |_| match read_english_vocab_strict(vault_dir, path)? {
                    crate::storage::vault::ReadVocabOutcome::Loaded { doc, blob_sha } => {
                        Ok((doc, 0, blob_sha))
                    }
                    crate::storage::vault::ReadVocabOutcome::NotFound => {
                        Err(format!("missing English vocabulary: {path}"))
                    }
                },
                |doc| serde_json::to_string_pretty(doc).ok(),
            ) {
                *english = Default::default();
            }
        }
        if self
            .split
            .right
            .as_ref()
            .and_then(|r| r.path())
            .is_some_and(&touches)
        {
            self.reload_split_pane_from_disk();
        }
        self.refresh_document_derivations();
        self.refresh_embedded_boards();
    }

    fn reload_selected_note_from_disk(&mut self) {
        let Some(sel) = self.note.selected_path.clone() else {
            return;
        };
        let encrypted = is_encrypted_note(&sel);
        let mut decrypted = None;
        let vault_dir = &self.config.vault_dir;
        let deleted = reload_disk_document(
            vault_dir,
            &mut self.vault,
            &sel,
            OpenDiskDocument {
                doc: &mut self.note.current_doc,
                modified: &mut self.note.current_modified,
                dirty: self.note.dirty,
                external_conflict: &mut self.note.external_conflict,
            },
            |_| {
                if encrypted {
                    let doc = read_encrypted_note_for_reload(
                        vault_dir,
                        &sel,
                        self.vault_crypto.master_password(),
                    )?;
                    decrypted = Some(doc.is_some());
                    Ok((doc.unwrap_or_default(), 0, String::new()))
                } else {
                    read_note_with_sha(vault_dir, &sel)
                        .map(|(doc, modified, _, blob_sha)| (doc, modified, blob_sha))
                }
            },
            |doc| (!encrypted).then(|| doc.serialize()),
        );
        if deleted {
            if encrypted {
                self.note.current_doc.body.zeroize();
                self.note.current_doc.frontmatter.title.zeroize();
                self.vault_crypto.locked_note_path = None;
            }
            self.note.current_doc = NoteDocument::default();
            self.note.external_conflict = false;
            self.note.selected_path = None;
            if let Some(first) = self.vault.notes.first().map(|n| n.path.clone()) {
                self.open_note(&first);
            }
        } else if let Some(unlocked) = decrypted {
            self.vault_crypto.locked_note_path = (!unlocked).then(|| sel.clone());
            if !unlocked && self.vault_crypto.is_unlocked() {
                self.open_unlock_modal(&sel);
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
                    if !self.ensure_flushed_or_toast() {
                        return;
                    }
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
    fn sync_result_waits_for_local_metadata_commit_before_reporting_success() {
        let dir = temp_vault_dir();
        let mut app = KronoApp::new_for_test(dir.clone());
        let ctx = egui::Context::default();
        app.config.github_repo = "owner/repo".into();
        app.config.github_branch = "main".into();
        app.settings_ui.has_saved_github_token = true;
        app.sync_ui.last_sync_ts = Some(10);
        app.sync_ui.last_sync_commit = Some("old-head".into());
        let base = std::collections::HashMap::from([("note.md".into(), "new-base".into())]);
        app.index
            .exec_test_sql(
                "CREATE TRIGGER reject_sync_commit BEFORE INSERT ON meta
                 WHEN NEW.key = 'last_sync_commit'
                 BEGIN SELECT RAISE(ABORT, 'rejected sync commit'); END;",
            )
            .unwrap();
        app.handle_sync_result(
            &ctx,
            SyncRequestIdentity {
                request_id: 1,
                vault_epoch: app.watcher.vault_epoch(),
                repo: app.config.github_repo.clone(),
                branch: app.config.github_branch.clone(),
                origin: SyncOrigin::Manual,
                save_revision: 0,
            },
            Ok(SyncSummary {
                new_base_hashes: base.clone(),
                pushed: 1,
                pulled: 0,
                deleted_local: 0,
                deleted_remote: 0,
                conflicts: Vec::new(),
                head_sha: "new-head".into(),
            }),
        );
        let path = crate::sync::github::sync_checkpoint_path(&dir);
        let checkpoint: serde_json::Value =
            serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
        let synced_at = checkpoint["synced_at"].as_i64().unwrap();
        assert_eq!(
            checkpoint["base_hashes"],
            serde_json::to_value(&base).unwrap()
        );
        assert_eq!(checkpoint["head_sha"], "new-head");
        assert!(app.sync_ui.pending_local_sync_reconcile);
        assert_eq!(app.sync_ui.last_sync_ts, Some(10));
        assert_eq!(app.sync_ui.last_sync_commit.as_deref(), Some("old-head"));
        let status = strings(app.config.language).sync_index_updating_status;
        assert_eq!(app.sync_ui.last_bg_sync_error.as_deref(), Some(status));
        assert_eq!(app.settings_ui.test_feedback, Some((false, status.into())));
        let toast = app.modals.toasts.last().unwrap();
        assert_eq!(toast.message, status);
        assert!(matches!(toast.kind, ToastKind::Info));
        assert!(app
            .modals
            .toasts
            .iter()
            .all(|toast| !toast.message.starts_with("GitHub Sync:")));
        assert!(app.index.load_sync_state().unwrap().is_empty());
        assert_eq!(app.index.get_meta("last_sync_time").unwrap(), None);

        assert!(!app.try_reconcile_pending_local_sync());
        assert!(path.is_file());
        assert_eq!(app.sync_ui.consecutive_sync_failures, 2);
        app.index
            .exec_test_sql("DROP TRIGGER reject_sync_commit")
            .unwrap();
        assert!(app.try_reconcile_pending_local_sync());
        assert!(!app.sync_worker.is_busy());
        assert!(!path.exists());
        assert!(!app.sync_ui.pending_local_sync_reconcile);
        assert_eq!(app.sync_ui.last_sync_ts, Some(synced_at));
        assert_eq!(app.sync_ui.last_sync_commit.as_deref(), Some("new-head"));
        assert_eq!(
            app.index
                .load_sync_state_for_target("owner/repo", "main")
                .unwrap(),
            base
        );
        assert_eq!(
            app.index.get_meta("last_sync_time").unwrap(),
            Some(synced_at.to_string())
        );
        assert_eq!(
            app.index.get_meta("last_sync_commit").unwrap().as_deref(),
            Some("new-head")
        );
        assert!(app.sync_ui.last_bg_sync_error.is_none());
        assert!(app.settings_ui.test_feedback.is_none());
        assert!(app.sync_ui.next_sync_attempt_at.is_none());
        drop(app);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn pending_commit_survives_failed_checkpoint_and_success_on_another_target() {
        let dir = temp_vault_dir();
        let mut app = KronoApp::new_for_test(dir.clone());
        let ctx = egui::Context::default();
        let checkpoint = crate::sync::github::sync_checkpoint_path(&dir);
        fs::create_dir_all(&checkpoint).unwrap();
        app.config.github_repo = "https://github.com/owner/repo.git".into();
        app.config.github_branch = " main ".into();
        let base = std::collections::HashMap::from([("note.md".into(), "a-base".into())]);
        app.index
            .exec_test_sql(
                "CREATE TRIGGER reject_a_commit BEFORE INSERT ON meta
             WHEN NEW.key = 'last_sync_commit' AND NEW.value = 'a-head'
             BEGIN SELECT RAISE(ABORT, 'rejected a commit'); END;",
            )
            .unwrap();
        let finish = |app: &mut KronoApp, request_id, base, head: &str| {
            app.handle_sync_result(
                &ctx,
                SyncRequestIdentity {
                    request_id,
                    vault_epoch: app.watcher.vault_epoch(),
                    repo: app.config.github_repo.clone(),
                    branch: app.config.github_branch.clone(),
                    origin: SyncOrigin::Manual,
                    save_revision: 0,
                },
                Ok(SyncSummary {
                    new_base_hashes: base,
                    pushed: 1,
                    pulled: 0,
                    deleted_local: 0,
                    deleted_remote: 0,
                    conflicts: Vec::new(),
                    head_sha: head.into(),
                }),
            );
        };
        finish(&mut app, 1, base.clone(), "a-head");
        assert!(checkpoint.is_dir());
        fs::remove_dir(&checkpoint).unwrap();
        let a_key = ("owner/repo".into(), "main".into());
        let pending = &app.sync_ui.pending_local_sync_commits[&a_key];
        let synced_at = pending.synced_at;
        assert_eq!(pending.base_hashes, base);
        assert_eq!(pending.head_sha, "a-head");
        assert!(app.has_pending_local_sync_reconcile());
        assert!(!app.try_reconcile_pending_local_sync());
        assert_eq!(
            app.sync_ui.pending_local_sync_commits[&a_key].synced_at,
            synced_at
        );
        assert!(app.index.load_sync_state().unwrap().is_empty());
        assert!(!checkpoint.exists());

        app.config.github_branch = "other".into();
        assert!(app.try_reconcile_pending_local_sync());
        let other_base = std::collections::HashMap::from([("note.md".into(), "b-base".into())]);
        finish(&mut app, 2, other_base.clone(), "b-head");
        assert!(!app.has_pending_local_sync_reconcile());
        assert_eq!(
            app.index
                .load_sync_state_for_target("owner/repo", "other")
                .unwrap(),
            other_base
        );
        assert_eq!(app.sync_ui.last_sync_commit.as_deref(), Some("b-head"));

        app.config.github_repo = "owner/repo".into();
        app.config.github_branch = "main".into();
        assert!(app.has_pending_local_sync_reconcile());
        assert!(!app.try_reconcile_pending_local_sync());
        app.index
            .exec_test_sql("DROP TRIGGER reject_a_commit")
            .unwrap();
        assert!(app.try_reconcile_pending_local_sync());
        assert!(app.sync_ui.pending_local_sync_commits.is_empty());
        assert!(!app.has_pending_local_sync_reconcile());
        assert!(!app.sync_worker.is_busy());
        assert!(!checkpoint.exists());
        assert_eq!(
            app.index
                .load_sync_state_for_target("owner/repo", "main")
                .unwrap(),
            base
        );
        assert_eq!(
            app.index.get_meta("last_sync_commit").unwrap().as_deref(),
            Some("a-head")
        );
        assert_eq!(
            app.index.get_meta("last_sync_time").unwrap(),
            Some(synced_at.to_string())
        );
        assert_eq!(app.sync_ui.last_sync_commit.as_deref(), Some("a-head"));
        assert_eq!(app.sync_ui.last_sync_ts, Some(synced_at));
        drop(app);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unreadable_sync_state_aborts_before_starting_worker() {
        let dir = temp_vault_dir();
        let mut app = KronoApp::new_for_test(dir.clone());
        app.config.github_repo = "owner/repo".into();
        app.config.github_branch = "main".into();
        app.settings_ui.has_saved_github_token = true;
        app.index.exec_test_sql("DROP TABLE sync_state").unwrap();

        assert!(!app.trigger_sync_with_origin(&egui::Context::default(), SyncOrigin::Manual));
        assert!(!app.sync_worker.is_busy());
        let status = strings(app.config.language).toast_sync_db_read_failed;
        assert_eq!(app.sync_ui.last_bg_sync_error.as_deref(), Some(status));
        let toast = app.modals.toasts.last().unwrap();
        assert_eq!(toast.message, status);
        assert!(toast.details.as_deref().unwrap().contains("sync_state"));
        drop(app);
        fs::remove_dir_all(dir).unwrap();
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
