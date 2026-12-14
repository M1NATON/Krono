use super::{DirtyCaches, KronoApp, LocalCommit};
use crate::i18n::{strings, Lang};
use crate::storage::vault::{
    compute_text_blob_sha, create_canvas_preset, create_collection_preset,
    create_daily_note_with_template, create_language_lesson_note, create_note_with_preset,
    create_note_with_tags, ensure_daily_hubs_for_date, read_note, read_note_with_sha, save_note,
};
use crate::ui::{
    components::ToastKind,
    graph_view::{build_local_graph, LocalGraphData},
    inspector::OutgoingLinkInfo,
    CreateItemKind, EditorMode, NavTarget, NoteAction, ViewMode,
};
use krono_core::{
    collection::CollectionViewKind,
    daily::{daily_legacy_rel_path, daily_note_rel_path, SimpleDate},
    markdown::{extract_headings, extract_wikilinks},
    note::{normalize_tags, NoteMeta, NoteStatus},
    path::{conflict_path, unique_note_path},
};
use std::{
    collections::{BTreeSet, HashSet},
    time::Instant,
};

use super::today_local;
use super::ImagePickTarget;
use eframe::egui;
use krono_core::path::VaultFileKind;

impl KronoApp {
    pub(crate) fn refresh_document_derivations(&mut self) {
        self.note.cached_headings = extract_headings(&self.note.current_doc.body);
        self.note.cached_backlinks = if let Some(path) = &self.note.selected_path {
            self.index
                .backlinks_for(path, &self.note.current_doc.frontmatter.title)
                .unwrap_or_default()
        } else {
            Vec::new()
        };

        let outgoing_raw = extract_wikilinks(&self.note.current_doc.body);
        self.note.cached_outgoing = outgoing_raw
            .into_iter()
            .map(|wl| {
                let resolved_path = self.find_note_by_wikilink(&wl.target);
                OutgoingLinkInfo {
                    target: wl.target,
                    resolved_path,
                }
            })
            .collect();

        self.note.local_graph_data = if let Some(path) = &self.note.selected_path {
            build_local_graph(
                path,
                &self.vault.notes,
                &self.vault.collections,
                &self.vault.all_links,
                self.note.local_graph_depth,
            )
        } else {
            LocalGraphData::default()
        };
    }

    pub(super) fn find_note_by_wikilink(&self, target: &str) -> Option<String> {
        let q = target.trim().to_lowercase();
        if q.is_empty() {
            return None;
        }
        self.vault
            .notes
            .iter()
            .find(|n| {
                n.title.to_lowercase() == q
                    || n.path.to_lowercase() == q
                    || n.path
                        .strip_suffix(".md")
                        .is_some_and(|p| p.to_lowercase() == q)
                    || std::path::Path::new(&n.path)
                        .file_stem()
                        .and_then(|s| s.to_str())
                        .is_some_and(|st| st.to_lowercase() == q)
            })
            .map(|n| n.path.clone())
    }

    pub(super) fn existing_paths_set(&self) -> HashSet<String> {
        let mut set: HashSet<String> = self.vault.notes.iter().map(|n| n.path.clone()).collect();
        for c in &self.vault.collections {
            set.insert(c.path.clone());
        }
        if let Ok(assets) = self.index.list_asset_paths() {
            for a in assets {
                set.insert(a);
            }
        }
        set
    }

