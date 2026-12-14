use super::{split::SplitContent, FlushFailureReason, KronoApp};
use crate::i18n::Lang;
use crate::storage::vault::write_note_bytes_atomic;
use crate::sync::{
    history::{fetch_file_at_ref, fetch_file_commits, FileCommit},
    secrets::load_github_token,
};
use crate::ui::{components::ToastKind, history_view::InspectorTab};
use eframe::egui;
use krono_core::path::{is_encrypted_note, VaultFileKind};
use krono_core::{note::NoteDocument, path::vault_file_stem};
use std::sync::mpsc;

fn unsupported_history(path: &str, lang: Lang) -> Option<&'static str> {
    (is_encrypted_note(path) || VaultFileKind::from_path(path) != Some(VaultFileKind::Markdown))
        .then_some(match lang {
            Lang::Ru => {
                "Восстановление из истории для зашифрованных и служебных файлов не поддерживается."
            }
            Lang::En => "Restoring history for encrypted or non-Markdown files is not supported.",
        })
}

type CommitsRx = mpsc::Receiver<(String, Result<Vec<FileCommit>, String>)>;
type ContentRx = mpsc::Receiver<(String, String, Result<String, String>)>;

#[derive(Default)]
pub struct HistoryState {
    pub active_tab: InspectorTab,
    pub loaded_for_path: Option<String>,
    pub commits: Vec<FileCommit>,
    pub loading_commits: bool,
    pub commits_error: Option<String>,
    pub selected_sha: Option<String>,
    pub loading_content: bool,
    pub content_error: Option<String>,
    pub selected_content: Option<String>,
    pub confirm_restore_sha: Option<String>,
    pub cached_diff_key: Option<(u64, usize, u64, usize)>,
    pub cached_diff_lines: Vec<krono_core::diff::DiffLine>,
    pub cached_diff_stats: krono_core::diff::DiffStats,
    commits_rx: Option<CommitsRx>,
    content_rx: Option<ContentRx>,
}

impl HistoryState {
    fn reject_unsupported_path(&mut self, path: &str, lang: Lang) -> bool {
        let Some(message) = unsupported_history(path, lang) else {
            return false;
        };
        *self = Self {
            active_tab: self.active_tab,
            loaded_for_path: Some(path.into()),
            commits_error: Some(message.into()),
            content_error: Some(message.into()),
            ..Default::default()
        };
        true
    }

    pub fn reset_for_path(&mut self, path: Option<&str>) {
        if self.loaded_for_path.as_deref() != path {
            self.loaded_for_path = None;
            self.commits.clear();
            self.loading_commits = false;
            self.commits_error = None;
            self.selected_sha = None;
            self.loading_content = false;
            self.content_error = None;
            self.selected_content = None;
            self.confirm_restore_sha = None;
            self.cached_diff_key = None;
            self.cached_diff_lines.clear();
            self.cached_diff_stats = Default::default();
            self.commits_rx = None;
            self.content_rx = None;
        }
    }
}

impl KronoApp {
    pub(super) fn poll_history_channels(&mut self, ctx: &egui::Context) {
        if let Some(rx) = &self.history.commits_rx {
            if let Ok((path, res)) = rx.try_recv() {
                self.history.loading_commits = false;
                self.history.commits_rx = None;
                if self.note.selected_path.as_deref() == Some(path.as_str()) {
                    self.history.loaded_for_path = Some(path);
                    match res {
                        Ok(list) => {
                            self.history.commits = list;
                            self.history.commits_error = None;
                        }
                        Err(e) => {
                            self.history.commits.clear();
                            self.history.commits_error = Some(e);
                        }
                    }
                }
            }
        }

        if let Some(rx) = &self.history.content_rx {
            if let Ok((path, sha, res)) = rx.try_recv() {
                self.history.loading_content = false;
                self.history.content_rx = None;
                if self.note.selected_path.as_deref() == Some(path.as_str())
                    && self.history.selected_sha.as_deref() == Some(sha.as_str())
                {
                    match res {
                        Ok(text) => {
                            self.history.selected_content = Some(text);
                            self.history.content_error = None;
                            self.history.cached_diff_key = None;
                            self.history.cached_diff_lines.clear();
                        }
                        Err(e) => {
                            self.history.selected_content = None;
                            self.history.content_error = Some(e);
                        }
                    }
                }
            }
        }

        if self.history.loading_commits || self.history.loading_content {
            ctx.request_repaint_after(std::time::Duration::from_millis(80));
        }
    }

