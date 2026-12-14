use super::{
    split::{SplitContent, SplitPane},
    DirtyCaches, KronoApp, LocalCommit,
};
use crate::i18n::Lang;
use crate::storage::vault::{
    compute_text_blob_sha, file_mtime_and_size, full_vault_path, purge_vault_file,
    read_disk_file_state, read_note_with_sha, write_note_bytes_atomic, DiskFileState,
};
use crate::ui::components::ToastKind;
use crate::ui::{CryptoAction, NavTarget, ViewMode};
use eframe::egui;
use krono_core::{
    crypto::{decrypt_note_str, DerivedNoteKey},
    hash::{git_blob_sha1, normalize_lf_bytes},
    note::NoteDocument,
    path::{is_encrypted_note, slugify_title, vault_file_stem},
};
use std::{
    collections::HashMap,
    fs,
    io::{self, Write},
    path::Path,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use zeroize::{Zeroize, Zeroizing};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CryptoModalKind {
    Unlock { target_path: String },
    CreateEncrypted,
    EncryptExisting { path: String },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AutolockDecision {
    Disabled,
    LockNow,
    Wait(Duration),
}

pub(crate) fn evaluate_autolock(
    is_unlocked: bool,
    autolock_minutes: u32,
    elapsed: Duration,
) -> AutolockDecision {
    if !is_unlocked || autolock_minutes == 0 {
        return AutolockDecision::Disabled;
    }
    let limit = Duration::from_secs(u64::from(autolock_minutes) * 60);
    if elapsed >= limit {
        AutolockDecision::LockNow
    } else {
        AutolockDecision::Wait(limit - elapsed)
    }
}

pub struct VaultCryptoState {
    pub(super) master_password: Option<Zeroizing<String>>,
    cached_note_keys: HashMap<String, DerivedNoteKey>,
    pub last_activity_at: Instant,
    pub locked_note_path: Option<String>,
    pub modal: Option<CryptoModalKind>,
    pub password_draft: Zeroizing<String>,
    pub confirm_draft: Zeroizing<String>,
    pub title_draft: String,
    pub modal_error: Option<String>,
    pub clipboard_clear_deadline: Option<Instant>,
    clipboard_gen: Arc<AtomicU64>,
}

impl Default for VaultCryptoState {
    fn default() -> Self {
        Self {
            master_password: None,
            cached_note_keys: HashMap::new(),
            last_activity_at: Instant::now(),
            locked_note_path: None,
            modal: None,
            password_draft: Zeroizing::new(String::new()),
            confirm_draft: Zeroizing::new(String::new()),
            title_draft: String::new(),
            modal_error: None,
            clipboard_clear_deadline: None,
            clipboard_gen: Arc::new(AtomicU64::new(0)),
        }
    }
}

impl VaultCryptoState {
    pub fn is_unlocked(&self) -> bool {
        self.master_password.is_some()
    }

    pub fn master_password(&self) -> Option<&str> {
        self.master_password.as_deref().map(String::as_str)
    }

    pub fn clear_cached_keys(&mut self) {
        self.cached_note_keys.clear();
    }

    pub fn clear_modal(&mut self) {
        self.modal = None;
        self.password_draft.zeroize();
        self.confirm_draft.zeroize();
        self.title_draft.clear();
        self.modal_error = None;
    }

    pub fn clipboard_seconds_left(&self) -> Option<u64> {
        let deadline = self.clipboard_clear_deadline?;
        let now = Instant::now();
        if now >= deadline {
            None
        } else {
            Some(((deadline - now).as_secs_f32().ceil() as u64).max(1))
        }
    }
}

pub(super) fn read_encrypted_note_from_vault(
    vault_dir: &Path,
    rel_path: &str,
    password: &str,
) -> Result<(NoteDocument, i64, String), String> {
    let full = full_vault_path(vault_dir, rel_path)?;
    let raw = fs::read(&full).map_err(|e| format!("read '{rel_path}': {e}"))?;
    let blob_sha = crate::storage::vault::compute_vault_bytes_sha(
        krono_core::path::VaultFileKind::EncryptedMarkdown,
        &raw,
    );
    let plain = Zeroizing::new(decrypt_note_str(&String::from_utf8_lossy(&raw), password)?);
    let doc = NoteDocument::parse(&plain, vault_file_stem(rel_path));
    let (modified, _) = crate::storage::vault::file_mtime_and_size(&full);
    Ok((doc, modified, blob_sha))
}

enum CreateEncryptedError {
    AlreadyExists,
    Other(String),
}

fn write_note_bytes_create_new(
    vault_dir: &Path,
    rel_path: &str,
    bytes: &[u8],
) -> io::Result<(i64, u64)> {
    let full = full_vault_path(vault_dir, rel_path)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    if let Some(parent) = full.parent() {
        fs::create_dir_all(parent)?;
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&full)?;
    let result = file.write_all(bytes).and_then(|()| file.sync_all());
    drop(file);
    if let Err(e) = result {
        let _ = fs::remove_file(&full);
        return Err(e);
    }
    Ok(file_mtime_and_size(&full))
}

fn purge_source_md_if_sha_matches(
    vault_dir: &Path,
    path: &str,
    source_sha: &str,
    lang: Lang,
) -> Result<(), String> {
    if !matches!(
        read_disk_file_state(vault_dir, path),
        Ok(DiskFileState::Present { blob_sha, .. }) if blob_sha == source_sha
    ) {
        return Err(match lang {
            Lang::Ru => "Исходный .md изменился во время шифрования — оба файла сохранены".into(),
            Lang::En => "Original .md changed during encryption — both files kept".into(),
        });
    }
    purge_vault_file(vault_dir, path).map_err(|e| match lang {
        Lang::Ru => format!("Заметка зашифрована, но не удалось удалить исходный .md: {e}"),
        Lang::En => format!("Note encrypted, but failed to delete original .md: {e}"),
    })
}

pub(super) fn wipe_encrypted_document(doc: &mut NoteDocument) {
    doc.body.zeroize();
    doc.frontmatter.title.zeroize();
    doc.frontmatter.tags.zeroize();
    for (key, value) in &mut doc.frontmatter.extra_lines {
        key.zeroize();
        value.zeroize();
    }
    doc.frontmatter.raw_yaml_extra.zeroize();
    *doc = NoteDocument::default();
}

impl KronoApp {
    pub fn is_current_note_locked(&self) -> bool {
        self.note
            .selected_path
            .as_deref()
            .is_some_and(is_encrypted_note)
            && (!self.vault_crypto.is_unlocked()
                || self.vault_crypto.locked_note_path == self.note.selected_path)
    }

    pub(crate) fn open_unlock_modal(&mut self, path: &str) {
        self.vault_crypto.clear_modal();
        self.vault_crypto.modal = Some(CryptoModalKind::Unlock {
            target_path: path.to_string(),
        });
    }

    pub(crate) fn open_create_encrypted_modal(&mut self) {
        self.vault_crypto.clear_modal();
        self.vault_crypto.title_draft = if self.config.language == Lang::Ru {
            "Секретная заметка".into()
        } else {
            "Secret Note".into()
        };
        self.vault_crypto.modal = Some(CryptoModalKind::CreateEncrypted);
    }

    pub(crate) fn open_encrypt_existing_modal(&mut self, path: &str) {
        if is_encrypted_note(path) {
            return;
        }
        self.vault_crypto.clear_modal();
        if let Some(active_pw) = self
            .vault_crypto
            .master_password()
            .map(|s| Zeroizing::new(s.to_string()))
        {
            if !self.ensure_flushed_or_toast() {
                return;
            }
            if let Err(e) = self.encrypt_existing_with_password(path, active_pw) {
                self.push_toast(e, ToastKind::Error);
            }
            return;
        }
        self.vault_crypto.modal = Some(CryptoModalKind::EncryptExisting {
            path: path.to_string(),
        });
    }

    pub(crate) fn lock_vault(&mut self) {
        if self.vault_crypto.is_unlocked() {
            let outcome = self.flush_unsaved_documents();
            let main_enc_dirty = self.note.dirty
                && self
                    .note
                    .selected_path
                    .as_deref()
                    .is_some_and(is_encrypted_note);
            let split_enc_dirty = matches!(
                &self.split.right,
                Some(crate::app::split::SplitContent::Note(n))
                    if n.dirty && is_encrypted_note(&n.path)
            );
            if !outcome.is_ok() && (main_enc_dirty || split_enc_dirty) {
                self.vault_crypto.last_activity_at = Instant::now();
                let msg: String = match self.config.language {
                    Lang::Ru => {
                        "Не удалось сохранить зашифрованную заметку — блокировка сейфа отменена"
                            .into()
                    }
                    Lang::En => "Failed to save encrypted note — vault lock cancelled".into(),
                };
                self.push_toast(msg, ToastKind::Error);
                return;
            }
        }

        self.vault_crypto.master_password = None;
        self.vault_crypto.clear_cached_keys();
        self.vault_crypto.password_draft.zeroize();
        self.vault_crypto.confirm_draft.zeroize();
        self.vault_crypto.modal_error = None;

        if self
            .note
            .selected_path
            .as_deref()
            .is_some_and(is_encrypted_note)
        {
            wipe_encrypted_document(&mut self.note.current_doc);
            self.note.new_tag_input.zeroize();
            self.note.dirty = false;
            self.note.external_conflict = false;
            self.note.last_edit_at = None;
            self.vault_crypto.locked_note_path = self.note.selected_path.clone();
            self.refresh_document_derivations();
        }

        self.close_encrypted_split_pane();

        for (_, data) in self.vault.embedded_notes_cache.values_mut() {
            if is_encrypted_note(&data.path) {
                data.body.zeroize();
                data.title.zeroize();
            }
        }
        self.vault.embedded_notes_cache.clear();

        let msg: String = match self.config.language {
            Lang::Ru => "Сейф заблокирован — ключи и открытый текст очищены из памяти".into(),
            Lang::En => "Vault locked — keys and plaintext wiped from RAM".into(),
        };
        self.push_toast(msg, ToastKind::Info);
    }

    fn close_encrypted_split_pane(&mut self) {
        if let Some(SplitContent::Note(n)) = &mut self.split.right {
            if is_encrypted_note(&n.path) {
                wipe_encrypted_document(&mut n.doc);
                n.new_tag_input.zeroize();
                n.dirty = false;
                self.split.right = None;
                self.split.active_pane = SplitPane::Left;
            }
        }
    }

    fn set_unlocked_password(&mut self, pw: Zeroizing<String>) {
        if self.vault_crypto.master_password() != Some(pw.as_str()) {
            self.vault_crypto.clear_cached_keys();
            self.close_encrypted_split_pane();
            self.vault_crypto.master_password = Some(pw);
        }
    }

    pub(super) fn tick_vault_autolock(&mut self, ctx: &egui::Context) {
        match evaluate_autolock(
            self.vault_crypto.is_unlocked(),
            self.config.vault_autolock_minutes,
            self.vault_crypto.last_activity_at.elapsed(),
        ) {
            AutolockDecision::LockNow => self.lock_vault(),
            AutolockDecision::Disabled => {}
            AutolockDecision::Wait(_) => {}
        }

        if self.vault_crypto.is_unlocked() && ctx.input(|i| !i.events.is_empty()) {
            self.vault_crypto.last_activity_at = Instant::now();
        }

        if self.vault_crypto.is_unlocked() && self.config.vault_autolock_minutes > 0 {
            let limit = Duration::from_secs(u64::from(self.config.vault_autolock_minutes) * 60);
            let remaining = limit.saturating_sub(self.vault_crypto.last_activity_at.elapsed());
            ctx.request_repaint_after(remaining.max(Duration::from_secs(1)));
        }

        if let Some(deadline) = self.vault_crypto.clipboard_clear_deadline {
            if Instant::now() >= deadline {
                self.vault_crypto.clipboard_clear_deadline = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(500));
            }
        }
    }

    pub(crate) fn copy_secret_with_autoclear(&mut self, secret: String) {
        let lang = self.config.language;
        let Ok(mut cb) = arboard::Clipboard::new() else {
            let msg: String = match lang {
                Lang::Ru => "Не удалось открыть буфер обмена".into(),
                Lang::En => "Failed to open clipboard".into(),
            };
            self.push_toast(msg, ToastKind::Error);
            return;
        };
        if let Err(e) = cb.set_text(secret.clone()) {
            self.push_toast(e.to_string(), ToastKind::Error);
            return;
        }

        let secret_guard = Zeroizing::new(secret);
        let gen = self
            .vault_crypto
            .clipboard_gen
            .fetch_add(1, Ordering::SeqCst)
            + 1;
        let gen_ref = Arc::clone(&self.vault_crypto.clipboard_gen);
        self.vault_crypto.clipboard_clear_deadline = Some(Instant::now() + Duration::from_secs(15));

        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(15));
            if gen_ref.load(Ordering::SeqCst) != gen {
                return;
            }
            if let Ok(mut cb) = arboard::Clipboard::new() {
                if let Ok(current) = cb.get_text() {
                    if current == *secret_guard {
                        let _ = cb.set_text(String::new());
                    }
                }
            }
        });

        let msg: String = match lang {
            Lang::Ru => "Секрет скопирован (очистится через 15 с)".into(),
            Lang::En => "Secret copied (auto-clears in 15s)".into(),
        };
        self.push_toast(msg, ToastKind::Info);
    }

    pub(crate) fn read_encrypted_note_with_sha(
        &self,
        rel_path: &str,
    ) -> Result<(NoteDocument, i64, String), String> {
        let password = self
            .vault_crypto
            .master_password()
            .ok_or_else(|| "vault is locked".to_string())?;
        self.read_encrypted_note_with_sha_and_password(rel_path, password)
    }

    pub(crate) fn read_encrypted_note_with_sha_and_password(
        &self,
        rel_path: &str,
        password: &str,
    ) -> Result<(NoteDocument, i64, String), String> {
        read_encrypted_note_from_vault(&self.config.vault_dir, rel_path, password)
    }

    pub(crate) fn save_encrypted_note_doc_with_sha(
        &mut self,
        rel_path: &str,
        doc: &NoteDocument,
        password: &str,
    ) -> Result<(i64, u64, String), String> {
        let plain = Zeroizing::new(doc.serialize());
        let can_use_cache = self.vault_crypto.master_password() == Some(password);
        let env_json = if can_use_cache {
            if let Some(cached) = self.vault_crypto.cached_note_keys.get(rel_path) {
                cached.encrypt_str(&plain)?
            } else {
                let derived = DerivedNoteKey::derive_new(password)?;
                let out = derived.encrypt_str(&plain)?;
                self.vault_crypto
                    .cached_note_keys
                    .insert(rel_path.to_string(), derived);
                out
            }
        } else {
            DerivedNoteKey::derive_new(password)?.encrypt_str(&plain)?
        };
        let norm = normalize_lf_bytes(env_json.as_bytes());
        let blob_sha = git_blob_sha1(&norm);
        let _write_guard = self.watcher.scoped_write_for([rel_path.to_owned()]);
        let (modified, size) = write_note_bytes_atomic(&self.config.vault_dir, rel_path, &norm)?;
        self.index_encrypted_save(rel_path, modified, size, &blob_sha);
        Ok((modified, size, blob_sha))
    }

    fn save_new_encrypted_note_doc_with_sha(
        &mut self,
        rel_path: &str,
        doc: &NoteDocument,
        password: &str,
    ) -> Result<(i64, u64, String), CreateEncryptedError> {
        let plain = Zeroizing::new(doc.serialize());
        let derived = DerivedNoteKey::derive_new(password).map_err(CreateEncryptedError::Other)?;
        let env_json = derived
            .encrypt_str(&plain)
            .map_err(CreateEncryptedError::Other)?;
        let norm = normalize_lf_bytes(env_json.as_bytes());
        let blob_sha = git_blob_sha1(&norm);
        let _write_guard = self.watcher.scoped_write_for([rel_path.to_owned()]);
        let (modified, size) = write_note_bytes_create_new(&self.config.vault_dir, rel_path, &norm)
            .map_err(|e| match e.kind() {
                io::ErrorKind::AlreadyExists => CreateEncryptedError::AlreadyExists,
                _ => CreateEncryptedError::Other(format!("write '{rel_path}': {e}")),
            })?;
        if self.vault_crypto.master_password() == Some(password) {
            self.vault_crypto
                .cached_note_keys
                .insert(rel_path.to_owned(), derived);
        }
        self.index_encrypted_save(rel_path, modified, size, &blob_sha);
        Ok((modified, size, blob_sha))
    }

    fn index_encrypted_save(&mut self, rel_path: &str, modified: i64, size: u64, blob_sha: &str) {
        let title = vault_file_stem(rel_path);
        if let Err(e) = self
            .index
            .upsert_encrypted_note(rel_path, title, modified, size, blob_sha)
        {
            eprintln!("failed to index encrypted note {rel_path}: {e}");
            self.push_toast(e, ToastKind::Error);
        }
    }

    pub(crate) fn save_encrypted_note_doc(
        &mut self,
        rel_path: &str,
        doc: &NoteDocument,
        password: &str,
    ) -> Result<(i64, u64), String> {
        self.save_encrypted_note_doc_with_sha(rel_path, doc, password)
            .map(|(modified, size, _)| (modified, size))
    }

    fn encrypt_existing_with_password(
        &mut self,
        path: &str,
        pw: Zeroizing<String>,
    ) -> Result<(), String> {
        let lang = self.config.language;
        let (doc, _, _, source_sha) = read_note_with_sha(&self.config.vault_dir, path)?;
        if self.note.selected_path.as_deref() == Some(path) {
            let matches_baseline = self.vault.open_doc_saved_shas.get(path).map_or_else(
                || source_sha == compute_text_blob_sha(&self.note.current_doc.serialize()),
                |baseline| baseline == &source_sha,
            );
            if !matches_baseline {
                return Err(match lang {
                    Lang::Ru => "Исходный .md изменён на диске — шифрование отменено".into(),
                    Lang::En => "Original .md changed on disk — encryption cancelled".into(),
                });
            }
        }
        let stem_rel = path.strip_suffix(".md").unwrap_or(path);
        let enc_path = format!("{stem_rel}.md.enc");
        let (modified, size, blob_sha) = self
            .save_new_encrypted_note_doc_with_sha(&enc_path, &doc, &pw)
            .map_err(|e| match e {
                CreateEncryptedError::AlreadyExists => match lang {
                    Lang::Ru => "Зашифрованный файл уже существует — исходный .md сохранён".into(),
                    Lang::En => "Encrypted file already exists — original .md kept".into(),
                },
                CreateEncryptedError::Other(e) => e,
            })?;
        let enc_written = size > 0
            && full_vault_path(&self.config.vault_dir, &enc_path)
                .is_ok_and(|p| fs::metadata(&p).is_ok_and(|m| m.len() > 0));
        if !enc_written {
            return Err(match lang {
                Lang::Ru => "Зашифрованный файл пуст или не записан — исходный .md сохранён".into(),
                Lang::En => "Encrypted file is empty or missing — original .md kept".into(),
            });
        }

        let _write_guard = self
            .watcher
            .scoped_write_for([path.to_owned(), enc_path.clone()]);
        let purge_res =
            purge_source_md_if_sha_matches(&self.config.vault_dir, path, &source_sha, lang);
        if purge_res.is_ok() {
            if let Err(e) = self.index.remove_note(path) {
                self.push_toast(e, ToastKind::Error);
            }
        }
        self.on_local_commit(LocalCommit::with_baseline(
            &enc_path,
            blob_sha,
            DirtyCaches::ALL,
        ));
        self.vault_crypto.last_activity_at = Instant::now();
        self.vault_crypto.clear_modal();
        if let Err(e) = purge_res {
            self.push_toast(e, ToastKind::Error);
            return Ok(());
        }
        if let Some((_, mut data)) = self.vault.embedded_notes_cache.remove(&path.to_lowercase()) {
            data.title.zeroize();
            data.body.zeroize();
        }
        self.vault.open_doc_saved_shas.remove(path);
        self.vault.conflict_disk_shas.remove(path);
        self.set_unlocked_password(pw);
        if let Some(SplitContent::Note(n)) = &mut self.split.right {
            if n.path == path {
                n.path = enc_path.clone();
                n.doc = doc.clone();
                n.modified = modified;
                n.dirty = false;
                n.external_conflict = false;
                n.last_edit_at = None;
            }
        }
        if self.note.selected_path.as_deref() == Some(path) {
            self.vault_crypto.locked_note_path = None;
            self.note.selected_path = Some(enc_path.clone());
            self.note.current_doc = doc;
            self.note.current_modified = modified;
            self.note.dirty = false;
            self.note.external_conflict = false;
            self.note.last_edit_at = None;
            self.refresh_document_derivations();
        }
        self.record_nav(NavTarget::Note(enc_path));
        let msg = match lang {
            Lang::Ru => "Заметка зашифрована (.md.enc)",
            Lang::En => "Note encrypted (.md.enc)",
        };
        self.push_toast(msg, ToastKind::Success);
        Ok(())
    }

    pub(crate) fn submit_crypto_modal(&mut self) {
        let lang = self.config.language;
        let Some(kind) = self.vault_crypto.modal.clone() else {
            return;
        };

        match kind {
            CryptoModalKind::Unlock { target_path } => {
                let pw = self.vault_crypto.password_draft.clone();
                if pw.trim().is_empty() {
                    self.vault_crypto.modal_error = Some(match lang {
                        Lang::Ru => "Введите мастер-пароль.".into(),
                        Lang::En => "Enter master password.".into(),
                    });
                    return;
                }
                if !self.ensure_flushed_or_toast() {
                    return;
                }
                match self.read_encrypted_note_with_sha_and_password(&target_path, &pw) {
                    Ok((doc, modified, blob_sha)) => {
                        self.set_unlocked_password(pw);
                        self.vault_crypto.last_activity_at = Instant::now();
                        self.vault_crypto.locked_note_path = None;
                        self.vault_crypto.clear_modal();

                        self.note.selected_path = Some(target_path.clone());
                        self.note.current_doc = doc;
                        self.note.current_modified = modified;
                        self.note.dirty = false;
                        self.note.external_conflict = false;
                        self.note.last_edit_at = None;
                        self.expand_parents(&target_path);
                        self.refresh_document_derivations();
                        self.refresh_embedded_boards();
                        self.set_doc_baseline_sha(&target_path, blob_sha);
                        self.record_nav(NavTarget::Note(target_path));
                        self.view_mode = ViewMode::Editor;
                    }
                    Err(_) => {
                        self.vault_crypto.modal_error = Some(match lang {
                            Lang::Ru => "Неверный пароль или повреждённый файл.".into(),
                            Lang::En => "Wrong password or corrupted encrypted file.".into(),
                        });
                    }
                }
            }
            CryptoModalKind::CreateEncrypted => {
                if !self.ensure_flushed_or_toast() {
                    return;
                }
                let pw = if let Some(active_pw) = self
                    .vault_crypto
                    .master_password()
                    .map(|s| Zeroizing::new(s.to_string()))
                {
                    active_pw
                } else {
                    let pw = self.vault_crypto.password_draft.clone();
                    if pw.trim().is_empty() {
                        self.vault_crypto.modal_error = Some(match lang {
                            Lang::Ru => "Введите мастер-пароль.".into(),
                            Lang::En => "Enter master password.".into(),
                        });
                        return;
                    }
                    let confirm = &self.vault_crypto.confirm_draft;
                    if *pw != **confirm {
                        self.vault_crypto.modal_error = Some(match lang {
                            Lang::Ru => "Пароли не совпадают.".into(),
                            Lang::En => "Passwords do not match.".into(),
                        });
                        return;
                    }
                    pw
                };
                let title = self.vault_crypto.title_draft.trim().to_string();
                let clean_title = if title.is_empty() {
                    if lang == Lang::Ru {
                        "Секретная заметка".to_string()
                    } else {
                        "Secret Note".to_string()
                    }
                } else {
                    title
                };
                let slug = slugify_title(&clean_title);
                let existing = self.existing_paths_set();

                let mut doc = NoteDocument::default();
                doc.frontmatter.title = clean_title;
                doc.body = if lang == Lang::Ru {
                    "```secret\n# Новый секрет\nСервис: Example\nЛогин: user@example.com\nПароль: change-me\n```\n".into()
                } else {
                    "```secret\n# New Secret\nService: Example\nLogin: user@example.com\nPassword: change-me\n```\n".into()
                };

                for n in 1..=1000 {
                    let rel_path = if n == 1 {
                        format!("{slug}.md.enc")
                    } else {
                        format!("{slug}-{n}.md.enc")
                    };
                    // Skip known paths cheaply. Exclusive creation also checks for races.
                    if existing.contains(&rel_path)
                        || full_vault_path(&self.config.vault_dir, &rel_path)
                            .is_ok_and(|full| fs::symlink_metadata(full).is_ok())
                    {
                        continue;
                    }
                    match self.save_new_encrypted_note_doc_with_sha(&rel_path, &doc, &pw) {
                        Ok((modified, _, blob_sha)) => {
                            self.set_unlocked_password(pw);
                            self.vault_crypto.last_activity_at = Instant::now();
                            self.vault_crypto.locked_note_path = None;
                            self.vault_crypto.clear_modal();
                            self.note.selected_path = Some(rel_path.clone());
                            self.note.current_doc = doc;
                            self.note.current_modified = modified;
                            self.note.dirty = false;
                            self.note.external_conflict = false;
                            self.note.last_edit_at = None;
                            self.on_local_commit(LocalCommit::with_baseline(
                                &rel_path,
                                blob_sha,
                                DirtyCaches::ALL,
                            ));
                            self.refresh_document_derivations();
                            self.record_nav(NavTarget::Note(rel_path));
                            self.view_mode = ViewMode::Editor;
                            return;
                        }
                        Err(CreateEncryptedError::AlreadyExists) => continue,
                        Err(CreateEncryptedError::Other(e)) => {
                            self.vault_crypto.modal_error = Some(e);
                            return;
                        }
                    }
                }
                self.vault_crypto.modal_error = Some(match lang {
                    Lang::Ru => {
                        "Не удалось подобрать свободное имя для зашифрованной заметки.".into()
                    }
                    Lang::En => {
                        "Could not find an available filename for the encrypted note.".into()
                    }
                });
            }
            CryptoModalKind::EncryptExisting { path } => {
                if !self.ensure_flushed_or_toast() {
                    return;
                }
                if let Some(active_pw) = self
                    .vault_crypto
                    .master_password()
                    .map(|s| Zeroizing::new(s.to_string()))
                {
                    if let Err(e) = self.encrypt_existing_with_password(&path, active_pw) {
                        self.vault_crypto.modal_error = Some(e);
                    }
                    return;
                }
                let pw = self.vault_crypto.password_draft.clone();
                if pw.trim().is_empty() {
                    self.vault_crypto.modal_error = Some(match lang {
                        Lang::Ru => "Введите мастер-пароль.".into(),
                        Lang::En => "Enter master password.".into(),
                    });
                    return;
                }
                let confirm = &self.vault_crypto.confirm_draft;
                if *pw != **confirm {
                    self.vault_crypto.modal_error = Some(match lang {
                        Lang::Ru => "Пароли не совпадают.".into(),
                        Lang::En => "Passwords do not match.".into(),
                    });
                    return;
                }
                if let Err(e) = self.encrypt_existing_with_password(&path, pw) {
                    self.vault_crypto.modal_error = Some(e);
                }
            }
        }
    }
}