    /// Loads a note into the floating window; the body is cached for later previews.
    pub(super) fn open_floating_note(&mut self, rel_path: &str) {
        match read_note(&self.config.vault_dir, rel_path) {
            Ok((doc, _, _)) => {
                self.floating_note.open(
                    rel_path.to_string(),
                    doc.frontmatter.title.clone(),
                    doc.body,
                );
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    /// Body of the floating note from live editor state when that file is already open.
    pub(super) fn floating_live_body(&self, path: &str) -> Option<String> {
        if self.note.selected_path.as_deref() == Some(path) {
            return Some(self.note.current_doc.body.clone());
        }
        match &self.split.right {
            Some(super::split::SplitContent::Note(n)) if n.path == path => Some(n.doc.body.clone()),
            _ => None,
        }
    }

    pub(crate) fn open_note(&mut self, rel_path: &str) {
        let switched = self.note.selected_path.as_deref() != Some(rel_path);
        if switched && !self.ensure_flushed_or_toast() {
            return;
        }
        if !switched && (self.note.dirty || self.note.external_conflict) {
            return;
        }
        if krono_core::path::is_encrypted_note(rel_path) {
            if self.vault_crypto.is_unlocked() {
                match self.read_encrypted_note_with_sha(rel_path) {
                    Ok((doc, modified, blob_sha)) => {
                        self.vault_crypto.locked_note_path = None;
                        self.note.selected_path = Some(rel_path.to_string());
                        self.note.current_doc = doc;
                        self.note.current_modified = modified;
                        self.note.dirty = false;
                        self.note.external_conflict = false;
                        self.note.focus_title_next = false;
                        self.note.focus_body_next = switched;
                        self.note.start_at_top_next = switched;
                        self.note.last_edit_at = None;
                        self.note.adding_tag = false;
                        self.note.new_tag_input.clear();
                        self.expand_parents(rel_path);
                        self.refresh_document_derivations();
                        if switched {
                            self.input.note_anim_at = Some(Instant::now());
                        }
                        self.refresh_embedded_boards();
                        self.set_doc_baseline_sha(rel_path, blob_sha);
                        self.record_nav(NavTarget::Note(rel_path.to_string()));
                        return;
                    }
                    Err(_) => {
                        self.vault_crypto.locked_note_path = Some(rel_path.to_string());
                        self.note.selected_path = Some(rel_path.to_string());
                        super::vault_crypto::wipe_encrypted_document(&mut self.note.current_doc);
                        self.note.dirty = false;
                        self.note.external_conflict = false;
                        self.note.last_edit_at = None;
                        self.refresh_document_derivations();
                        self.open_unlock_modal(rel_path);
                        return;
                    }
                }
            } else {
                self.vault_crypto.locked_note_path = Some(rel_path.to_string());
                self.note.selected_path = Some(rel_path.to_string());
                super::vault_crypto::wipe_encrypted_document(&mut self.note.current_doc);
                self.note.dirty = false;
                self.note.external_conflict = false;
                self.note.last_edit_at = None;
                self.refresh_document_derivations();
                self.open_unlock_modal(rel_path);
                return;
            }
        }
        self.vault_crypto.locked_note_path = None;
        match read_note_with_sha(&self.config.vault_dir, rel_path) {
            Ok((doc, modified, _, blob_sha)) => {
                self.note.selected_path = Some(rel_path.to_string());
                self.note.current_doc = doc;
                self.note.current_modified = modified;
                self.note.dirty = false;
                self.note.external_conflict = false;
                self.note.focus_title_next = false;
                self.note.focus_body_next = false;
                self.note.last_edit_at = None;
                self.note.adding_tag = false;
                self.note.new_tag_input.clear();
                self.expand_parents(rel_path);
                self.refresh_document_derivations();
                if switched {
                    self.input.note_anim_at = Some(Instant::now());
                }
                self.refresh_embedded_boards();
                self.set_doc_baseline_sha(rel_path, blob_sha);
                self.record_nav(NavTarget::Note(rel_path.to_string()));
            }
            Err(e) => {
                self.push_toast(e, ToastKind::Error);
            }
        }
    }

    pub(super) fn expand_parents(&mut self, rel_path: &str) {
        let parts: Vec<&str> = rel_path.split('/').collect();
        if parts.len() <= 1 {
            return;
        }
        let mut acc = String::new();
        for seg in &parts[..parts.len() - 1] {
            if !acc.is_empty() {
                acc.push('/');
            }
            acc.push_str(seg);
            self.sidebar.expanded_folders.insert(acc.clone());
        }
    }

    pub(super) fn save_current_note(&mut self) {
        let _ = self.save_current_note_guarded(false, false);
    }

    pub(super) fn save_current_note_inner(&mut self, sync_filename: bool) {
        let _ = self.save_current_note_guarded(sync_filename, false);
    }

    pub(super) fn save_current_note_guarded(
        &mut self,
        sync_filename: bool,
        force_overwrite_shown: bool,
    ) -> Result<(), super::FlushFailureReason> {
        let Some(rel_path) = self.note.selected_path.clone() else {
            return Ok(());
        };
        if self.is_current_note_locked() {
            self.push_toast_with_key(
                strings(self.config.language).toast_encrypted_locked_save,
                ToastKind::Error,
                "enc_locked_save",
                None,
            );
            return Err(super::FlushFailureReason::LockedVault);
        }
        if self.note.external_conflict && !force_overwrite_shown {
            return Err(super::FlushFailureReason::Conflict);
        }
        match self.verify_safe_to_overwrite(&rel_path, force_overwrite_shown) {
            Ok(()) => {}
            Err(super::FlushFailureReason::Conflict) => {
                self.note.external_conflict = true;
                return Err(super::FlushFailureReason::Conflict);
            }
            Err(super::FlushFailureReason::DiskReadError(e)) => {
                self.push_toast(e.clone(), ToastKind::Error);
                return Err(super::FlushFailureReason::DiskReadError(e));
            }
            Err(reason) => return Err(reason),
        }
        let prev_title = self
            .vault
            .notes
            .iter()
            .find(|n| n.path == rel_path)
            .map(|n| n.title.clone());
        if self.note.current_doc.frontmatter.title.trim().is_empty() {
            let fallback = std::path::Path::new(&rel_path)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled")
                .to_string();
            self.note.current_doc.frontmatter.title = fallback;
        }
        self.note.current_doc.frontmatter.tags =
            normalize_tags(self.note.current_doc.frontmatter.tags.clone());

        if krono_core::path::is_encrypted_note(&rel_path) {
            let Some(pw) = self
                .vault_crypto
                .master_password()
                .map(|pw| zeroize::Zeroizing::new(pw.to_owned()))
            else {
                return Err(super::FlushFailureReason::LockedVault);
            };
            let doc_clone = self.note.current_doc.clone();
            match self.save_encrypted_note_doc_with_sha(&rel_path, &doc_clone, &pw) {
                Ok((modified, _, blob_sha)) => {
                    self.note.current_modified = modified;
                    self.note.dirty = false;
                    self.note.external_conflict = false;
                    self.note.last_edit_at = None;
                    self.on_local_commit(LocalCommit::with_baseline(
                        &rel_path,
                        blob_sha,
                        DirtyCaches::NOTE_CONTENT_SAVE,
                    ));
                    self.refresh_document_derivations();
                }
                Err(e) => {
                    self.push_toast(e.clone(), ToastKind::Error);
                    return Err(super::FlushFailureReason::WriteError(e));
                }
            }
            return Ok(());
        }

        let _write_guard = self.watcher.scoped_write_for([rel_path.clone()]);
        let serialized_sha = compute_text_blob_sha(&self.note.current_doc.serialize());
        match save_note(&self.config.vault_dir, &rel_path, &self.note.current_doc) {
            Ok((modified, size)) => {
                self.note.current_modified = modified;
                self.note.dirty = false;
                self.note.external_conflict = false;
                self.note.last_edit_at = None;
                if let Err(e) =
                    self.index
                        .upsert_note(&rel_path, &self.note.current_doc, modified, size)
                {
                    eprintln!("index upsert_note({rel_path}) error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
                let linked = self
                    .note
                    .current_doc
                    .frontmatter
                    .extra_lines
                    .iter()
                    .any(|(key, _)| key.trim().eq_ignore_ascii_case("storyboard"));
                let prev_md_sha = self.vault.open_doc_saved_shas.get(&rel_path).cloned();
                if sync_filename && !linked && !rel_path.starts_with("daily/") {
                    let clean_title = self.note.current_doc.frontmatter.title.trim().to_string();
                    if !clean_title.is_empty() {
                        let folder = rel_path.rsplit_once('/').map(|(d, _)| d);
                        let mut filtered_existing = self.existing_paths_set();
                        filtered_existing.remove(&rel_path);
                        let desired = unique_note_path(folder, &clean_title, &filtered_existing);
                        if desired != rel_path {
                            let before = self.input.save_revision;
                            self.perform_rename_with_prev_title(
                                &rel_path,
                                &clean_title,
                                prev_title.as_deref(),
                            );
                            // A successful rename already committed the final path and SHA.
                            if self.input.save_revision != before {
                                return Ok(());
                            }
                        }
                    }
                }
                self.on_local_commit(LocalCommit::with_baseline(
                    &rel_path,
                    serialized_sha.clone(),
                    DirtyCaches::NOTE_CONTENT_SAVE,
                ));
                if linked {
                    self.sync_linked_storyboard_from_note(
                        &rel_path,
                        &self.note.current_doc.clone(),
                        prev_md_sha.as_deref(),
                        &serialized_sha,
                    );
                }
                self.refresh_document_derivations();
                self.refresh_embedded_boards();
            }
            Err(e) => {
                self.push_toast(e.clone(), ToastKind::Error);
                return Err(super::FlushFailureReason::WriteError(e));
            }
        }
        Ok(())
    }

    pub(super) fn create_and_open_note(
        &mut self,
        title: &str,
        status: Option<NoteStatus>,
        body: &str,
    ) {
        self.create_and_open_note_with_tags(title, status, Vec::new(), body);
    }

    pub(super) fn collect_embedded_notes_from_parts(
        notes: &[NoteMeta],
        vault_dir: &std::path::Path,
        embedded_notes_cache: &mut std::collections::HashMap<
            String,
            (i64, crate::ui::markdown_preview::EmbeddedNoteData),
        >,
        body: &str,
    ) -> std::collections::HashMap<String, crate::ui::markdown_preview::EmbeddedNoteData> {
        let mut out = std::collections::HashMap::new();
        let mut queue: Vec<(String, usize)> =
            krono_core::markdown::extract_note_transclusions(body)
                .into_iter()
                .map(|e| (e.target, 0usize))
                .collect();
        Self::fill_embedded_notes_queue_parts(
            notes,
            vault_dir,
            embedded_notes_cache,
            &mut queue,
            &mut out,
        );
        out
    }

    pub(super) fn collect_embedded_notes_for_body(
        &mut self,
        body: &str,
    ) -> std::collections::HashMap<String, crate::ui::markdown_preview::EmbeddedNoteData> {
        Self::collect_embedded_notes_from_parts(
            &self.vault.notes,
            &self.config.vault_dir,
            &mut self.vault.embedded_notes_cache,
            body,
        )
    }

    pub(super) fn collect_embedded_notes_for_paths(
        &mut self,
        paths: &[String],
    ) -> std::collections::HashMap<String, crate::ui::markdown_preview::EmbeddedNoteData> {
        let mut out = std::collections::HashMap::new();
        let mut queue: Vec<(String, usize)> = paths.iter().map(|p| (p.clone(), 0usize)).collect();
        Self::fill_embedded_notes_queue_parts(
            &self.vault.notes,
            &self.config.vault_dir,
            &mut self.vault.embedded_notes_cache,
            &mut queue,
            &mut out,
        );
        out
    }

    fn fill_embedded_notes_queue_parts(
        notes: &[NoteMeta],
        vault_dir: &std::path::Path,
        embedded_notes_cache: &mut std::collections::HashMap<
            String,
            (i64, crate::ui::markdown_preview::EmbeddedNoteData),
        >,
        queue: &mut Vec<(String, usize)>,
        out: &mut std::collections::HashMap<String, crate::ui::markdown_preview::EmbeddedNoteData>,
    ) {
        let mut visited_keys = std::collections::HashSet::new();
        while let Some((target, depth)) = queue.pop() {
            if depth > krono_core::markdown::MAX_TRANSCLUSION_DEPTH {
                continue;
            }
            let t_low = target.trim().replace('\\', "/").to_lowercase();
            let with_md = if t_low.ends_with(".md") {
                t_low.clone()
            } else {
                format!("{t_low}.md")
            };
            let stem_t = krono_core::path::vault_file_stem(&t_low).to_lowercase();
            let meta_opt = notes.iter().find(|n| {
                let low = n.path.to_lowercase();
                low == t_low
                    || low == with_md
                    || low.ends_with(&format!("/{with_md}"))
                    || krono_core::path::vault_file_stem(&low).to_lowercase() == stem_t
                    || n.title.trim().to_lowercase() == stem_t
            });
            let (rel_path, modified) = if let Some(meta) = meta_opt {
                (meta.path.clone(), meta.modified)
            } else {
                let candidate = target.trim().replace('\\', "/");
                let disk_rel = if candidate.to_lowercase().ends_with(".md") {
                    candidate
                } else {
                    format!("{candidate}.md")
                };
                if vault_dir.join(&disk_rel).is_file() {
                    (disk_rel, 0)
                } else {
                    continue;
                }
            };
            if krono_core::path::is_encrypted_note(&rel_path) {
                continue;
            }
            let key = rel_path.to_lowercase();
            if !visited_keys.insert(key.clone()) {
                continue;
            }
            let cached_hit = if modified > 0 {
                embedded_notes_cache
                    .get(&key)
                    .filter(|(m, _)| *m == modified)
                    .map(|(_, d)| d.clone())
            } else {
                None
            };
            let data = if let Some(d) = cached_hit {
                d
            } else if let Ok((doc, disk_mod, _)) = read_note(vault_dir, &rel_path) {
                let d = crate::ui::markdown_preview::EmbeddedNoteData {
                    path: rel_path.clone(),
                    title: doc.frontmatter.title.clone(),
                    body: doc.body,
                };
                embedded_notes_cache.insert(key.clone(), (disk_mod, d.clone()));
                d
            } else {
                continue;
            };
            if depth < krono_core::markdown::MAX_TRANSCLUSION_DEPTH {
                for child in krono_core::markdown::extract_note_transclusions(&data.body) {
                    queue.push((child.target, depth + 1));
                }
            }
            out.insert(key, data);
        }
    }

    pub(super) fn extract_selection_to_note(&mut self, start_char: usize, end_char: usize) {
        let Some(cur_rel) = self.note.selected_path.clone() else {
            return;
        };
        let (a, b) = if start_char <= end_char {
            (start_char, end_char)
        } else {
            (end_char, start_char)
        };
        let byte_start = self
            .note
            .current_doc
            .body
            .char_indices()
            .nth(a)
            .map(|(i, _)| i)
            .unwrap_or(self.note.current_doc.body.len());
        let byte_end = self
            .note
            .current_doc
            .body
            .char_indices()
            .nth(b)
            .map(|(i, _)| i)
            .unwrap_or(self.note.current_doc.body.len());
        if byte_start >= byte_end {
            return;
        }
        let selected = &self.note.current_doc.body[byte_start..byte_end];
        let fallback = if self.config.language == Lang::Ru {
            "Вынесенная заметка"
        } else {
            "Extracted Note"
        };
        let Some(plan) = krono_core::smart_text::plan_extract_selection(selected, fallback) else {
            return;
        };

        let target_arg = match cur_rel.rsplit_once('/') {
            Some((dir, _)) if !dir.is_empty() && dir != "daily" && !dir.starts_with("daily/") => {
                format!("{dir}/{}", plan.title)
            }
            _ => plan.title.clone(),
        };

        let existing = self.existing_paths_set();
        let _write_guard = self.watcher.scoped_write();
        match create_note_with_tags(
            &self.config.vault_dir,
            &target_arg,
            None,
            Vec::new(),
            &plan.body,
            &existing,
        ) {
            Ok((rel_path, doc, modified, size)) => {
                let _ = self.index.upsert_note(&rel_path, &doc, modified, size);
                let link = format!("[[{}]]", doc.frontmatter.title);
                self.note
                    .current_doc
                    .body
                    .replace_range(byte_start..byte_end, &link);
                self.note.dirty = true;
                let before = self.input.save_revision;
                self.save_current_note();
                self.finish_creation_with_editor_save(before);
                self.expand_parents(&rel_path);
                let s = crate::i18n::strings(self.config.language);
                self.push_toast(
                    format!("{}: {rel_path}", s.toast_extracted_note),
                    ToastKind::Success,
                );
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn create_and_open_note_with_tags(
        &mut self,
        title: &str,
        status: Option<NoteStatus>,
        tags: Vec<String>,
        body: &str,
    ) {
        if !self.ensure_flushed_or_toast() {
            return;
        }
        let existing = self.existing_paths_set();
        let _write_guard = self.watcher.scoped_write();
        match create_note_with_tags(&self.config.vault_dir, title, status, tags, body, &existing) {
            Ok((rel_path, doc, modified, size)) => {
                let blob_sha = compute_text_blob_sha(&doc.serialize());
                let _ = self.index.upsert_note(&rel_path, &doc, modified, size);
                self.on_local_commit(LocalCommit::with_baseline(
                    &rel_path,
                    blob_sha,
                    DirtyCaches::ALL,
                ));
                self.note.selected_path = Some(rel_path.clone());
                self.note.current_doc = doc;
                self.note.current_modified = modified;
                self.note.dirty = false;
                self.note.external_conflict = false;
                self.note.last_edit_at = None;
                self.expand_parents(&rel_path);
                self.refresh_document_derivations();
                self.view_mode = ViewMode::Editor;
                self.previous_view_mode = ViewMode::Editor;
                self.responsive.last_notes_tab_mode = ViewMode::Editor;
                self.responsive.last_notes_showing_list = false;
                self.editor_mode = EditorMode::Edit;
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn existing_folders_list(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for f in &self.vault.vault_folders {
            if !f.is_empty() && f != "daily" && !f.starts_with("daily/") {
                set.insert(f.clone());
            }
        }
        for n in &self.vault.notes {
            if let Some((dir, _)) = n.path.rsplit_once('/') {
                if dir != "daily" && !dir.starts_with("daily/") {
                    set.insert(dir.to_string());
                }
            }
        }
        for c in &self.vault.collections {
            if let Some((dir, _)) = c.path.rsplit_once('/') {
                if dir != "daily" && !dir.starts_with("daily/") {
                    set.insert(dir.to_string());
                }
            }
        }
        set.into_iter().collect()
    }

    pub(super) fn create_from_modal(
        &mut self,
        kind: CreateItemKind,
        title: &str,
        folder: &str,
        preset_id: &str,
    ) {
        if !self.ensure_flushed_or_toast() {
            return;
        }
        let is_ru = self.config.language == Lang::Ru;
        let study_dir = self
            .config
            .localized_study_language()
            .replace(['/', '\\'], " ");
        let study_lessons_dir = if is_ru {
            format!("{study_dir}/Уроки")
        } else {
            format!("{study_dir}/Lessons")
        };
        let auto_folder: Option<String> = if folder.trim().is_empty() && !title.contains('/') {
            match preset_id {
                "media_library" => Some(if is_ru { "Кинотека" } else { "Media" }.to_string()),
                "vocabulary" => Some(study_dir.clone()),
                "english_lesson" => Some(study_lessons_dir),
                _ => None,
            }
        } else {
            None
        };
        let effective_folder = if folder.trim().is_empty() {
            auto_folder.as_deref().unwrap_or("")
        } else {
            folder.trim()
        };
        let raw_path = if effective_folder.is_empty() {
            title.trim().to_string()
        } else {
            format!("{}/{}", effective_folder.trim_matches('/'), title.trim())
        };
        let existing = self.existing_paths_set();
        let _write_guard = self.watcher.scoped_write();

        match kind {
            CreateItemKind::Note => {
                let res = if preset_id == "english_lesson" {
                    create_language_lesson_note(
                        &self.config.vault_dir,
                        &raw_path,
                        self.config.effective_study_language(),
                        self.config.language,
                        &existing,
                    )
                } else {
                    create_note_with_preset(
                        &self.config.vault_dir,
                        &raw_path,
                        preset_id,
                        self.config.language,
                        &existing,
                    )
                };
                match res {
                    Ok((rel_path, doc, modified, size)) => {
                        let _ = self.index.upsert_note(&rel_path, &doc, modified, size);
                        self.on_local_commit(LocalCommit::with_baseline(
                            &rel_path,
                            compute_text_blob_sha(&doc.serialize()),
                            DirtyCaches::ALL,
                        ));
                        self.note.selected_path = Some(rel_path.clone());
                        self.note.current_doc = doc;
                        self.note.current_modified = modified;
                        self.note.dirty = false;
                        self.note.external_conflict = false;
                        self.note.last_edit_at = None;
                        self.expand_parents(&rel_path);
                        self.refresh_document_derivations();
                        self.refresh_embedded_boards();
                        self.view_mode = ViewMode::Editor;
                        self.previous_view_mode = ViewMode::Editor;
                        self.responsive.last_notes_tab_mode = ViewMode::Editor;
                        self.responsive.last_notes_showing_list = false;
                        self.responsive.mobile_showing_list = false;
                        self.editor_mode = EditorMode::Edit;
                        self.note.focus_body_next = true;
                        self.input.view_anim_at = Some(Instant::now());

                        self.record_nav(NavTarget::Note(rel_path));
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                }
            }
            CreateItemKind::Board | CreateItemKind::Table => {
                let vk = if kind == CreateItemKind::Board {
                    CollectionViewKind::Board
                } else {
                    CollectionViewKind::Table
                };
                match create_collection_preset(
                    &self.config.vault_dir,
                    &raw_path,
                    vk,
                    preset_id,
                    is_ru,
                    &existing,
                ) {
                    Ok((rel_path, fkind, doc, modified, size)) => {
                        let _ = self
                            .index
                            .upsert_collection(&rel_path, fkind, &doc, modified, size);
                        let sha =
                            compute_text_blob_sha(&doc.serialize_pretty().unwrap_or_default());
                        self.on_local_commit(LocalCommit::with_baseline(
                            &rel_path,
                            sha,
                            DirtyCaches::ALL,
                        ));
                        self.active_collection.path = Some(rel_path.clone());
                        self.active_collection.active_view = doc.default_view;
                        self.active_collection.doc = doc;
                        self.active_collection.modified = modified;
                        self.active_collection.dirty = false;
                        self.active_collection.last_edit_at = None;
                        self.active_collection.reset_transient();
                        self.expand_parents(&rel_path);
                        self.view_mode = ViewMode::Collection;
                        self.previous_view_mode = ViewMode::Collection;
                        self.responsive.last_notes_tab_mode = ViewMode::Collection;
                        self.responsive.last_notes_showing_list = false;
                        self.responsive.mobile_showing_list = false;
                        self.input.view_anim_at = Some(Instant::now());

                        self.record_nav(NavTarget::Collection(rel_path));
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                }
            }
            CreateItemKind::Canvas => {
                match create_canvas_preset(
                    &self.config.vault_dir,
                    &raw_path,
                    preset_id,
                    is_ru,
                    &existing,
                ) {
                    Ok((rel_path, doc, modified, size)) => {
                        let _ = self.index.upsert_canvas(&rel_path, &doc, modified, size);
                        let sha =
                            compute_text_blob_sha(&doc.serialize_pretty().unwrap_or_default());
                        self.on_local_commit(LocalCommit::with_baseline(
                            &rel_path,
                            sha,
                            DirtyCaches::ALL,
                        ));
                        self.active_canvas.path = Some(rel_path.clone());
                        self.active_canvas.doc = doc;
                        self.active_canvas.modified = modified;
                        self.active_canvas.dirty = false;
                        self.active_canvas.last_edit_at = None;
                        self.active_canvas.reset_transient();
                        self.expand_parents(&rel_path);
                        self.view_mode = ViewMode::Canvas;
                        self.previous_view_mode = ViewMode::Canvas;
                        self.responsive.last_notes_tab_mode = ViewMode::Canvas;
                        self.responsive.last_notes_showing_list = false;
                        self.responsive.mobile_showing_list = false;
                        self.input.view_anim_at = Some(Instant::now());

                        self.record_nav(NavTarget::Canvas(rel_path));
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                }
            }
        }
    }

    pub(super) fn update_note_status(&mut self, rel_path: &str, new_status: Option<NoteStatus>) {
        if self.note.selected_path.as_deref() == Some(rel_path) {
            self.note.current_doc.frontmatter.status = new_status;
            self.save_current_note();
            return;
        }
        let _write_guard = self.watcher.scoped_write();
        match read_note(&self.config.vault_dir, rel_path) {
            Ok((mut doc, _, _)) => {
                doc.frontmatter.status = new_status;
                if let Ok((modified, size)) = save_note(&self.config.vault_dir, rel_path, &doc) {
                    let _ = self.index.upsert_note(rel_path, &doc, modified, size);
                    self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                    self.refresh_document_derivations();
                    self.refresh_embedded_boards();
                }
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn sorted_board_column_paths(
        &self,
        status: NoteStatus,
        exclude: Option<&str>,
    ) -> Vec<String> {
        let mut items: Vec<&NoteMeta> = self
            .vault
            .notes
            .iter()
            .filter(|n| n.status == Some(status) && exclude.is_none_or(|ex| n.path != ex))
            .collect();
        items.sort_by(|a, b| {
            a.board_order
                .cmp(&b.board_order)
                .then_with(|| b.modified.cmp(&a.modified))
                .then_with(|| a.title.to_lowercase().cmp(&b.title.to_lowercase()))
        });
        items.into_iter().map(|n| n.path.clone()).collect()
    }

    pub(super) fn apply_board_column_order(
        &mut self,
        status: NoteStatus,
        ordered_paths: &[String],
    ) {
        let _write_guard = self.watcher.scoped_write();
        let mut commit = None;
        for (idx, rel_path) in ordered_paths.iter().enumerate() {
            let new_order = ((idx + 1) * 10) as i64;
            let meta = self.vault.notes.iter().find(|n| &n.path == rel_path);
            let needs_write =
                meta.is_none_or(|m| m.status != Some(status) || m.board_order != new_order);
            if !needs_write {
                continue;
            }
            if self.note.selected_path.as_deref() == Some(rel_path.as_str()) {
                if self.verify_safe_to_overwrite(rel_path, false).is_err() {
                    continue;
                }
                self.note.current_doc.frontmatter.status = Some(status);
                self.note.current_doc.frontmatter.board_order = Some(new_order);
                if let Ok((modified, size)) =
                    save_note(&self.config.vault_dir, rel_path, &self.note.current_doc)
                {
                    self.note.current_modified = modified;
                    self.note.dirty = false;
                    let _ =
                        self.index
                            .upsert_note(rel_path, &self.note.current_doc, modified, size);
                    commit = Some(LocalCommit::with_baseline(
                        rel_path,
                        compute_text_blob_sha(&self.note.current_doc.serialize()),
                        DirtyCaches::ALL,
                    ));
                }
            } else if let Ok((mut doc, _, _)) = read_note(&self.config.vault_dir, rel_path) {
                doc.frontmatter.status = Some(status);
                doc.frontmatter.board_order = Some(new_order);
                if let Ok((modified, size)) = save_note(&self.config.vault_dir, rel_path, &doc) {
                    let _ = self.index.upsert_note(rel_path, &doc, modified, size);
                    commit.get_or_insert(LocalCommit::caches(DirtyCaches::ALL));
                }
            }
        }
        if let Some(commit) = commit {
            self.on_local_commit(commit);
            self.refresh_document_derivations();
            self.refresh_embedded_boards();
        }
    }

    pub(super) fn move_note_in_board(
        &mut self,
        rel_path: &str,
        new_status: NoteStatus,
        insert_before: Option<&str>,
    ) {
        let mut col_paths = self.sorted_board_column_paths(new_status, Some(rel_path));
        let ins_idx = insert_before
            .and_then(|b| col_paths.iter().position(|p| p == b))
            .unwrap_or(col_paths.len());
        col_paths.insert(ins_idx, rel_path.to_string());
        self.apply_board_column_order(new_status, &col_paths);
    }

    pub(super) fn shift_note_in_board(&mut self, rel_path: &str, delta: isize) {
        let Some(cur_status) = self
            .vault
            .notes
            .iter()
            .find(|n| n.path == rel_path)
            .and_then(|n| n.status)
        else {
            return;
        };
        let mut col_paths = self.sorted_board_column_paths(cur_status, None);
        let Some(idx) = col_paths.iter().position(|p| p == rel_path) else {
            return;
        };
        let max_i = col_paths.len().saturating_sub(1) as isize;
        let target = (idx as isize + delta).clamp(0, max_i) as usize;
        if target == idx {
            return;
        }
        col_paths.swap(idx, target);
        self.apply_board_column_order(cur_status, &col_paths);
    }

    pub(super) fn open_or_create_daily_note(&mut self, date: SimpleDate) {
        let nested_rel = daily_note_rel_path(date);
        let legacy_rel = daily_legacy_rel_path(date);
        let existing_rel = if self.vault.notes.iter().any(|n| n.path == nested_rel)
            || self.config.vault_dir.join(&nested_rel).exists()
        {
            Some(nested_rel)
        } else if self.vault.notes.iter().any(|n| n.path == legacy_rel)
            || self.config.vault_dir.join(&legacy_rel).exists()
        {
            Some(legacy_rel)
        } else {
            None
        };

        if let Some(rel) = existing_rel {
            let day_title = self
                .vault
                .notes
                .iter()
                .find(|n| n.path == rel)
                .map(|n| n.title.clone())
                .unwrap_or_else(|| crate::i18n::format_daily_title(self.config.language, date));
            if let Ok(hubs) = ensure_daily_hubs_for_date(
                &self.config.vault_dir,
                date,
                self.config.language,
                &day_title,
            ) {
                let any_hubs = !hubs.is_empty();
                for (hp, hdoc, hm, hsz) in hubs {
                    let _ = self.index.upsert_note(&hp, &hdoc, hm, hsz);
                }
                if any_hubs {
                    self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                }
            }
            self.open_note(&rel);
            self.view_mode = ViewMode::Editor;
            self.previous_view_mode = ViewMode::Editor;
            self.responsive.last_notes_tab_mode = ViewMode::Editor;
            self.responsive.last_notes_showing_list = false;
            self.note.focus_body_next = true;
            return;
        }

        if self.note.dirty {
            self.save_current_note();
        }
        let _write_guard = self.watcher.scoped_write();
        match create_daily_note_with_template(
            &self.config.vault_dir,
            date,
            self.config.language,
            Some(&self.config.daily_template),
        ) {
            Ok(res) => {
                let _ = self.index.upsert_note(
                    &res.day_path,
                    &res.day_doc,
                    res.day_modified,
                    res.day_size,
                );
                for (hp, hdoc, hm, hsz) in &res.hubs {
                    let _ = self.index.upsert_note(hp, hdoc, *hm, *hsz);
                }
                self.on_local_commit(LocalCommit::with_baseline(
                    &res.day_path,
                    compute_text_blob_sha(&res.day_doc.serialize()),
                    DirtyCaches::ALL,
                ));
                self.note.selected_path = Some(res.day_path.clone());
                self.note.current_doc = res.day_doc;
                self.note.current_modified = res.day_modified;
                self.note.dirty = false;
                self.note.external_conflict = false;
                self.note.last_edit_at = None;
                self.expand_parents(&res.day_path);
                self.refresh_document_derivations();
                self.view_mode = ViewMode::Editor;
                self.previous_view_mode = ViewMode::Editor;
                self.responsive.last_notes_tab_mode = ViewMode::Editor;
                self.responsive.last_notes_showing_list = false;
                self.editor_mode = EditorMode::Edit;
                self.note.focus_body_next = true;
                self.record_nav(NavTarget::Note(res.day_path));
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn read_note_for_reload(
        &self,
        path: &str,
    ) -> Result<(krono_core::note::NoteDocument, i64, String), String> {
        if krono_core::path::is_encrypted_note(path) {
            self.read_encrypted_note_with_sha(path)
        } else {
            read_note_with_sha(&self.config.vault_dir, path)
                .map(|(doc, modified, _, sha)| (doc, modified, sha))
        }
    }

    pub(super) fn force_reload_current_note(&mut self, path: &str) {
        match self.read_note_for_reload(path) {
            Ok((doc, modified, sha)) => {
                self.note.current_doc = doc;
                self.note.current_modified = modified;
                self.note.dirty = false;
                self.note.external_conflict = false;
                self.note.last_edit_at = None;
                self.set_doc_baseline_sha(path, sha);
                self.refresh_document_derivations();
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn save_external_conflict_copy(&mut self) {
        let Some(sel) = self.note.selected_path.clone() else {
            return;
        };
        let ts = chrono::Local::now().format("%Y%m%d-%H%M%S").to_string();
        let copy_rel = conflict_path(&sel, &ts);
        let encrypted = krono_core::path::is_encrypted_note(&sel);
        let res = if encrypted {
            let Some(pw) = self
                .vault_crypto
                .master_password()
                .filter(|_| !self.is_current_note_locked())
                .map(|s| zeroize::Zeroizing::new(s.to_string()))
            else {
                self.push_toast(
                    strings(self.config.language).toast_encrypted_locked_save,
                    ToastKind::Error,
                );
                return;
            };
            let doc = self.note.current_doc.clone();
            self.save_encrypted_note_doc(&copy_rel, &doc, &pw)
        } else {
            let _write_guard = self.watcher.scoped_write();
            save_note(&self.config.vault_dir, &copy_rel, &self.note.current_doc).map(
                |(modified, size)| {
                    let _ =
                        self.index
                            .upsert_note(&copy_rel, &self.note.current_doc, modified, size);
                    (modified, size)
                },
            )
        };
        match res {
            Ok(_) => {
                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                self.force_reload_current_note(&sel);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }
}

impl KronoApp {
    pub(super) fn handle_note_action(&mut self, ctx: &egui::Context, action: NoteAction) {
        match action {
            NoteAction::OpenFloatingNote(path) => {
                self.open_floating_note(&path);
            }
            NoteAction::OpenNote(path) => {
                if self.split.right.as_ref().and_then(|r| r.path()) == Some(path.as_str()) {
                    self.close_split();
                }
                match VaultFileKind::from_path(&path) {
                    Some(VaultFileKind::Board | VaultFileKind::Table) => {
                        self.open_collection(&path);
                    }
                    Some(VaultFileKind::Canvas) => {
                        self.open_canvas(&path);
                    }
                    Some(VaultFileKind::Storyboard) => {
                        self.open_storyboard(&path);
                    }
                    _ => {
                        self.open_note(&path);
                        if self.view_mode != ViewMode::Editor {
                            self.input.view_anim_at = Some(Instant::now());
                        }
                        self.view_mode = ViewMode::Editor;
                        self.previous_view_mode = ViewMode::Editor;
                        self.responsive.last_notes_tab_mode = ViewMode::Editor;
                    }
                }
                self.responsive.mobile_showing_list = false;
                self.responsive.last_notes_showing_list = false;
                self.responsive.drawer_sidebar_open = false;
            }
            NoteAction::CreateNote {
                title,
                status,
                tags,
            } => {
                self.create_and_open_note_with_tags(&title, status, tags, "");
                self.note.focus_title_next = true;
                self.responsive.mobile_showing_list = false;
                self.responsive.last_notes_showing_list = false;
                self.responsive.drawer_sidebar_open = false;
                self.view_mode = ViewMode::Editor;
                self.responsive.last_notes_tab_mode = ViewMode::Editor;
            }
            NoteAction::OpenOrCreateWikilink(target) => {
                self.responsive.mobile_showing_list = false;
                self.responsive.drawer_inspector_open = false;
                if let Some(path) = self.find_note_by_wikilink(&target) {
                    self.open_note(&path);
                    self.view_mode = ViewMode::Editor;
                } else {
                    self.create_and_open_note(&target, None, "");
                    let msg = match self.config.language {
                        Lang::Ru => format!("Создана заметка «{target}»"),
                        Lang::En => format!("Created note \"{target}\""),
                    };
                    self.push_toast(msg, ToastKind::Info);
                }
            }
            NoteAction::SaveCurrentNote => self.save_current_note_inner(true),
            NoteAction::CommitCurrentNoteTitle => self.save_current_note_inner(true),
            NoteAction::UpdateNoteStatus { path, status } => {
                self.update_note_status(&path, status);
            }
            NoteAction::MoveNoteInBoard {
                path,
                status,
                insert_before,
            } => {
                self.move_note_in_board(&path, status, insert_before.as_deref());
            }
            NoteAction::ShiftNoteInBoard { path, delta } => {
                self.shift_note_in_board(&path, delta);
            }
            NoteAction::SetTagFilter(tag) => {
                self.sidebar.active_tag_filters = tag.into_iter().collect();
            }
            NoteAction::ToggleTagFilter(tag) => {
                if let Some(pos) = self
                    .sidebar
                    .active_tag_filters
                    .iter()
                    .position(|t| t.eq_ignore_ascii_case(&tag))
                {
                    self.sidebar.active_tag_filters.remove(pos);
                } else {
                    self.sidebar.active_tag_filters.push(tag);
                }
            }
            NoteAction::SetTagFilterMode(mode) => {
                self.sidebar.tag_filter_mode = mode;
            }
            NoteAction::ClearTagFilters => {
                self.sidebar.active_tag_filters.clear();
            }
            NoteAction::CreateNextEnglishLesson { open_note } => {
                self.create_next_english_lesson(open_note);
            }
            NoteAction::OpenEnglishVocabulary => {
                self.open_english_vocabulary();
            }
            NoteAction::OpenOrCreateDailyNote(date) => {
                self.open_or_create_daily_note(date);
                self.responsive.mobile_showing_list = false;
                self.responsive.drawer_sidebar_open = false;
                self.view_mode = ViewMode::Editor;
            }
            NoteAction::OpenTodayNote => {
                let today = today_local();
                self.sidebar.calendar_year = today.year;
                self.sidebar.calendar_month = today.month;
                self.open_or_create_daily_note(today);
                self.responsive.mobile_showing_list = false;
                self.responsive.drawer_sidebar_open = false;
                self.view_mode = ViewMode::Editor;
            }
            NoteAction::ToggleCalendar => {
                self.config.calendar_open = !self.config.calendar_open;
                let _ = self.config.save();
            }
            NoteAction::PickImageForEditor => {
                if let Some(path) = self.note.selected_path.clone() {
                    self.spawn_image_picker(
                        ctx,
                        ImagePickTarget::Editor {
                            pane: crate::ui::actions::ActionPane::Main,
                            path,
                        },
                    );
                }
            }
            NoteAction::ExtractSelectionToNote {
                start_char,
                end_char,
            } => {
                self.extract_selection_to_note(start_char, end_char);
            }
            NoteAction::JumpToHeading { path, line, text } => {
                if let Some(p) = path {
                    if self.note.selected_path.as_deref() != Some(p.as_str()) {
                        self.open_note(&p);
                    }
                }
                self.view_mode = ViewMode::Editor;
                // A heading jump owns the caret; do not reset it to the top.
                self.note.start_at_top_next = false;
                crate::ui::command_palette::request_heading_jump(ctx, line, text);
                ctx.request_repaint();
            }
        }
    }
}
