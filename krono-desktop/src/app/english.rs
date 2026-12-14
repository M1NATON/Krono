use super::{DirtyCaches, KronoApp, LocalCommit};
use crate::i18n::Lang;
use crate::storage::vault::{
    compute_text_blob_sha, create_collection_preset, create_language_lesson_note, read_canvas,
    read_canvas_with_sha, read_collection, read_english_vocab_strict, read_note, save_canvas,
    save_english_vocab, save_note, ReadVocabOutcome,
};
use crate::ui::{
    components::ToastKind,
    english::{packs_data::built_in_packs, state::EnglishTab},
    EnglishAction, ViewMode,
};
use krono_core::{
    canvas::{CanvasDoc, CanvasNodeKind, CanvasSide},
    collection::CollectionViewKind,
    english::{
        add_entry_if_new, apply_review, extract_vocab_from_markdown, import_from_collection_doc,
        parse_bulk_import, record_review_streak, today_epoch_day, EnglishVocabDoc,
    },
};
use std::time::Instant;

pub fn is_english_lesson_path(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").to_lowercase();
    norm.contains("/уроки/")
        || norm.contains("/lessons/")
        || norm.starts_with("уроки/")
        || norm.starts_with("lessons/")
}

pub fn is_english_canvas_path(rel_path: &str) -> bool {
    let norm = rel_path.replace('\\', "/").to_lowercase();
    norm.ends_with(".canvas")
        && (norm.ends_with("карта обучения.canvas")
            || norm.ends_with("карта-обучения.canvas")
            || norm.ends_with("learning map.canvas")
            || norm.ends_with("learning-map.canvas")
            || norm.starts_with("английский/")
            || norm.starts_with("english/"))
}

pub fn find_existing_vocabulary_table(
    collection_paths: &[String],
    base_dir: &str,
    study_lang: &str,
) -> Option<String> {
    let mut prefixes = Vec::new();
    for raw in [base_dir, study_lang] {
        let lower = raw.trim().replace('\\', "/").to_lowercase();
        if !lower.is_empty() {
            prefixes.push(format!("{lower}/"));
        }
        let slug = krono_core::path::slugify_title(raw);
        if !slug.is_empty() {
            prefixes.push(format!("{slug}/"));
        }
    }
    if prefixes
        .iter()
        .any(|p| p == "english/" || p == "английский/" || p == "angliiskii/")
    {
        prefixes.push("english/".to_string());
        prefixes.push("английский/".to_string());
        prefixes.push("angliiskii/".to_string());
    }

    let mut fallback: Option<String> = None;
    for raw_path in collection_paths {
        let norm = raw_path.replace('\\', "/").to_lowercase();
        if !norm.ends_with(".table.json") {
            continue;
        }
        if !prefixes.iter().any(|pref| norm.starts_with(pref)) {
            continue;
        }
        let stem = norm
            .rsplit('/')
            .next()
            .unwrap_or("")
            .strip_suffix(".table.json")
            .unwrap_or("");
        if stem == "vocabulary" || stem == "словарь" || stem == "slovar" {
            return Some(raw_path.clone());
        }
        if fallback.is_none() {
            fallback = Some(raw_path.clone());
        }
    }
    fallback
}

fn normalize_english_folder_seg(seg: &str) -> String {
    seg.trim()
        .to_lowercase()
        .replace("и\u{0306}", "й")
        .replace("е\u{0308}", "ё")
}

pub fn resolve_existing_base_dir_from_paths(
    existing_paths: &[String],
    preferred_base: &str,
    study_lang: &str,
) -> String {
    let mut candidates = vec![normalize_english_folder_seg(preferred_base)];
    let lang_norm = normalize_english_folder_seg(study_lang);
    if matches!(lang_norm.as_str(), "english" | "английский" | "angliiskii") {
        for alias in ["английский", "english", "angliiskii"] {
            if !candidates.iter().any(|c| c == alias) {
                candidates.push(alias.to_string());
            }
        }
    }
    for cand in &candidates {
        if let Some(found) = existing_paths.iter().find_map(|raw| {
            let norm = raw.trim().replace('\\', "/");
            let first = norm.split('/').next().unwrap_or("").trim();
            if !first.is_empty() && normalize_english_folder_seg(first) == *cand {
                Some(first.to_string())
            } else {
                None
            }
        }) {
            return found;
        }
    }
    preferred_base.to_string()
}