    pub(crate) fn request_note_history(&mut self, path: &str) {
        let lang = self.config.language;
        if self.history.reject_unsupported_path(path, lang) {
            return;
        }
        let repo = self.config.github_repo.trim().to_string();
        if repo.is_empty() {
            self.history.loaded_for_path = Some(path.to_string());
            self.history.commits.clear();
            self.history.loading_commits = false;
            self.history.commits_error = Some(match lang {
                Lang::Ru => "Репозиторий GitHub не настроен.".into(),
                Lang::En => "GitHub repository is not configured.".into(),
            });
            return;
        }
        let Ok(Some(token)) = load_github_token() else {
            self.history.loaded_for_path = Some(path.to_string());
            self.history.commits.clear();
            self.history.loading_commits = false;
            self.history.commits_error = Some(match lang {
                Lang::Ru => "Токен GitHub не найден в связке ключей.".into(),
                Lang::En => "GitHub token not found in keychain.".into(),
            });
            return;
        };

        self.history.loading_commits = true;
        self.history.commits_error = None;
        self.history.selected_sha = None;
        self.history.selected_content = None;
        self.history.content_error = None;
        self.history.confirm_restore_sha = None;

        let (tx, rx) = mpsc::channel();
        self.history.commits_rx = Some(rx);
        let path_owned = path.to_string();
        std::thread::spawn(move || {
            let res = fetch_file_commits(&repo, &token, &path_owned, 20, lang);
            let _ = tx.send((path_owned, res));
        });
    }

    pub(crate) fn request_history_version(&mut self, path: &str, sha: &str) {
        let lang = self.config.language;
        if self.history.reject_unsupported_path(path, lang) {
            return;
        }
        let repo = self.config.github_repo.trim().to_string();
        let Ok(Some(token)) = load_github_token() else {
            self.history.content_error = Some(match lang {
                Lang::Ru => "Токен GitHub не найден.".into(),
                Lang::En => "GitHub token not found.".into(),
            });
            return;
        };

        self.history.selected_sha = Some(sha.to_string());
        self.history.loading_content = true;
        self.history.content_error = None;
        self.history.selected_content = None;
        self.history.confirm_restore_sha = None;

        let (tx, rx) = mpsc::channel();
        self.history.content_rx = Some(rx);
        let path_owned = path.to_string();
        let sha_owned = sha.to_string();
        std::thread::spawn(move || {
            let res =
                fetch_file_at_ref(&repo, &token, &path_owned, &sha_owned, lang).and_then(|bytes| {
                    String::from_utf8(bytes).map_err(|_| match lang {
                        Lang::Ru => "Файл в этой ревизии не является UTF-8 текстом.".into(),
                        Lang::En => "File at this revision is not valid UTF-8 text.".into(),
                    })
                });
            let _ = tx.send((path_owned, sha_owned, res));
        });
    }