impl KronoApp {
    pub(super) fn handle_crypto_action(&mut self, _ctx: &egui::Context, action: CryptoAction) {
        match action {
            CryptoAction::OpenCreateEncryptedNote => {
                self.open_create_encrypted_modal();
            }
            CryptoAction::OpenEncryptCurrentNote => {
                if let Some(path) = self.note.selected_path.clone() {
                    self.open_encrypt_existing_modal(&path);
                }
            }
            CryptoAction::OpenUnlockModal(path) => {
                self.open_unlock_modal(&path);
            }
            CryptoAction::LockVaultNow => {
                self.lock_vault();
            }
            CryptoAction::CopySecretToClipboard(secret) => {
                self.copy_secret_with_autoclear(secret);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::split::SplitNoteState;
    use crate::app::FlushFailureReason;
    use crate::storage::vault::save_note;
    use crate::ui::markdown_preview::EmbeddedNoteData;
    use krono_core::crypto::{encrypt_note_str, EncryptedEnvelope};
    use std::path::PathBuf;

    const PASSWORD: &str = "test vault password";
    const MAIN: &str = "main.md.enc";
    const SPLIT: &str = "split.md.enc";
    const SECRET_TITLE: &str = "SECRET_TITLE_992";
    const SECRET_BODY: &str =
        "SECRET_BODY_TOKEN_991 #secrettag993 [[SecretTarget994]]\n\n- [ ] SecretTask995\n";

    struct TestVault(PathBuf);

    impl TestVault {
        fn new() -> Self {
            static SEQ: AtomicU64 = AtomicU64::new(0);
            let seq = SEQ.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("krono_vault_crypto_{}_{seq}", std::process::id()));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir(&path).unwrap();
            Self(path)
        }

        fn app(&self) -> KronoApp {
            KronoApp::new_for_test(self.0.clone())
        }
    }

    impl Drop for TestVault {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn secret_note() -> NoteDocument {
        let mut doc = NoteDocument::parse(SECRET_BODY, SECRET_TITLE);
        doc.frontmatter.tags.push("secrettag993".into());
        doc.frontmatter
            .extra_lines
            .push(("account".into(), "sensitive".into()));
        doc.frontmatter
            .raw_yaml_extra
            .push("# secret comment".into());
        doc
    }

    fn unlock(app: &mut KronoApp, path: &str, password: &str) {
        app.open_unlock_modal(path);
        app.vault_crypto.password_draft.push_str(password);
        app.submit_crypto_modal();
    }

    fn open_two_encrypted_notes(app: &mut KronoApp) {
        app.vault_crypto.master_password = Some(Zeroizing::new(PASSWORD.into()));
        for path in [MAIN, SPLIT] {
            app.save_encrypted_note_doc_with_sha(path, &secret_note(), PASSWORD)
                .unwrap();
        }
        app.open_note(MAIN);
        app.open_in_split(NavTarget::Note(SPLIT.into()));
    }

    fn split_note(app: &mut KronoApp) -> &mut SplitNoteState {
        let Some(SplitContent::Note(note)) = app.split.right.as_mut() else {
            panic!("expected an open split note");
        };
        note
    }

    fn edit_both_panes(app: &mut KronoApp) {
        app.note.current_doc.body = "Updated main\n".into();
        app.note.dirty = true;
        app.note.last_edit_at = Some(Instant::now());
        let split = split_note(app);
        split.doc.body = "Updated split\n".into();
        split.dirty = true;
        split.last_edit_at = Some(Instant::now());
    }

    fn ciphertext(app: &KronoApp, path: &str) -> Vec<u8> {
        fs::read(app.config.vault_dir.join(path)).unwrap()
    }

    fn assert_ciphertext_baseline(app: &KronoApp, path: &str) {
        let raw = ciphertext(app, path);
        let sha = git_blob_sha1(&normalize_lf_bytes(&raw));
        assert_eq!(app.vault.open_doc_saved_shas.get(path), Some(&sha));
        assert!(!app.vault.conflict_disk_shas.contains_key(path));
    }

    fn reencrypt_on_disk(app: &KronoApp, path: &str, doc: &NoteDocument) -> Vec<u8> {
        let before = ciphertext(app, path);
        let envelope = encrypt_note_str(&doc.serialize(), PASSWORD).unwrap();
        let bytes = envelope.into_bytes();
        assert_ne!(bytes, before);
        write_note_bytes_atomic(&app.config.vault_dir, path, &bytes).unwrap();
        bytes
    }

    #[test]
    fn lock_and_unlock_restore_decrypted_note_and_ciphertext_baseline() {
        let vault = TestVault::new();
        let mut app = vault.app();
        open_two_encrypted_notes(&mut app);
        assert_eq!(app.note.current_doc.body, SECRET_BODY);
        assert_eq!(app.note.current_doc.frontmatter.title, SECRET_TITLE);
        assert_ciphertext_baseline(&app, MAIN);
        app.vault.embedded_notes_cache.insert(
            MAIN.into(),
            (
                app.note.current_modified,
                EmbeddedNoteData {
                    path: MAIN.into(),
                    title: SECRET_TITLE.into(),
                    body: SECRET_BODY.into(),
                },
            ),
        );
        app.note.last_edit_at = Some(Instant::now());

        app.lock_vault();

        assert!(!app.vault_crypto.is_unlocked());
        assert!(app.vault_crypto.cached_note_keys.is_empty());
        assert_eq!(app.note.current_doc, NoteDocument::default());
        assert_eq!(app.vault_crypto.locked_note_path.as_deref(), Some(MAIN));
        assert!(app.note.last_edit_at.is_none());
        assert!(!app.note.external_conflict);
        assert!(app.split.right.is_none());
        assert!(app.vault.embedded_notes_cache.is_empty());
        app.vault.open_doc_saved_shas.remove(MAIN);

        unlock(&mut app, MAIN, "incorrect password");
        assert!(!app.vault_crypto.is_unlocked());
        assert!(app.vault_crypto.modal_error.is_some());
        assert!(app.note.current_doc.body.is_empty());

        app.vault_crypto.password_draft.zeroize();
        app.vault_crypto.password_draft.push_str(PASSWORD);
        app.submit_crypto_modal();
        assert!(app.vault_crypto.is_unlocked());
        assert_eq!(app.note.current_doc.body, SECRET_BODY);
        assert_eq!(app.note.current_doc.frontmatter.title, SECRET_TITLE);
        assert!(app.vault_crypto.locked_note_path.is_none());
        assert!(app.vault_crypto.modal_error.is_none());
        assert_ciphertext_baseline(&app, MAIN);
    }

    #[test]
    fn lock_flushes_dirty_encrypted_main_and_split_notes() {
        let vault = TestVault::new();
        let mut app = vault.app();
        open_two_encrypted_notes(&mut app);
        edit_both_panes(&mut app);
        let revision = app.input.save_revision;

        app.lock_vault();

        assert!(!app.vault_crypto.is_unlocked());
        assert_eq!(app.note.current_doc, NoteDocument::default());
        assert!(!app.note.dirty);
        assert!(app.split.right.is_none());
        assert_eq!(app.input.save_revision, revision + 2);
        assert_ciphertext_baseline(&app, MAIN);
        assert_ciphertext_baseline(&app, SPLIT);

        unlock(&mut app, MAIN, PASSWORD);
        assert_eq!(app.note.current_doc.body, "Updated main\n");
        app.open_in_split(NavTarget::Note(SPLIT.into()));
        assert_eq!(split_note(&mut app).doc.body, "Updated split\n");
    }

    #[test]
    fn lock_preserves_dirty_split_note_when_ciphertext_conflicts() {
        let vault = TestVault::new();
        let mut app = vault.app();
        open_two_encrypted_notes(&mut app);
        edit_both_panes(&mut app);
        let external = reencrypt_on_disk(&app, SPLIT, &secret_note());

        app.lock_vault();

        assert!(app.vault_crypto.is_unlocked());
        assert!(app.vault_crypto.cached_note_keys.contains_key(SPLIT));
        assert_eq!(ciphertext(&app, SPLIT), external);
        let split = split_note(&mut app);
        assert_eq!(split.doc.body, "Updated split\n");
        assert!(split.dirty && split.external_conflict);
        assert!(app.modals.toasts.iter().any(|toast| {
            matches!(toast.kind, ToastKind::Error) && toast.message.contains("vault lock cancelled")
        }));
    }

    #[test]
    fn encrypted_save_commits_ciphertext_despite_index_upsert_failure() {
        let vault = TestVault::new();
        let mut app = vault.app();
        open_two_encrypted_notes(&mut app);
        let conn = rusqlite::Connection::open(vault.0.join(".krono/index.db")).unwrap();
        conn.execute_batch(
            "CREATE TRIGGER fail_encrypted_insert BEFORE INSERT ON notes
             WHEN NEW.encrypted = 1 BEGIN
                 SELECT RAISE(ABORT, 'injected encrypted index failure');
             END;",
        )
        .unwrap();
        let (modified, size, sha) = app
            .save_encrypted_note_doc_with_sha("unindexed.md.enc", &secret_note(), PASSWORD)
            .unwrap();
        let raw = ciphertext(&app, "unindexed.md.enc");
        assert_eq!(size, raw.len() as u64);
        assert_eq!(sha, git_blob_sha1(&normalize_lf_bytes(&raw)));
        let (doc, read_modified, read_sha) = app
            .read_encrypted_note_with_sha("unindexed.md.enc")
            .unwrap();
        assert_eq!(doc.body, SECRET_BODY);
        assert_eq!(modified, read_modified);
        assert_eq!(sha, read_sha);
        assert!(!app
            .index
            .list_notes()
            .unwrap()
            .iter()
            .any(|note| note.path == "unindexed.md.enc"));

        let before = ciphertext(&app, MAIN);
        app.modals.toasts.clear();
        edit_both_panes(&mut app);
        assert_eq!(app.save_current_note_guarded(false, false), Ok(()));
        assert!(!app.note.dirty);
        assert_ne!(ciphertext(&app, MAIN), before);
        assert_ciphertext_baseline(&app, MAIN);
        assert_eq!(
            app.read_encrypted_note_with_sha(MAIN).unwrap().0.body,
            "Updated main\n"
        );
        assert!(app.modals.toasts.iter().any(|toast| {
            matches!(toast.kind, ToastKind::Error)
                && toast.message.contains("injected encrypted index failure")
        }));
    }

    #[test]
    fn encrypted_keep_mine_requires_shown_ciphertext_version_in_both_panes() {
        let vault = TestVault::new();
        let mut app = vault.app();
        open_two_encrypted_notes(&mut app);
        edit_both_panes(&mut app);
        for (path, save, updated_body) in [
            (
                MAIN,
                (|app: &mut KronoApp, force| app.save_current_note_guarded(false, force))
                    as fn(&mut KronoApp, bool) -> _,
                "Updated main\n",
            ),
            (SPLIT, KronoApp::save_split_pane_guarded, "Updated split\n"),
        ] {
            let original = app.read_encrypted_note_with_sha(path).unwrap().0;
            let external = reencrypt_on_disk(&app, path, &original);
            assert_eq!(save(&mut app, false), Err(FlushFailureReason::Conflict));
            let conflicted = if path == MAIN {
                app.note.external_conflict
            } else {
                split_note(&mut app).external_conflict
            };
            assert!(conflicted);
            assert_eq!(ciphertext(&app, path), external);

            let updated_external = reencrypt_on_disk(&app, path, &original);
            assert_eq!(save(&mut app, true), Err(FlushFailureReason::Conflict));
            assert_eq!(ciphertext(&app, path), updated_external);
            assert_eq!(save(&mut app, true), Ok(()));
            assert_ciphertext_baseline(&app, path);
            assert_eq!(
                app.read_encrypted_note_with_sha(path).unwrap().0.body,
                updated_body
            );
        }
    }

    #[test]
    fn encrypted_split_reload_establishes_new_ciphertext_baseline() {
        let vault = TestVault::new();
        let mut app = vault.app();
        open_two_encrypted_notes(&mut app);
        let changed = NoteDocument::parse("External split edit\n", "Split");
        reencrypt_on_disk(&app, SPLIT, &changed);
        app.reload_split_pane_from_disk();
        assert_eq!(split_note(&mut app).doc.body, "External split edit\n");
        assert_ciphertext_baseline(&app, SPLIT);
        edit_both_panes(&mut app);
        assert_eq!(app.save_split_pane_guarded(false), Ok(()));
    }

    fn assert_no_indexed_secrets(app: &KronoApp, path: &str) {
        assert!(app
            .index
            .search("SECRET_BODY_TOKEN_991")
            .unwrap()
            .is_empty());
        assert!(app.index.search(SECRET_TITLE).unwrap().is_empty());
        assert!(!app
            .index
            .list_all_links()
            .unwrap()
            .iter()
            .any(|edge| edge.source_path == path));
        assert!(!app
            .index
            .list_tasks()
            .unwrap()
            .iter()
            .any(|task| task.path == path));
        assert!(!app
            .index
            .tag_counts()
            .unwrap()
            .iter()
            .any(|(tag, _)| tag == "secrettag993"));
        let note = app
            .index
            .list_notes()
            .unwrap()
            .into_iter()
            .find(|note| note.path == path)
            .unwrap();
        assert!(note.is_encrypted());
        assert_eq!(note.title, vault_file_stem(path));
        assert!(note.excerpt.is_empty());
        assert!(note.tags.is_empty());
        let conn =
            rusqlite::Connection::open(app.config.vault_dir.join(".krono/index.db")).unwrap();
        assert!(conn
            .query_row(
                "SELECT encrypted FROM notes WHERE path = ?1",
                [path],
                |row| row.get::<_, bool>(0)
            )
            .unwrap());
    }

    #[test]
    fn create_encrypted_records_baseline_and_never_indexes_private_content() {
        let vault = TestVault::new();
        let mut app = vault.app();
        app.open_create_encrypted_modal();
        app.vault_crypto.title_draft = "Private Note".into();
        app.vault_crypto.password_draft.push_str(PASSWORD);
        app.vault_crypto.confirm_draft.push_str(PASSWORD);
        let revision = app.input.save_revision;
        app.submit_crypto_modal();
        let path = app.note.selected_path.clone().unwrap();
        assert_eq!(app.input.save_revision, revision + 1);
        assert_ciphertext_baseline(&app, &path);
        let created = app.read_encrypted_note_with_sha(&path).unwrap().0;
        assert_eq!(created.frontmatter.title, "Private Note");
        assert!(created.body.contains("change-me"));
        assert!(app.index.search("change-me").unwrap().is_empty());

        app.note.current_doc = secret_note();
        app.note.dirty = true;
        assert_eq!(app.save_current_note_guarded(false, false), Ok(()));
        assert_no_indexed_secrets(&app, &path);
        assert!(app.collect_embedded_notes_for_paths(&[path]).is_empty());
        assert!(app.vault.embedded_notes_cache.is_empty());
    }

    #[test]
    fn encrypt_existing_blocks_dirty_conflicts_with_or_without_master_password() {
        let vault = TestVault::new();
        save_note(&vault.0, "plain.md", &secret_note()).unwrap();
        let mut app = vault.app();
        app.open_note("plain.md");
        app.note.current_doc.body = "Uncommitted local text\n".into();
        app.note.dirty = true;
        let external = NoteDocument::parse("External text\n", "Plain");
        save_note(&vault.0, "plain.md", &external).unwrap();

        app.open_encrypt_existing_modal("plain.md");
        app.vault_crypto.password_draft.push_str(PASSWORD);
        app.vault_crypto.confirm_draft.push_str(PASSWORD);
        app.submit_crypto_modal();
        assert!(!app.vault_crypto.is_unlocked());
        assert!(app.note.dirty && app.note.external_conflict);
        assert!(!vault.0.join("plain.md.enc").exists());

        app.vault_crypto.master_password = Some(Zeroizing::new(PASSWORD.into()));
        app.open_encrypt_existing_modal("plain.md");
        assert!(app.note.dirty && app.note.external_conflict);
        assert_eq!(app.note.current_doc.body, "Uncommitted local text\n");
        assert_eq!(
            fs::read_to_string(vault.0.join("plain.md")).unwrap(),
            external.serialize()
        );
        assert!(!vault.0.join("plain.md.enc").exists());
    }

    #[test]
    fn encrypt_existing_refuses_to_overwrite_existing_encrypted_file() {
        let vault = TestVault::new();
        let mut app = vault.app();
        let source = secret_note().serialize();
        fs::write(vault.0.join("doc.md"), source.as_bytes()).unwrap();
        let sentinel = b"existing ciphertext";
        fs::write(vault.0.join("doc.md.enc"), sentinel).unwrap();
        app.open_encrypt_existing_modal("doc.md");
        app.vault_crypto.password_draft.push_str(PASSWORD);
        app.vault_crypto.confirm_draft.push_str(PASSWORD);
        app.submit_crypto_modal();

        assert_eq!(
            app.vault_crypto.modal_error.as_deref(),
            Some("Encrypted file already exists — original .md kept")
        );
        assert_eq!(ciphertext(&app, "doc.md"), source.as_bytes());
        assert_eq!(ciphertext(&app, "doc.md.enc"), sentinel);
    }

    #[test]
    fn encrypt_existing_keeps_source_md_if_modified_externally() {
        let vault = TestVault::new();
        save_note(&vault.0, "doc.md", &secret_note()).unwrap();
        let mut app = vault.app();
        app.open_note("doc.md");
        let source_sha = app.vault.open_doc_saved_shas["doc.md"].clone();
        let external = b"External edit to the clean note\n";
        fs::write(vault.0.join("doc.md"), external).unwrap();
        app.open_encrypt_existing_modal("doc.md");
        app.vault_crypto.password_draft.push_str(PASSWORD);
        app.vault_crypto.confirm_draft.push_str(PASSWORD);
        app.submit_crypto_modal();

        assert_eq!(
            app.vault_crypto.modal_error.as_deref(),
            Some("Original .md changed on disk — encryption cancelled")
        );
        assert_eq!(ciphertext(&app, "doc.md"), external);
        assert!(!vault.0.join("doc.md.enc").exists());

        // Model an edit between reading the source and attempting to purge it.
        let sentinel = b"new ciphertext";
        fs::write(vault.0.join("doc.md.enc"), sentinel).unwrap();
        assert_eq!(
            purge_source_md_if_sha_matches(&vault.0, "doc.md", &source_sha, Lang::En),
            Err("Original .md changed during encryption — both files kept".into())
        );
        assert_eq!(ciphertext(&app, "doc.md"), external);
        assert_eq!(ciphertext(&app, "doc.md.enc"), sentinel);
        assert!(app
            .index
            .list_notes()
            .unwrap()
            .iter()
            .any(|n| n.path == "doc.md"));
    }

    #[test]
    fn create_encrypted_skips_unindexed_existing_file_on_disk() {
        let vault = TestVault::new();
        let mut app = vault.app();
        let sentinel = b"unindexed ciphertext";
        fs::write(vault.0.join("secret.md.enc"), sentinel).unwrap();
        assert!(!app.existing_paths_set().contains("secret.md.enc"));
        app.open_create_encrypted_modal();
        app.vault_crypto.title_draft = "Secret".into();
        app.vault_crypto.password_draft.push_str(PASSWORD);
        app.vault_crypto.confirm_draft.push_str(PASSWORD);
        app.submit_crypto_modal();

        assert!(app.vault_crypto.modal_error.is_none());
        assert_eq!(app.note.selected_path.as_deref(), Some("secret-2.md.enc"));
        assert_eq!(ciphertext(&app, "secret.md.enc"), sentinel);
        assert_ciphertext_baseline(&app, "secret-2.md.enc");
    }

    #[test]
    fn new_encrypted_file_derives_fresh_salt_for_cached_path() {
        let vault = TestVault::new();
        let mut app = vault.app();
        let path = "secret.md.enc";
        let doc = secret_note();
        app.set_unlocked_password(Zeroizing::new(PASSWORD.into()));
        app.save_encrypted_note_doc_with_sha(path, &doc, PASSWORD)
            .unwrap();
        let old: EncryptedEnvelope = serde_json::from_slice(&ciphertext(&app, path)).unwrap();
        fs::remove_file(vault.0.join(path)).unwrap();
        assert!(app.vault_crypto.cached_note_keys.contains_key(path));

        assert!(app
            .save_new_encrypted_note_doc_with_sha(path, &doc, PASSWORD)
            .is_ok());

        let new: EncryptedEnvelope = serde_json::from_slice(&ciphertext(&app, path)).unwrap();
        assert_ne!(new.salt, old.salt);
        assert_eq!(app.read_encrypted_note_with_sha(path).unwrap().0, doc);
        app.save_encrypted_note_doc_with_sha(path, &doc, PASSWORD)
            .unwrap();
        let saved: EncryptedEnvelope = serde_json::from_slice(&ciphertext(&app, path)).unwrap();
        assert_eq!(saved.salt, new.salt);
    }

    #[test]
    fn switch_vault_clears_cached_note_keys() {
        let vault_a = TestVault::new();
        let vault_b = TestVault::new();
        let mut app = vault_a.app();
        let path = "secret.md.enc";
        let doc = secret_note();
        app.save_encrypted_note_doc_with_sha(path, &doc, PASSWORD)
            .unwrap();
        unlock(&mut app, path, PASSWORD);
        app.save_encrypted_note_doc_with_sha(path, &doc, PASSWORD)
            .unwrap();
        assert!(app.vault_crypto.cached_note_keys.contains_key(path));

        app.switch_vault(vault_b.0.to_str().unwrap());

        assert_eq!(app.config.vault_dir, vault_b.0);
        assert!(app.vault_crypto.cached_note_keys.is_empty());
        assert!(app.vault_crypto.master_password().is_none());
    }

    #[test]
    fn unlock_with_different_password_closes_encrypted_split_pane_and_clears_keys() {
        const OTHER_PASSWORD: &str = "another test vault password";
        const TARGET: &str = "other.md.enc";
        let vault = TestVault::new();
        let mut app = vault.app();
        open_two_encrypted_notes(&mut app);
        app.save_encrypted_note_doc_with_sha(TARGET, &secret_note(), OTHER_PASSWORD)
            .unwrap();
        let split = split_note(&mut app);
        split.doc.body = "Save with the original password\n".into();
        split.dirty = true;
        assert!(app.vault_crypto.cached_note_keys.contains_key(SPLIT));

        unlock(&mut app, TARGET, OTHER_PASSWORD);

        assert!(app.vault_crypto.modal_error.is_none());
        assert!(app.split.right.is_none());
        assert_eq!(app.split.active_pane, SplitPane::Left);
        assert!(app.vault_crypto.cached_note_keys.is_empty());
        assert_eq!(app.vault_crypto.master_password(), Some(OTHER_PASSWORD));
        assert_eq!(app.note.selected_path.as_deref(), Some(TARGET));
        assert_eq!(app.note.current_doc.body, SECRET_BODY);
        assert_eq!(
            app.read_encrypted_note_with_sha_and_password(SPLIT, PASSWORD)
                .unwrap()
                .0
                .body,
            "Save with the original password\n"
        );
    }

    #[test]
    fn encrypt_existing_removes_plaintext_file_index_rows_and_embedded_cache() {
        let vault = TestVault::new();
        save_note(&vault.0, "plain.md", &secret_note()).unwrap();
        let mut app = vault.app();
        app.open_note("plain.md");
        assert!(!app
            .index
            .search("SECRET_BODY_TOKEN_991")
            .unwrap()
            .is_empty());
        assert!(!app.index.list_all_links().unwrap().is_empty());
        assert!(!app.index.list_tasks().unwrap().is_empty());
        assert!(!app
            .collect_embedded_notes_for_paths(&["plain.md".into()])
            .is_empty());
        let revision = app.input.save_revision;

        app.open_encrypt_existing_modal("plain.md");
        app.vault_crypto.password_draft.push_str(PASSWORD);
        app.vault_crypto.confirm_draft.push_str(PASSWORD);
        app.submit_crypto_modal();

        let path = "plain.md.enc";
        assert_eq!(app.input.save_revision, revision + 1);
        assert_eq!(app.note.selected_path.as_deref(), Some(path));
        assert!(!vault.0.join("plain.md").exists());
        assert!(!app.vault.open_doc_saved_shas.contains_key("plain.md"));
        assert_ciphertext_baseline(&app, path);
        assert_eq!(
            app.read_encrypted_note_with_sha(path).unwrap().0.body,
            SECRET_BODY
        );
        assert_no_indexed_secrets(&app, path);
        assert!(app.index.list_all_links().unwrap().is_empty());
        assert!(app.index.list_tasks().unwrap().is_empty());
        assert!(app.vault.embedded_notes_cache.is_empty());
    }
}