impl KronoApp {
    fn english_display_name(&self) -> String {
        let is_ru = self.config.language == Lang::Ru;
        let display: String = self
            .config
            .localized_study_language()
            .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], " ")
            .trim()
            .to_string();
        if display.is_empty() {
            if is_ru {
                "Английский"
            } else {
                "English"
            }
            .to_string()
        } else {
            display
        }
    }

    fn english_paths(&self) -> (String, String, String, String, String) {
        let is_ru = self.config.language == Lang::Ru;
        let display = self.english_display_name();
        let slug = krono_core::path::slugify_title(&display);
        let preferred_base = if slug.is_empty() {
            if is_ru {
                "английский"
            } else {
                "english"
            }
            .to_string()
        } else {
            slug
        };
        let mut existing_roots: Vec<String> = self
            .vault
            .notes
            .iter()
            .map(|n| n.path.clone())
            .chain(self.vault.collections.iter().map(|c| c.path.clone()))
            .collect();
        if let Ok(rd) = std::fs::read_dir(&self.config.vault_dir) {
            for ent in rd.flatten() {
                if ent.file_type().is_ok_and(|ft| ft.is_dir()) {
                    existing_roots.push(ent.file_name().to_string_lossy().to_string());
                }
            }
        }
        let base_dir = resolve_existing_base_dir_from_paths(
            &existing_roots,
            &preferred_base,
            self.config.effective_study_language(),
        );
        let lessons_dir = if is_ru {
            format!("{base_dir}/уроки")
        } else {
            format!("{base_dir}/lessons")
        };
        let vocab_rel = if is_ru {
            format!("{base_dir}/словарь.table.json")
        } else {
            format!("{base_dir}/vocabulary.table.json")
        };
        let vocab_json_rel = format!("{base_dir}/vocab.english.json");
        let canvas_rel = if is_ru {
            format!("{base_dir}/карта-обучения.canvas")
        } else {
            format!("{base_dir}/learning-map.canvas")
        };
        (base_dir, lessons_dir, vocab_rel, vocab_json_rel, canvas_rel)
    }

    pub(crate) fn open_or_create_english_workspace(&mut self) {
        if !self.ensure_flushed_or_toast() {
            return;
        }
        let is_ru = self.config.language == Lang::Ru;
        let display_lang = self.english_display_name();
        let (base_dir, lessons_dir, default_vocab, vocab_json_rel, default_canvas) =
            self.english_paths();
        let base_prefix_lower = format!("{base_dir}/").to_lowercase();

        let mut created_workspace_files = false;
        // 1. Ensure Vocabulary table exists in this study language folder
        let mut all_col_paths: Vec<String> = self
            .vault
            .collections
            .iter()
            .map(|c| c.path.clone())
            .collect();
        for f in crate::storage::vault::list_collection_files(&self.config.vault_dir) {
            if !all_col_paths
                .iter()
                .any(|p| p.eq_ignore_ascii_case(&f.rel_path))
            {
                all_col_paths.push(f.rel_path);
            }
        }
        let existing_vocab = find_existing_vocabulary_table(
            &all_col_paths,
            &base_dir,
            self.config.effective_study_language(),
        );
        let vocab_path = if let Some(p) = existing_vocab {
            p
        } else {
            let existing = self.existing_paths_set();
            let raw = if is_ru {
                format!("{base_dir}/Словарь")
            } else {
                format!("{base_dir}/Vocabulary")
            };
            let _write_guard = self.watcher.scoped_write();
            match create_collection_preset(
                &self.config.vault_dir,
                &raw,
                CollectionViewKind::Table,
                "vocabulary",
                is_ru,
                &existing,
            ) {
                Ok((rel, fkind, doc, modified, size)) => {
                    let _ = self
                        .index
                        .upsert_collection(&rel, fkind, &doc, modified, size);
                    created_workspace_files = true;
                    rel
                }
                Err(e) => {
                    self.push_toast(e, ToastKind::Error);
                    default_vocab
                }
            }
        };

        // 2. Ensure at least 1 lesson note exists under lessons_dir/
        let lessons_prefix_lower = format!("{lessons_dir}/").to_lowercase();
        let mut lesson_paths: Vec<String> = self
            .vault
            .notes
            .iter()
            .filter(|n| {
                n.path
                    .replace('\\', "/")
                    .to_lowercase()
                    .starts_with(&lessons_prefix_lower)
            })
            .map(|n| n.path.clone())
            .collect();
        lesson_paths.sort();

        if lesson_paths.is_empty() {
            let existing = self.existing_paths_set();
            let raw_lesson = if is_ru {
                format!("{lessons_dir}/Урок 1 — Базовая лексика")
            } else {
                format!("{lessons_dir}/Lesson 1 — Core Vocabulary")
            };
            let _write_guard = self.watcher.scoped_write();
            match create_language_lesson_note(
                &self.config.vault_dir,
                &raw_lesson,
                self.config.effective_study_language(),
                self.config.language,
                &existing,
            ) {
                Ok((rel, doc, modified, size)) => {
                    let _ = self.index.upsert_note(&rel, &doc, modified, size);
                    created_workspace_files = true;
                    lesson_paths.push(rel);
                }
                Err(e) => {
                    self.push_toast(e, ToastKind::Error);
                }
            }
        }

        // 3. Ensure Learning Map canvas exists in this study language folder
        let existing_canvas = self
            .vault
            .collections
            .iter()
            .find(|c| {
                c.path
                    .replace('\\', "/")
                    .to_lowercase()
                    .starts_with(&base_prefix_lower)
                    && is_english_canvas_path(&c.path)
            })
            .map(|c| c.path.clone());
        let canvas_path = existing_canvas.unwrap_or(default_canvas);

        if !self.config.vault_dir.join(&canvas_path).exists() {
            let title = if is_ru {
                format!("Карта обучения — {display_lang}")
            } else {
                format!("{display_lang} Learning Map")
            };
            let mut doc = CanvasDoc {
                title,
                pinned: false,
                nodes: Vec::new(),
                edges: Vec::new(),
            };
            doc.add_group_node(
                -380.0,
                -110.0,
                320.0,
                400.0,
                if is_ru {
                    "База и грамматика"
                } else {
                    "Core & Grammar"
                },
                Some("6"),
            );
            let vocab_node = doc.add_file_node(-350.0, -50.0, &vocab_path, Some("4"));
            let grammar_node = doc.add_text_node(
                -350.0,
                110.0,
                if is_ru {
                    "### Грамматика и план\n- Базовая структура и времена\n- Устойчивые выражения\n- Разговорная практика"
                } else {
                    "### Grammar Roadmap\n- Core Tenses & Structure\n- Key Expressions\n- Speaking Practice"
                },
                Some("6"),
            );

            let mut prev_lesson_node: Option<String> = None;
            for (idx, lp) in lesson_paths.iter().enumerate() {
                let lnode = doc.add_file_node(40.0 + (idx as f32) * 290.0, 20.0, lp, Some("5"));
                if idx == 0 {
                    doc.add_edge(
                        &vocab_node,
                        Some(CanvasSide::Right),
                        &lnode,
                        Some(CanvasSide::Left),
                        None,
                    );
                    doc.add_edge(
                        &grammar_node,
                        Some(CanvasSide::Right),
                        &lnode,
                        Some(CanvasSide::Left),
                        None,
                    );
                } else if let Some(prev) = &prev_lesson_node {
                    doc.add_edge(
                        prev,
                        Some(CanvasSide::Right),
                        &lnode,
                        Some(CanvasSide::Left),
                        None,
                    );
                }
                prev_lesson_node = Some(lnode);
            }

            let _write_guard = self.watcher.scoped_write();
            match save_canvas(&self.config.vault_dir, &canvas_path, &doc) {
                Ok((modified, size)) => {
                    let _ = self.index.upsert_canvas(&canvas_path, &doc, modified, size);
                    created_workspace_files = true;
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
        }

        let before = self.input.save_revision;
        self.load_english_vocab_or_migrate(&vocab_json_rel, &vocab_path);
        if created_workspace_files {
            self.finish_creation_with_editor_save(before);
        }
        self.active_english.base_dir = base_dir;
        self.active_english.vocab_path = Some(vocab_json_rel);
        self.active_english.canvas_path = Some(canvas_path.clone());
        self.active_english.practice_cursor_id = None;
        self.active_english.reset_practice_card();
        if self.active_english.tab == EnglishTab::Map {
            self.load_english_map_canvas(&canvas_path);
        }
        if self.view_mode != ViewMode::English {
            self.input.view_anim_at = Some(Instant::now());
        }
        self.view_mode = ViewMode::English;
        self.previous_view_mode = ViewMode::English;
        self.responsive.last_notes_tab_mode = ViewMode::English;
    }

    pub(super) fn load_english_vocab_or_migrate(
        &mut self,
        vocab_json_rel: &str,
        legacy_table_rel: &str,
    ) {
        if self.active_english.vocab_path.as_deref() == Some(vocab_json_rel)
            && (self.active_english.dirty || self.active_english.external_conflict)
        {
            return;
        }
        match read_english_vocab_strict(&self.config.vault_dir, vocab_json_rel) {
            Ok(ReadVocabOutcome::Loaded { doc, blob_sha }) => {
                self.active_english.doc = doc;
                self.active_english.dirty = false;
                self.active_english.external_conflict = false;
                self.set_doc_baseline_sha(vocab_json_rel, blob_sha);
                return;
            }
            Err(e) => {
                eprintln!("read English vocabulary {vocab_json_rel}: {e}");
                self.push_toast_with_key(e, ToastKind::Error, "english_vocab_load", None);
                return;
            }
            Ok(ReadVocabOutcome::NotFound) => {}
        }
        let mut doc = EnglishVocabDoc::default();
        if self.config.vault_dir.join(legacy_table_rel).exists() {
            if let Ok((col, _, _, _)) = read_collection(&self.config.vault_dir, legacy_table_rel) {
                doc.entries = import_from_collection_doc(&col, today_epoch_day());
            }
        }
        let _wg = self.watcher.scoped_write();
        match save_english_vocab(&self.config.vault_dir, vocab_json_rel, &doc) {
            Ok((modified, size)) => {
                let blob_sha = crate::storage::vault::compute_text_blob_sha(
                    &serde_json::to_string_pretty(&doc).unwrap_or_default(),
                );
                let _ = self
                    .index
                    .upsert_english_vocab(vocab_json_rel, &doc, modified, size);
                self.on_local_commit(LocalCommit::with_baseline(
                    vocab_json_rel,
                    blob_sha,
                    DirtyCaches::SYNC,
                ));
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
        self.active_english.doc = doc;
        self.active_english.dirty = false;
        self.active_english.external_conflict = false;
    }

    pub(super) fn load_english_map_canvas(&mut self, canvas_path: &str) {
        if self.active_canvas.path.as_deref() == Some(canvas_path) {
            return;
        }
        if (self.active_canvas.dirty || self.active_canvas.external_conflict)
            && !self.ensure_flushed_or_toast()
        {
            return;
        }
        if let Ok((doc, modified, _, blob_sha)) =
            read_canvas_with_sha(&self.config.vault_dir, canvas_path)
        {
            self.active_canvas.path = Some(canvas_path.to_string());
            self.active_canvas.doc = doc;
            self.active_canvas.modified = modified;
            self.active_canvas.dirty = false;
            self.active_canvas.external_conflict = false;
            self.active_canvas.last_edit_at = None;
            self.active_canvas.selected_node_id = None;
            self.active_canvas.selected_edge_id = None;
            self.active_canvas.needs_fit = true;
            self.set_doc_baseline_sha(canvas_path, blob_sha);
        }
    }

    pub(crate) fn save_current_english_vocab(&mut self) {
        let _ = self.save_current_english_vocab_guarded(false);
    }

    pub(crate) fn save_current_english_vocab_guarded(
        &mut self,
        force_overwrite_shown: bool,
    ) -> Result<(), super::FlushFailureReason> {
        let Some(rel) = self.active_english.vocab_path.clone() else {
            return Ok(());
        };
        if self.active_english.external_conflict && !force_overwrite_shown {
            return Err(super::FlushFailureReason::Conflict);
        }
        match self.verify_safe_to_overwrite(&rel, force_overwrite_shown) {
            Ok(()) => {}
            Err(super::FlushFailureReason::Conflict) => {
                self.active_english.external_conflict = true;
                return Err(super::FlushFailureReason::Conflict);
            }
            Err(super::FlushFailureReason::DiskReadError(e)) => {
                self.push_toast(e.clone(), ToastKind::Error);
                return Err(super::FlushFailureReason::DiskReadError(e));
            }
            Err(r) => return Err(r),
        }
        let _write_guard = self.watcher.scoped_write_for([rel.clone()]);
        let json = serde_json::to_string_pretty(&self.active_english.doc)
            .map_err(|e| super::FlushFailureReason::WriteError(e.to_string()))?;
        let blob_sha = compute_text_blob_sha(&json);
        let (modified, size) =
            match save_english_vocab(&self.config.vault_dir, &rel, &self.active_english.doc) {
                Ok(result) => result,
                Err(e) => {
                    self.push_toast(e.clone(), ToastKind::Error);
                    return Err(super::FlushFailureReason::WriteError(e));
                }
            };
        self.active_english.dirty = false;
        self.active_english.external_conflict = false;
        if let Err(e) =
            self.index
                .upsert_english_vocab(&rel, &self.active_english.doc, modified, size)
        {
            eprintln!("failed to index English vocabulary {rel}: {e}");
            self.push_toast(e.to_string(), ToastKind::Error);
        }
        self.on_local_commit(LocalCommit::with_baseline(
            &rel,
            blob_sha,
            DirtyCaches::SYNC,
        ));
        Ok(())
    }
    pub(crate) fn handle_english_action(&mut self, action: EnglishAction) {
        let today = today_epoch_day();
        let is_ru = self.config.language == Lang::Ru;
        match action {
            EnglishAction::SelectTab(tab) => {
                let _ = self.flush_unsaved_documents();
                self.active_english.tab = tab;
                if tab == EnglishTab::Map {
                    if let Some(cp) = self.active_english.canvas_path.clone() {
                        self.load_english_map_canvas(&cp);
                    }
                }
            }
            EnglishAction::AddWord {
                en,
                ru,
                example_en,
                example_ru,
                tag,
            } => {
                if add_entry_if_new(
                    &mut self.active_english.doc,
                    &en,
                    &ru,
                    &example_en,
                    &example_ru,
                    &tag,
                    today,
                ) {
                    self.active_english.dirty = true;
                    self.save_current_english_vocab();
                } else {
                    self.push_toast(
                        if is_ru {
                            "Слово уже есть в словаре или пустое"
                        } else {
                            "Word already exists or is empty"
                        }
                        .to_string(),
                        ToastKind::Info,
                    );
                }
            }
            EnglishAction::DeleteWord(id) => {
                if let Some(pos) = self
                    .active_english
                    .doc
                    .entries
                    .iter()
                    .position(|e| e.id == id)
                {
                    let removed = self.active_english.doc.entries.remove(pos);
                    self.active_english.last_deleted_word = Some((pos, removed));
                    if self.active_english.practice_cursor_id.as_deref() == Some(id.as_str()) {
                        self.active_english.practice_cursor_id = None;
                        self.active_english.reset_practice_card();
                    }
                    self.active_english.dirty = true;
                    self.save_current_english_vocab();
                }
            }
            EnglishAction::UndoDeleteWord => {
                if let Some((pos, entry)) = self.active_english.last_deleted_word.take() {
                    if !self
                        .active_english
                        .doc
                        .entries
                        .iter()
                        .any(|e| e.id == entry.id)
                    {
                        let idx = pos.min(self.active_english.doc.entries.len());
                        let word = entry.en.clone();
                        self.active_english.doc.entries.insert(idx, entry);
                        self.active_english.dirty = true;
                        self.save_current_english_vocab();
                        self.push_toast(
                            if is_ru {
                                format!("Восстановлено слово: {word}")
                            } else {
                                format!("Restored word: {word}")
                            },
                            ToastKind::Info,
                        );
                    }
                }
            }
            EnglishAction::UpdateWord {
                id,
                en,
                ru,
                example_en,
                example_ru,
                tag,
            } => {
                let en_trim = en.trim();
                let ru_trim = ru.trim();
                if en_trim.is_empty() || ru_trim.is_empty() {
                    return;
                }
                let key = en_trim.to_lowercase();
                let dup = self
                    .active_english
                    .doc
                    .entries
                    .iter()
                    .any(|e| e.id != id && e.en.trim().to_lowercase() == key);
                if dup {
                    self.push_toast(
                        if is_ru {
                            "Такое слово уже есть в словаре"
                        } else {
                            "This word already exists"
                        }
                        .to_string(),
                        ToastKind::Info,
                    );
                    return;
                }
                if let Some(entry) = self
                    .active_english
                    .doc
                    .entries
                    .iter_mut()
                    .find(|e| e.id == id)
                {
                    entry.en = en_trim.to_string();
                    entry.ru = ru_trim.to_string();
                    entry.example_en = example_en.trim().to_string();
                    entry.example_ru = example_ru.trim().to_string();
                    entry.tag = tag.trim().to_string();
                    self.active_english.dirty = true;
                    self.save_current_english_vocab();
                }
            }
            EnglishAction::RateWord { id, rating } => {
                let streak_days = self.active_english.doc.streak_days;
                let last_review_date = self.active_english.doc.last_review_date;
                let reviews_today = self.active_english.doc.reviews_today;
                let reviews_today_date = self.active_english.doc.reviews_today_date;
                if let Some(entry) = self
                    .active_english
                    .doc
                    .entries
                    .iter_mut()
                    .find(|e| e.id == id)
                {
                    let was_correct = rating != krono_core::english::ReviewRating::Again;
                    self.active_english.last_review_undo =
                        Some(crate::ui::english::state::ReviewUndoSnapshot {
                            entry: entry.clone(),
                            streak_days,
                            last_review_date,
                            reviews_today,
                            reviews_today_date,
                            was_correct,
                        });
                    apply_review(entry, rating, today);
                    record_review_streak(&mut self.active_english.doc, today);
                    self.active_english.session_reviewed =
                        self.active_english.session_reviewed.saturating_add(1);
                    if was_correct {
                        self.active_english.session_correct =
                            self.active_english.session_correct.saturating_add(1);
                    }
                    self.active_english.last_rated_id = Some(id);
                    self.active_english.dirty = true;
                    self.save_current_english_vocab();
                }
            }
            EnglishAction::UndoLastReview => {
                if let Some(snap) = self.active_english.last_review_undo.take() {
                    let entry_id = snap.entry.id.clone();
                    if let Some(entry) = self
                        .active_english
                        .doc
                        .entries
                        .iter_mut()
                        .find(|e| e.id == entry_id)
                    {
                        *entry = snap.entry;
                    }
                    self.active_english.doc.streak_days = snap.streak_days;
                    self.active_english.doc.last_review_date = snap.last_review_date;
                    self.active_english.doc.reviews_today = snap.reviews_today;
                    self.active_english.doc.reviews_today_date = snap.reviews_today_date;
                    self.active_english.session_reviewed =
                        self.active_english.session_reviewed.saturating_sub(1);
                    if snap.was_correct {
                        self.active_english.session_correct =
                            self.active_english.session_correct.saturating_sub(1);
                    }
                    self.active_english.practice_cursor_id = Some(entry_id);
                    self.active_english.practice_finished_early = false;
                    self.active_english.last_rated_id = None;
                    self.active_english.reset_practice_card();
                    self.active_english.dirty = true;
                    self.save_current_english_vocab();
                }
            }
            EnglishAction::SetDailyGoal(goal) => {
                self.active_english.doc.daily_goal = goal.clamp(5, 100);
                self.active_english.dirty = true;
                self.save_current_english_vocab();
            }
            EnglishAction::BulkImport(raw) => {
                let rows = parse_bulk_import(&raw);
                let mut added = 0usize;
                for row in rows {
                    if add_entry_if_new(
                        &mut self.active_english.doc,
                        &row.en,
                        &row.ru,
                        &row.example_en,
                        &row.example_ru,
                        "imported",
                        today,
                    ) {
                        added += 1;
                    }
                }
                if added > 0 {
                    self.active_english.dirty = true;
                    self.save_current_english_vocab();
                    self.push_toast(
                        if is_ru {
                            format!("Импортировано слов: {added}")
                        } else {
                            format!("Imported words: {added}")
                        },
                        ToastKind::Success,
                    );
                }
            }
            EnglishAction::TakeFromPack { pack_id, count } => {
                if let Some(pack) = built_in_packs().iter().find(|p| p.id == pack_id) {
                    let mut added = 0usize;
                    for w in &pack.words {
                        if added >= count {
                            break;
                        }
                        if add_entry_if_new(
                            &mut self.active_english.doc,
                            &w.en,
                            &w.ru,
                            &w.example_en,
                            &w.example_ru,
                            &w.tag,
                            today,
                        ) {
                            added += 1;
                        }
                    }
                    if added > 0 {
                        self.active_english.practice_finished_early = false;
                        self.active_english.practice_cursor_id = None;
                        self.active_english.reset_practice_card();
                        self.active_english.dirty = true;
                        self.save_current_english_vocab();
                        self.push_toast(
                            if is_ru {
                                format!("Добавлено из набора: {added}")
                            } else {
                                format!("Added from pack: {added}")
                            },
                            ToastKind::Success,
                        );
                    }
                }
            }
            EnglishAction::TakeNextNewWords(count) => {
                let mut added = 0usize;
                for pack in built_in_packs() {
                    if added >= count {
                        break;
                    }
                    for w in &pack.words {
                        if added >= count {
                            break;
                        }
                        if add_entry_if_new(
                            &mut self.active_english.doc,
                            &w.en,
                            &w.ru,
                            &w.example_en,
                            &w.example_ru,
                            &w.tag,
                            today,
                        ) {
                            added += 1;
                        }
                    }
                }
                if added > 0 {
                    self.active_english.practice_finished_early = false;
                    self.active_english.free_practice = false;
                    self.active_english.practice_cursor_id = None;
                    self.active_english.reset_practice_card();
                    self.active_english.dirty = true;
                    self.save_current_english_vocab();
                    self.push_toast(
                        if is_ru {
                            format!("Добавлено новых слов: {added}")
                        } else {
                            format!("Added new words: {added}")
                        },
                        ToastKind::Success,
                    );
                } else {
                    self.push_toast(
                        if is_ru {
                            "Все 1000 встроенных слов уже в словаре"
                        } else {
                            "All 1000 built-in words are already in your vocabulary"
                        }
                        .to_string(),
                        ToastKind::Info,
                    );
                }
            }
            EnglishAction::ImportLessonVocab {
                lesson_path,
                lesson_title,
            } => {
                if let Ok((doc, _, _)) = read_note(&self.config.vault_dir, &lesson_path) {
                    let rows = extract_vocab_from_markdown(&doc.body);
                    let mut added = 0usize;
                    for row in rows {
                        if add_entry_if_new(
                            &mut self.active_english.doc,
                            &row.en,
                            &row.ru,
                            &row.example_en,
                            &row.example_ru,
                            &lesson_title,
                            today,
                        ) {
                            added += 1;
                        }
                    }
                    if added > 0 {
                        self.active_english.dirty = true;
                        self.save_current_english_vocab();
                        self.push_toast(
                            if is_ru {
                                format!("Из урока добавлено в словарь: {added}")
                            } else {
                                format!("Added from lesson: {added}")
                            },
                            ToastKind::Success,
                        );
                    } else {
                        self.push_toast(
                            if is_ru {
                                "Все слова из урока уже есть в словаре"
                            } else {
                                "All words from this lesson are already in your vocabulary"
                            }
                            .to_string(),
                            ToastKind::Info,
                        );
                    }
                }
            }
            EnglishAction::OpenLesson(path) => {
                let _ = self.flush_unsaved_documents();
                self.open_note(&path);
                self.view_mode = ViewMode::Editor;
                self.previous_view_mode = ViewMode::Editor;
                self.responsive.last_notes_tab_mode = ViewMode::Editor;
            }
            EnglishAction::CreateLesson => {
                self.create_next_english_lesson(true);
            }
            EnglishAction::TogglePinLesson(path) => {
                if self.note.selected_path.as_deref() == Some(path.as_str()) {
                    self.note.current_doc.frontmatter.pinned =
                        !self.note.current_doc.frontmatter.pinned;
                    self.save_current_note();
                } else {
                    match read_note(&self.config.vault_dir, &path) {
                        Ok((mut doc, _, _)) => {
                            doc.frontmatter.pinned = !doc.frontmatter.pinned;
                            let _wg = self.watcher.scoped_write();
                            match save_note(&self.config.vault_dir, &path, &doc) {
                                Ok((modified, size)) => {
                                    if let Err(e) =
                                        self.index.upsert_note(&path, &doc, modified, size)
                                    {
                                        eprintln!("index upsert_note({path}) error: {e}");
                                        self.push_toast(e, ToastKind::Error);
                                    }
                                    self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                                }
                                Err(e) => self.push_toast(e, ToastKind::Error),
                            }
                        }
                        Err(e) => self.push_toast(e, ToastKind::Error),
                    }
                }
            }
        }
    }

    pub(crate) fn create_next_english_lesson(&mut self, open_note_after: bool) {
        let _ = self.flush_unsaved_documents();
        let is_ru = self.config.language == Lang::Ru;
        let (base_dir, lessons_dir, _vocab, _vocab_json, default_canvas) = self.english_paths();
        let base_prefix_lower = format!("{base_dir}/").to_lowercase();
        let lessons_prefix_lower = format!("{lessons_dir}/").to_lowercase();

        let existing_lessons: Vec<String> = self
            .vault
            .notes
            .iter()
            .filter(|n| {
                n.path
                    .replace('\\', "/")
                    .to_lowercase()
                    .starts_with(&lessons_prefix_lower)
            })
            .map(|n| n.path.clone())
            .collect();
        let next_num = existing_lessons.len() + 1;
        let raw_lesson = if is_ru {
            format!("{lessons_dir}/Урок {next_num}")
        } else {
            format!("{lessons_dir}/Lesson {next_num}")
        };

        let existing = self.existing_paths_set();
        let _write_guard = self.watcher.scoped_write();
        let new_lesson_path = match create_language_lesson_note(
            &self.config.vault_dir,
            &raw_lesson,
            self.config.effective_study_language(),
            self.config.language,
            &existing,
        ) {
            Ok((rel, doc, modified, size)) => {
                let _ = self.index.upsert_note(&rel, &doc, modified, size);
                rel
            }
            Err(e) => {
                self.push_toast(e, ToastKind::Error);
                return;
            }
        };

        let canvas_path = self
            .vault
            .collections
            .iter()
            .find(|c| {
                c.path
                    .replace('\\', "/")
                    .to_lowercase()
                    .starts_with(&base_prefix_lower)
                    && is_english_canvas_path(&c.path)
            })
            .map(|c| c.path.clone())
            .unwrap_or(default_canvas);

        let is_active_canvas = self.active_canvas.path.as_deref() == Some(canvas_path.as_str());
        let mut canvas_doc = if is_active_canvas {
            Some(self.active_canvas.doc.clone())
        } else {
            read_canvas(&self.config.vault_dir, &canvas_path)
                .ok()
                .map(|(d, _, _)| d)
        };

        let mut commit = LocalCommit::caches(DirtyCaches::ALL);
        if let Some(ref mut doc) = canvas_doc {
            let last_lesson = doc
                .nodes
                .iter()
                .filter(|n| {
                    n.kind == CanvasNodeKind::File
                        && n.file.as_deref().is_some_and(is_english_lesson_path)
                })
                .max_by(|a, b| a.x.partial_cmp(&b.x).unwrap_or(std::cmp::Ordering::Equal))
                .map(|n| (n.id.clone(), n.x, n.y));

            let (new_x, new_y) = match &last_lesson {
                Some((_, lx, ly)) => (lx + 290.0, *ly),
                None => (40.0, 20.0),
            };
            let new_node_id = doc.add_file_node(new_x, new_y, &new_lesson_path, Some("5"));
            if let Some((prev_id, _, _)) = last_lesson {
                doc.add_edge(
                    &prev_id,
                    Some(CanvasSide::Right),
                    &new_node_id,
                    Some(CanvasSide::Left),
                    None,
                );
            }

            let _write_guard = self.watcher.scoped_write();
            if let Ok((modified, size)) = save_canvas(&self.config.vault_dir, &canvas_path, doc) {
                let _ = self.index.upsert_canvas(&canvas_path, doc, modified, size);
                if is_active_canvas {
                    self.active_canvas.doc = doc.clone();
                    self.active_canvas.modified = modified;
                    self.active_canvas.dirty = false;
                    self.active_canvas.selected_node_id = Some(new_node_id);
                    self.active_canvas.needs_fit = true;
                    let sha = compute_text_blob_sha(&doc.serialize_pretty().unwrap_or_default());
                    commit = LocalCommit::with_baseline(&canvas_path, sha, DirtyCaches::ALL);
                }
            }
        }

        self.on_local_commit(commit);
        if open_note_after {
            self.open_note(&new_lesson_path);
            self.view_mode = ViewMode::Editor;
            self.previous_view_mode = ViewMode::Editor;
            self.responsive.last_notes_tab_mode = ViewMode::Editor;
        }
    }

    pub(crate) fn open_english_vocabulary(&mut self) {
        self.active_english.tab = EnglishTab::Vocab;
        self.open_or_create_english_workspace();
    }

    pub(super) fn ensure_english_lesson_vocab_cache(&mut self) {
        let prefix = format!("{}/", self.active_english.base_dir.trim_end_matches('/'))
            .replace('\\', "/")
            .to_lowercase();
        let matching_paths: std::collections::HashSet<&str> = self
            .vault
            .notes
            .iter()
            .filter(|n| {
                let norm = n.path.replace('\\', "/").to_lowercase();
                norm.starts_with(&prefix) && is_english_lesson_path(&n.path)
            })
            .map(|n| n.path.as_str())
            .collect();
        self.active_english
            .lesson_vocab_cache
            .retain(|path, _| matching_paths.contains(path.as_str()));

        for n in &self.vault.notes {
            if !matching_paths.contains(n.path.as_str()) {
                continue;
            }
            let needs_read = self
                .active_english
                .lesson_vocab_cache
                .get(&n.path)
                .is_none_or(|(m, _)| *m != n.modified);
            if needs_read {
                let rows = read_note(&self.config.vault_dir, &n.path)
                    .map(|(doc, _, _)| extract_vocab_from_markdown(&doc.body))
                    .unwrap_or_default();
                self.active_english
                    .lesson_vocab_cache
                    .insert(n.path.clone(), (n.modified, rows));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_existing_vocabulary_across_ru_en_case_and_slugs() {
        let paths = vec![
            "projects/tasks.table.json".to_string(),
            "Английский/Словарь.table.json".to_string(),
        ];
        assert_eq!(
            find_existing_vocabulary_table(&paths, "English", "English"),
            Some("Английский/Словарь.table.json".to_string())
        );

        let slug_paths = vec!["angliiskii/slovar.table.json".to_string()];
        assert_eq!(
            find_existing_vocabulary_table(&slug_paths, "Английский", "English"),
            Some("angliiskii/slovar.table.json".to_string())
        );
    }

    #[test]
    fn repeated_vocabulary_initialization_is_idempotent() {
        struct TempGuard(std::path::PathBuf);
        impl Drop for TempGuard {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }

        let dir = std::env::temp_dir().join(format!("krono_eng_idem_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let _guard = TempGuard(dir.clone());

        let empty = std::collections::HashSet::new();
        let (rel1, ..) = create_collection_preset(
            &dir,
            "Английский/Словарь",
            CollectionViewKind::Table,
            "vocabulary",
            true,
            &empty,
        )
        .unwrap();

        let disk_paths: Vec<String> = crate::storage::vault::list_collection_files(&dir)
            .into_iter()
            .map(|f| f.rel_path)
            .collect();
        assert_eq!(disk_paths.len(), 1);
        assert_eq!(
            find_existing_vocabulary_table(&disk_paths, "English", "English"),
            Some(rel1)
        );
    }

    #[test]
    fn recognizes_slug_and_legacy_english_canvas_paths() {
        assert!(is_english_canvas_path("английский/карта-обучения.canvas"));
        assert!(is_english_canvas_path("Английский/Карта обучения.canvas"));
        assert!(is_english_canvas_path("english/learning-map.canvas"));
        assert!(!is_english_canvas_path("notes/diagram.canvas"));
    }

    #[test]
    fn resolves_existing_english_folder_without_creating_duplicate() {
        let existing = vec!["английский/карта-обучения.canvas".to_string()];
        assert_eq!(
            resolve_existing_base_dir_from_paths(&existing, "english", "English"),
            "английский"
        );
        let existing_en = vec!["English/learning-map.canvas".to_string()];
        assert_eq!(
            resolve_existing_base_dir_from_paths(&existing_en, "английский", "English"),
            "English"
        );
    }
}