    pub(crate) fn restore_history_version(&mut self, path: &str, content: &str) {
        let lang = self.config.language;
        if let Some(message) = unsupported_history(path, lang) {
            self.history.confirm_restore_sha = None;
            self.push_toast(message, ToastKind::Error);
            return;
        }
        let main = self.note.selected_path.as_deref() == Some(path);
        let right = self.split.right.as_ref().filter(|s| s.path() == Some(path));
        let blocked = crate::i18n::strings(lang).toast_action_blocked_unsaved;
        if !main && right.is_none() {
            self.history.confirm_restore_sha = None;
            self.push_toast(blocked, ToastKind::Error);
            return;
        }
        if (main && (self.note.dirty || self.note.external_conflict))
            || right.is_some_and(|s| s.is_dirty() || s.has_external_conflict())
        {
            self.push_toast(blocked, ToastKind::Error);
            return;
        }
        if let Err(reason) = self.verify_safe_to_overwrite(path, false) {
            match reason {
                FlushFailureReason::Conflict => {
                    if main {
                        self.note.external_conflict = true;
                    }
                    if let Some(SplitContent::Note(sn)) = &mut self.split.right {
                        if sn.path == path {
                            sn.external_conflict = true;
                        }
                    }
                    self.push_toast(blocked, ToastKind::Error);
                }
                FlushFailureReason::WriteError(e) | FlushFailureReason::DiskReadError(e) => {
                    self.push_toast(e, ToastKind::Error)
                }
                FlushFailureReason::LockedVault => self.push_toast(blocked, ToastKind::Error),
            }
            return;
        }
        let stem = vault_file_stem(path).to_string();
        let norm = content.replace("\r\n", "\n");
        let restored_sha = crate::storage::vault::compute_text_blob_sha(&norm);
        let doc = NoteDocument::parse(&norm, &stem);
        let vault_dir = self.config.vault_dir.clone();
        let _write_guard = self.watcher.scoped_write_for([path.to_owned()]);
        match write_note_bytes_atomic(&vault_dir, path, norm.as_bytes()) {
            Ok((modified, size)) => {
                let upsert_res = self.index.upsert_note(path, &doc, modified, size);
                if self.note.selected_path.as_deref() == Some(path) {
                    self.note.current_doc = doc.clone();
                    self.note.current_modified = modified;
                    self.note.dirty = false;
                    self.note.external_conflict = false;
                    self.note.last_edit_at = None;
                    self.refresh_document_derivations();
                }
                if let Some(super::split::SplitContent::Note(ref mut sn)) = self.split.right {
                    if sn.path == path {
                        sn.doc = doc;
                        sn.modified = modified;
                        sn.dirty = false;
                        sn.external_conflict = false;
                        sn.last_edit_at = None;
                    }
                }
                self.on_local_commit(super::LocalCommit::with_baseline(
                    path,
                    restored_sha,
                    super::DirtyCaches::ALL,
                ));
                self.history.confirm_restore_sha = None;
                if let Err(e) = upsert_res {
                    self.push_toast(e, ToastKind::Error);
                    return;
                }
                let msg: String = match lang {
                    Lang::Ru => "Версия заметки восстановлена".into(),
                    Lang::En => "Note version restored".into(),
                };
                self.push_toast(msg, ToastKind::Success);
            }
            Err(e) => {
                self.push_toast(e, ToastKind::Error);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::actions::with_action_app;
    use std::fs;

    #[test]
    fn restore_history_blocks_encrypted_note_without_modifying_disk_or_index() {
        with_action_app(|app, _| {
            let count = app.index.list_notes().unwrap().len();
            for path in ["secret.md.enc", "board.canvas"] {
                let file = app.config.vault_dir.join(path);
                fs::write(&file, "original").unwrap();
                app.request_note_history(path);
                app.request_history_version(path, "sha");
                assert!(
                    app.history.content_error.is_some() && app.history.selected_content.is_none()
                );
                app.history.confirm_restore_sha = Some("sha".into());
                app.restore_history_version(path, "private");
                assert!(app.history.confirm_restore_sha.is_none());
                assert_eq!(fs::read_to_string(file).unwrap(), "original");
                assert_eq!(app.index.list_notes().unwrap().len(), count);
                assert!(app.index.search("private").unwrap().is_empty());
            }
        });
    }

    #[test]
    fn restore_history_blocks_when_main_or_split_note_is_dirty_or_externally_modified() {
        with_action_app(|app, _| {
            app.open_in_split(crate::ui::NavTarget::Note("right.md".into()));
            for path in ["a.md", "right.md"] {
                let file = app.config.vault_dir.join(path);
                let before = fs::read(&file).unwrap();
                for (dirty, conflict) in [(true, false), (false, true), (false, false)] {
                    if path == "a.md" {
                        app.note.dirty = dirty;
                        app.note.external_conflict = conflict;
                    } else if let Some(SplitContent::Note(n)) = &mut app.split.right {
                        n.dirty = dirty;
                        n.external_conflict = conflict;
                    }
                    if !dirty && !conflict {
                        fs::write(&file, "external").unwrap();
                    }
                    app.restore_history_version(path, "restore");
                    if dirty || conflict {
                        assert_eq!(fs::read(&file).unwrap(), before);
                    } else {
                        assert_eq!(fs::read_to_string(&file).unwrap(), "external");
                    }
                }
            }
            assert!(
                app.note.external_conflict
                    && app.split.right.as_ref().unwrap().has_external_conflict()
            );
        });
    }

    #[test]
    fn restore_history_succeeds_for_clean_markdown_and_updates_baseline_and_revision() {
        with_action_app(|app, _| {
            let rev = app.input.save_revision;
            app.restore_history_version("a.md", "restored\r\n");
            assert_eq!(
                fs::read_to_string(app.config.vault_dir.join("a.md")).unwrap(),
                "restored\n"
            );
            assert_eq!(app.input.save_revision, rev + 1);
            assert_eq!(
                app.vault.open_doc_saved_shas["a.md"],
                crate::storage::vault::compute_text_blob_sha("restored\n")
            );
            assert!(app.note.current_doc.body.contains("restored"));
        });
    }

    #[test]
    fn restore_history_rejects_stale_unopened_path_and_unknown_baseline() {
        with_action_app(|app, _| {
            let b_file = app.config.vault_dir.join("b.md");
            let before_b = fs::read_to_string(&b_file).unwrap();
            let rev_before = app.input.save_revision;
            app.history.confirm_restore_sha = Some("stale-sha".into());
            app.restore_history_version("b.md", "overwritten");
            assert!(app.history.confirm_restore_sha.is_none());
            assert_eq!(fs::read_to_string(&b_file).unwrap(), before_b);
            assert_eq!(app.input.save_revision, rev_before);

            let a_file = app.config.vault_dir.join("a.md");
            let before_a = fs::read_to_string(&a_file).unwrap();
            app.vault.open_doc_saved_shas.remove("a.md");
            app.restore_history_version("a.md", "overwritten");
            assert_eq!(fs::read_to_string(&a_file).unwrap(), before_a);
            assert!(app.note.external_conflict);
            assert_eq!(app.input.save_revision, rev_before);
        });
    }
}
