use super::{today_local, ImagePickTarget, KronoApp};
use crate::config::open_in_file_manager;
use crate::i18n::{strings, Lang};
use crate::sync::secrets::{delete_github_token, load_github_token, save_github_token};
use crate::ui::{
    components::ToastKind, markdown_preview::hash_str, CreateItemKind, NavTarget, SettingsTab,
    UiAction, ViewMode,
};
use eframe::egui;
use krono_core::{
    markdown::{extract_embedded_boards, extract_headings},
    path::VaultFileKind,
};
use std::time::Instant;
use zeroize::Zeroize;

impl KronoApp {
    pub(super) fn handle_actions(&mut self, ctx: &egui::Context, actions: Vec<UiAction>) {
        for act in actions {
            match act {
                UiAction::OpenNote(path) => {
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
                        _ => {
                            self.open_note(&path);
                            if self.view_mode != ViewMode::Editor {
                                self.view_anim_at = Some(Instant::now());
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
                UiAction::CreateNote {
                    title,
                    status,
                    tags,
                } => {
                    self.create_and_open_note_with_tags(&title, status, tags, "");
                    self.focus_title_next = true;
                    self.responsive.mobile_showing_list = false;
                    self.responsive.last_notes_showing_list = false;
                    self.responsive.drawer_sidebar_open = false;
                    self.view_mode = ViewMode::Editor;
                    self.responsive.last_notes_tab_mode = ViewMode::Editor;
                }
                UiAction::OpenOrCreateWikilink(target) => {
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
                UiAction::SaveCurrentNote => self.save_current_note_inner(true),
                UiAction::CommitCurrentNoteTitle => self.save_current_note_inner(true),
                UiAction::UpdateNoteStatus { path, status } => {
                    self.update_note_status(&path, status);
                }
                UiAction::MoveNoteInBoard {
                    path,
                    status,
                    insert_before,
                } => {
                    self.move_note_in_board(&path, status, insert_before.as_deref());
                }
                UiAction::MoveItemToFolder {
                    path,
                    target_folder,
                } => {
                    self.move_item_to_folder(&path, &target_folder);
                }
                UiAction::ShiftNoteInBoard { path, delta } => {
                    self.shift_note_in_board(&path, delta);
                }
                UiAction::NavBack => {
                    if self.can_nav_back() {
                        self.nav_cursor -= 1;
                        if let Some(tgt) = self.nav_history.get(self.nav_cursor).cloned() {
                            self.navigate_to_target(tgt, false);
                        }
                    }
                }
                UiAction::NavForward => {
                    if self.can_nav_forward() {
                        self.nav_cursor += 1;
                        if let Some(tgt) = self.nav_history.get(self.nav_cursor).cloned() {
                            self.navigate_to_target(tgt, false);
                        }
                    }
                }
                UiAction::OpenNavTarget(target) => {
                    self.navigate_to_target(target, true);
                }
                UiAction::CloseRecentTab(target) => {
                    self.close_tab_and_update_view(&target);
                }
                UiAction::DeleteFolder(folder) => {
                    let clean = folder.trim_end_matches('/');
                    if !clean.is_empty() {
                        self.delete_target = Some(format!("{clean}/"));
                    }
                }
                UiAction::OpenCreateModalInFolder(folder) => {
                    self.create_modal.open_with(CreateItemKind::Note);
                    self.create_modal.folder = folder;
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                }
                UiAction::CreateInFolder { folder, kind } => {
                    if !folder.is_empty() {
                        self.expand_parents(&format!("{folder}/_"));
                    }
                    self.create_modal.open_with(kind);
                    self.create_modal.folder = folder;
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                }
                UiAction::StartCreateSubfolder(parent) => {
                    self.create_subfolder_parent = Some(parent);
                    self.create_subfolder_draft.clear();
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                }
                UiAction::SendTaskToBoard {
                    task_idx,
                    board_path,
                    move_task,
                } => {
                    self.handle_send_task_to_board(task_idx, &board_path, move_task);
                }
                UiAction::RefreshAssetAudit => {
                    self.refresh_asset_audit();
                }
                UiAction::DeleteUnusedAssets => {
                    self.delete_unused_assets();
                }
                UiAction::DeleteSingleAsset(rel) => {
                    self.delete_single_asset(&rel);
                }
                UiAction::StartRename(path) => {
                    let current_title = self
                        .notes
                        .iter()
                        .find(|n| n.path == path)
                        .map(|n| n.title.clone())
                        .or_else(|| {
                            self.collections
                                .iter()
                                .find(|c| c.path == path)
                                .map(|c| c.title.clone())
                        })
                        .unwrap_or_else(|| path.clone());
                    self.rename_draft = current_title;
                    self.rename_target = Some(path);
                }
                UiAction::DuplicateNote(path) => self.perform_duplicate(&path),
                UiAction::RequestDelete(path) => self.delete_target = Some(path),
                UiAction::SetViewMode(mode) => {
                    if self.view_mode != mode {
                        self.view_anim_at = Some(Instant::now());
                    }
                    if mode != ViewMode::Settings {
                        self.previous_view_mode = mode;
                    }
                    if matches!(
                        mode,
                        ViewMode::Editor | ViewMode::Collection | ViewMode::Canvas
                    ) {
                        self.responsive.last_notes_tab_mode = mode;
                    }
                    self.view_mode = mode;
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                    if matches!(
                        mode,
                        ViewMode::Tasks
                            | ViewMode::Table
                            | ViewMode::Board
                            | ViewMode::Graph
                            | ViewMode::Overview
                    ) {
                        self.record_nav(NavTarget::View(mode));
                    }
                }
                UiAction::ReturnToNotesTab => {
                    self.save_current_note();
                    let was_empty = self.view_mode == ViewMode::Editor
                        && self.selected_path.is_none()
                        && self.split.right.is_none();
                    self.enter_empty_state();
                    if !was_empty {
                        self.view_anim_at = Some(Instant::now());
                    }
                    self.previous_view_mode = ViewMode::Editor;
                    self.responsive.last_notes_tab_mode = ViewMode::Editor;
                    self.responsive.mobile_showing_list = false;
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                }
                UiAction::SetEditorMode(mode) => {
                    self.editor_mode = mode;
                    self.note_anim_at = Some(Instant::now());
                }
                UiAction::MobileShowNotesList => {
                    self.view_mode = ViewMode::Editor;
                    self.previous_view_mode = ViewMode::Editor;
                    self.responsive.mobile_showing_list = true;
                    self.responsive.last_notes_tab_mode = ViewMode::Editor;
                    self.responsive.last_notes_showing_list = true;
                    self.responsive.drawer_inspector_open = false;
                }
                UiAction::OpenCreateModal(opt_kind) => {
                    self.create_modal
                        .open_with(opt_kind.unwrap_or(CreateItemKind::Note));
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                }
                UiAction::CreateFromModal {
                    kind,
                    title,
                    folder,
                    preset_id,
                } => {
                    self.create_from_modal(kind, &title, &folder, &preset_id);
                }
                UiAction::ToggleSidebar => {
                    if self.responsive.last_layout_class.is_desktop() {
                        self.config.sidebar_open = !self.config.sidebar_open;
                        let _ = self.config.save();
                    } else {
                        self.responsive.drawer_sidebar_open = !self.responsive.drawer_sidebar_open;
                        if self.responsive.drawer_sidebar_open {
                            self.responsive.drawer_inspector_open = false;
                        }
                    }
                }
                UiAction::ToggleInspector => {
                    if self.responsive.last_layout_class.is_desktop() {
                        self.config.inspector_open = !self.config.inspector_open;
                        let _ = self.config.save();
                    } else {
                        self.responsive.drawer_inspector_open =
                            !self.responsive.drawer_inspector_open;
                        if self.responsive.drawer_inspector_open {
                            self.responsive.drawer_sidebar_open = false;
                        }
                    }
                }
                UiAction::ToggleTheme => {
                    self.config.toggle_theme_polarity();
                    self.set_target_palette(ctx, false);
                    let _ = self.config.save();
                }
                UiAction::ToggleLang => {
                    self.config.language = self.config.language.toggle();
                    let _ = self.config.save();
                    if self.active_collection.path.is_some()
                        && self
                            .active_collection
                            .doc
                            .localize_media_library_in_place(self.config.language == Lang::Ru)
                    {
                        self.save_current_collection();
                    }
                }
                UiAction::OpenPalette => {
                    self.palette_open = true;
                    self.palette_query.clear();
                    self.palette_selected = 0;
                    self.refresh_palette_hits();
                }
                UiAction::OpenScratchpad => {
                    self.toggle_scratchpad(ctx);
                }
                UiAction::OpenSettings(tab) => {
                    if self.view_mode != ViewMode::Settings {
                        self.previous_view_mode = self.view_mode;
                        self.view_anim_at = Some(Instant::now());
                    }
                    if self.settings_tab != tab {
                        self.settings_tab_anim_at = Some(Instant::now());
                    }
                    self.view_mode = ViewMode::Settings;
                    self.settings_tab = tab;
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                    self.vault_draft = self.config.vault_dir.to_string_lossy().to_string();
                    if tab == SettingsTab::Storage {
                        self.refresh_asset_audit();
                    }
                }
                UiAction::CloseSettings => {
                    if self.view_mode == ViewMode::Settings {
                        self.view_anim_at = Some(Instant::now());
                        self.view_mode = if self.previous_view_mode == ViewMode::Settings {
                            ViewMode::Editor
                        } else {
                            self.previous_view_mode
                        };
                    }
                }
                UiAction::SyncNow => self.trigger_sync(ctx),
                UiAction::TestGitHubConnection => {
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
                            self.has_saved_github_token = false;
                            let s = strings(self.config.language);
                            self.test_feedback =
                                Some((false, s.gh_token_missing_toast.to_string()));
                        }
                        Err(e) => {
                            self.test_feedback = Some((false, e));
                        }
                    }
                }
                UiAction::SaveGitHubToken => {
                    let trimmed = self.token_draft.trim().to_string();
                    if !trimmed.is_empty() {
                        match save_github_token(&trimmed) {
                            Ok(()) => {
                                self.token_draft.zeroize();
                                self.token_draft.clear();
                                self.has_saved_github_token = true;
                                self.token_replace_mode = false;
                                self.test_feedback = None;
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
                UiAction::DeleteGitHubToken => match delete_github_token() {
                    Ok(()) => {
                        self.token_draft.zeroize();
                        self.token_draft.clear();
                        self.has_saved_github_token = false;
                        self.token_replace_mode = false;
                        self.test_feedback = None;
                        self.reload_index_caches();
                        let s = strings(self.config.language);
                        self.push_toast(s.gh_token_deleted_toast, ToastKind::Info);
                    }
                    Err(e) => {
                        self.push_toast(e, ToastKind::Error);
                    }
                },
                UiAction::SaveTmdbToken => {
                    let trimmed = self.tmdb_token_draft.trim().to_string();
                    if !trimmed.is_empty() {
                        match crate::sync::secrets::save_tmdb_token(&trimmed) {
                            Ok(()) => {
                                self.tmdb_token_draft.zeroize();
                                self.tmdb_token_draft.clear();
                                self.has_saved_tmdb_token = true;
                                self.tmdb_token_replace_mode = false;
                                let s = strings(self.config.language);
                                self.push_toast(s.tmdb_token_saved_toast, ToastKind::Success);
                            }
                            Err(e) => self.push_toast(e, ToastKind::Error),
                        }
                    }
                }
                UiAction::DeleteTmdbToken => match crate::sync::secrets::delete_tmdb_token() {
                    Ok(()) => {
                        self.tmdb_token_draft.zeroize();
                        self.tmdb_token_draft.clear();
                        self.has_saved_tmdb_token = false;
                        self.tmdb_token_replace_mode = false;
                        let s = strings(self.config.language);
                        self.push_toast(s.tmdb_token_deleted_toast, ToastKind::Info);
                    }
                    Err(e) => self.push_toast(e, ToastKind::Error),
                },
                UiAction::SetTagFilter(tag) => {
                    self.active_tag_filters = tag.into_iter().collect();
                }
                UiAction::ToggleTagFilter(tag) => {
                    if let Some(pos) = self
                        .active_tag_filters
                        .iter()
                        .position(|t| t.eq_ignore_ascii_case(&tag))
                    {
                        self.active_tag_filters.remove(pos);
                    } else {
                        self.active_tag_filters.push(tag);
                    }
                }
                UiAction::SetTagFilterMode(mode) => {
                    self.tag_filter_mode = mode;
                }
                UiAction::ClearTagFilters => {
                    self.active_tag_filters.clear();
                }
                UiAction::ToggleFolder(folder) => {
                    if !self.expanded_folders.remove(&folder) {
                        self.expanded_folders.insert(folder);
                    }
                }
                UiAction::ToastInfo(msg) => {
                    self.push_toast(msg, ToastKind::Info);
                }
                UiAction::MarkDirty => {
                    self.dirty = true;
                    self.last_edit_at = Some(Instant::now());
                    // Both derivations scan the whole note, so on every keystroke they are only
                    // worth running when the markers they look for can actually have changed.
                    if self.current_doc.body.contains('#') {
                        self.cached_headings = extract_headings(&self.current_doc.body);
                    } else if !self.cached_headings.is_empty() {
                        self.cached_headings.clear();
                    }
                    if self.current_doc.body.contains("![[") {
                        let refs = extract_embedded_boards(&self.current_doc.body);
                        if refs.len() != self.embedded_boards.len() {
                            self.refresh_embedded_boards();
                        }
                    } else if !self.embedded_boards.is_empty() {
                        self.refresh_embedded_boards();
                    }
                }
                UiAction::ToggleTask(task_idx) => {
                    let ref_date = self
                        .selected_path
                        .as_deref()
                        .and_then(krono_core::daily::parse_daily_note_path)
                        .unwrap_or_else(super::today_local);
                    if let Some(updated) = krono_core::tasks::toggle_task_in_markdown(
                        &self.current_doc.body,
                        task_idx,
                        ref_date,
                    ) {
                        self.current_doc.body = updated;
                        self.dirty = true;
                        self.last_edit_at = Some(Instant::now());
                        self.save_current_note();
                    }
                }
                UiAction::ToggleVaultTask { path, task_idx } => {
                    self.toggle_vault_task(&path, task_idx);
                }
                UiAction::CarryOverDailyTasks => {
                    self.carry_over_daily_tasks();
                }
                UiAction::GenerateWeeklyReview => {
                    self.generate_weekly_review();
                }
                UiAction::ConvertTaskToNote {
                    source_path,
                    task_idx,
                } => {
                    self.convert_task_to_note(&source_path, task_idx);
                }
                UiAction::ConvertRecordToNote { record_id } => {
                    self.convert_record_to_note(&record_id);
                }
                UiAction::CreateMediaReviewNote(record_id) => {
                    self.create_media_review_note(&record_id);
                }
                UiAction::OpenTmdbSearch => {
                    self.active_collection.tmdb_ui.open_search_fresh();
                }
                UiAction::RequestTmdbRecommendations => {
                    self.start_tmdb_recommendations(ctx);
                }
                UiAction::RequestTmdbSimilar { kind, tmdb_id } => {
                    self.start_tmdb_similar(ctx, kind, tmdb_id);
                }
                UiAction::RequestTmdbByGenres { kind, genre_keys } => {
                    self.start_tmdb_by_genres(ctx, kind, genre_keys);
                }
                UiAction::TmdbSearch(query) => {
                    self.start_tmdb_search(ctx, query);
                }
                UiAction::TmdbAddMedia { item, status_opt } => {
                    self.start_tmdb_add_media(ctx, item, status_opt);
                }
                UiAction::BookSearch(query) => {
                    self.start_book_search(ctx, query);
                }
                UiAction::AddBookMedia { item, status_opt } => {
                    self.insert_book_media_record(item, &status_opt);
                }
                UiAction::OpenSidebarModule(module) => {
                    self.open_sidebar_module(module);
                }
                UiAction::ToggleSidebarModules => {
                    self.config.show_sidebar_modules = !self.config.show_sidebar_modules;
                    if self.config.show_sidebar_modules
                        && !self.config.show_module_media_library
                        && !self.config.show_module_english
                    {
                        self.config.show_module_media_library = true;
                        self.config.show_module_english = true;
                    }
                    let _ = self.config.save();
                }
                UiAction::CreateNextEnglishLesson { open_note } => {
                    self.create_next_english_lesson(open_note);
                }
                UiAction::OpenEnglishVocabulary => {
                    self.open_english_vocabulary();
                }
                UiAction::CopyText(text) => {
                    self.copied_code_hash = Some(hash_str(&text));
                    self.copied_code_at = Some(Instant::now());
                    ctx.copy_text(text);
                }
                UiAction::ApplyVaultDir(dir) => self.switch_vault(&dir),
                UiAction::OpenVaultFolder => {
                    if let Err(e) = open_in_file_manager(&self.config.vault_dir) {
                        self.push_toast(e, ToastKind::Error);
                    }
                }
                UiAction::RebuildIndex => {
                    match self.index.rebuild_from_disk(&self.config.vault_dir) {
                        Ok(()) => {
                            self.reload_index_caches();
                            self.refresh_document_derivations();
                            self.refresh_embedded_boards();
                            let s = strings(self.config.language);
                            self.push_toast(s.toast_index_rebuilt, ToastKind::Success);
                        }
                        Err(e) => self.push_toast(e, ToastKind::Error),
                    }
                }
                UiAction::ConfigChanged => {
                    self.config.ui_zoom =
                        crate::config::AppConfig::clamp_ui_zoom(self.config.ui_zoom);
                    ctx.set_zoom_factor(self.config.ui_zoom);
                    if self.applied_custom_titlebar != self.config.custom_titlebar {
                        self.applied_custom_titlebar = self.config.custom_titlebar;
                        ctx.send_viewport_cmd(egui::ViewportCommand::Decorations(
                            !self.config.custom_titlebar,
                        ));
                    }
                    self.set_target_palette(ctx, false);
                    let _ = self.config.save();
                    if self.active_collection.path.is_some()
                        && self
                            .active_collection
                            .doc
                            .localize_media_library_in_place(self.config.language == Lang::Ru)
                    {
                        self.save_current_collection();
                    }
                }
                UiAction::TogglePin(path) => {
                    self.toggle_pin(&path);
                }
                UiAction::OpenOrCreateDailyNote(date) => {
                    self.open_or_create_daily_note(date);
                    self.responsive.mobile_showing_list = false;
                    self.responsive.drawer_sidebar_open = false;
                    self.view_mode = ViewMode::Editor;
                }
                UiAction::OpenTodayNote => {
                    let today = today_local();
                    self.calendar_year = today.year;
                    self.calendar_month = today.month;
                    self.open_or_create_daily_note(today);
                    self.responsive.mobile_showing_list = false;
                    self.responsive.drawer_sidebar_open = false;
                    self.view_mode = ViewMode::Editor;
                }
                UiAction::ToggleCalendar => {
                    self.config.calendar_open = !self.config.calendar_open;
                    let _ = self.config.save();
                }
                UiAction::ExternalReloadFromDisk => {
                    if let Some(path) = self.selected_path.clone() {
                        self.dirty = false;
                        self.external_conflict_open_note = false;
                        self.open_note(&path);
                    }
                }
                UiAction::ExternalKeepMine => {
                    self.external_conflict_open_note = false;
                    self.save_current_note();
                }
                UiAction::ExternalSaveConflictCopy => {
                    self.save_external_conflict_copy();
                }
                UiAction::OpenCollection(path) => {
                    self.open_collection(&path);
                    self.responsive.mobile_showing_list = false;
                    self.responsive.drawer_sidebar_open = false;
                }
                UiAction::CreateCollection { title, kind } => {
                    self.create_and_open_collection(&title, kind);
                    self.responsive.mobile_showing_list = false;
                    self.responsive.drawer_sidebar_open = false;
                }
                UiAction::SetCollectionView(vkind) => {
                    self.active_collection.active_view = vkind;
                }
                UiAction::SaveCurrentCollection => {
                    self.save_current_collection();
                }
                UiAction::MarkCollectionDirty => {
                    self.active_collection.dirty = true;
                    self.active_collection.last_edit_at = Some(Instant::now());
                }
                UiAction::CollectionExternalReload => {
                    if let Some(p) = self.active_collection.path.clone() {
                        self.active_collection.dirty = false;
                        self.active_collection.external_conflict = false;
                        self.open_collection(&p);
                    }
                }
                UiAction::CollectionExternalKeepMine => {
                    self.active_collection.external_conflict = false;
                    self.save_current_collection();
                }
                UiAction::CollectionExternalSaveConflictCopy => {
                    self.save_collection_external_conflict_copy();
                }
                UiAction::OpenCanvas(path) => {
                    self.open_canvas(&path);
                    self.responsive.mobile_showing_list = false;
                    self.responsive.drawer_sidebar_open = false;
                }
                UiAction::SaveCurrentCanvas => {
                    self.save_current_canvas();
                }
                UiAction::MarkCanvasDirty => {
                    self.active_canvas.dirty = true;
                    self.active_canvas.last_edit_at = Some(Instant::now());
                }
                UiAction::CanvasExternalReload => {
                    if let Some(p) = self.active_canvas.path.clone() {
                        self.active_canvas.dirty = false;
                        self.active_canvas.external_conflict = false;
                        self.open_canvas(&p);
                    }
                }
                UiAction::CanvasExternalKeepMine => {
                    self.active_canvas.external_conflict = false;
                    self.save_current_canvas();
                }
                UiAction::CanvasExternalSaveConflictCopy => {
                    self.save_canvas_external_conflict_copy();
                }
                UiAction::ExportCanvasToMarkdown => {
                    self.export_active_canvas_to_markdown();
                }
                UiAction::ConvertCanvasCardToNote {
                    node_id,
                    custom_title,
                } => {
                    self.convert_canvas_card_to_note(&node_id, &custom_title);
                }
                UiAction::OpenGraphForNode(path) => {
                    self.graph_state.sync_if_needed(
                        &self.notes,
                        &self.collections,
                        &self.all_links,
                    );
                    self.graph_state.focus_node(&path, ctx.viewport_rect());
                    if self.view_mode != ViewMode::Graph {
                        self.view_anim_at = Some(Instant::now());
                    }
                    self.view_mode = ViewMode::Graph;
                    self.previous_view_mode = ViewMode::Graph;
                    self.responsive.drawer_sidebar_open = false;
                    self.responsive.drawer_inspector_open = false;
                    self.responsive.mobile_showing_list = false;
                }
                UiAction::PickImageForEditor => {
                    self.spawn_image_picker(ctx, ImagePickTarget::Editor);
                }
                UiAction::PickImageForCanvas => {
                    self.spawn_image_picker(ctx, ImagePickTarget::Canvas);
                }
                UiAction::PasteClipboardImage => {
                    self.try_paste_image_from_clipboard(ctx, true);
                }
                UiAction::OpenImageLightbox(path) => {
                    self.lightbox_image = Some(path);
                }
                UiAction::CreateLinkedBoardForCurrentNote => {
                    self.create_linked_board_for_current_note();
                }
                UiAction::ExtractSelectionToNote {
                    start_char,
                    end_char,
                } => {
                    self.extract_selection_to_note(start_char, end_char);
                }
                UiAction::AddWordToDictionary(word) => {
                    if let Err(e) = self
                        .spellchecker
                        .add_user_word(&self.config.vault_dir, &word)
                    {
                        self.push_toast(e, ToastKind::Error);
                    }
                }
                UiAction::OpenGlobalReplace => {
                    self.open_global_replace_modal();
                }
                UiAction::OpenTagRename(tag_opt) => {
                    self.open_tag_rename_modal(tag_opt);
                }
                UiAction::AdjustUiZoom(delta) => {
                    self.config.ui_zoom =
                        crate::config::AppConfig::clamp_ui_zoom(self.config.ui_zoom + delta);
                    ctx.set_zoom_factor(self.config.ui_zoom);
                    let _ = self.config.save();
                    let pct = (self.config.ui_zoom * 100.0).round() as i32;
                    let label = if self.config.language == Lang::Ru {
                        format!("Масштаб: {pct}%")
                    } else {
                        format!("Zoom: {pct}%")
                    };
                    self.push_toast(label, ToastKind::Info);
                }
                UiAction::ResetUiZoom => {
                    self.config.ui_zoom = 1.0;
                    ctx.set_zoom_factor(1.0);
                    let _ = self.config.save();
                    let label = if self.config.language == Lang::Ru {
                        "Масштаб: 100%"
                    } else {
                        "Zoom: 100%"
                    };
                    self.push_toast(label, ToastKind::Info);
                }
                UiAction::ToggleZenMode => {
                    self.zen_mode = !self.zen_mode;
                    if self.zen_mode {
                        if self.selected_path.is_none() {
                            if let Some(first) = self.notes.first().map(|n| n.path.clone()) {
                                self.open_note(&first);
                            }
                        }
                        self.view_mode = ViewMode::Editor;
                    }
                }
                UiAction::TogglePinFolder(folder_path) => {
                    if let Some(pos) = self
                        .config
                        .pinned_folders
                        .iter()
                        .position(|f| f == &folder_path)
                    {
                        self.config.pinned_folders.remove(pos);
                    } else {
                        self.config.pinned_folders.push(folder_path);
                    }
                    let _ = self.config.save();
                }
                UiAction::CollapseAllFolders => {
                    self.expanded_folders.clear();
                }
                UiAction::ReorderFolder {
                    parent_prefix,
                    folder_path,
                    to_index,
                } => {
                    self.reorder_folder_in_config(&parent_prefix, &folder_path, to_index);
                }
                UiAction::TogglePinTab(target) => {
                    self.toggle_pin_tab(&target);
                }
                UiAction::ReorderRecentTab { target, to_index } => {
                    self.reorder_recent_tab(&target, to_index);
                }
                UiAction::OpenInSplit(target) => {
                    self.open_in_split(target);
                }
                UiAction::ToggleSplitRight => {
                    self.toggle_split_right();
                }
                UiAction::CloseSplit => {
                    self.close_split();
                }
                UiAction::EmbeddedBoard(eb) => {
                    self.handle_embedded_board_action(eb);
                }
                UiAction::CheckForUpdates => {
                    self.update_status_msg = None;
                    self.update_worker.start_check(
                        self.config.include_prerelease_updates,
                        false,
                        self.config.language,
                        ctx.clone(),
                    );
                }
                UiAction::InstallUpdate => {
                    if let Some(upd) = self.available_update.clone() {
                        self.flush_unsaved_documents();
                        self.update_worker
                            .start_install(upd, self.config.language, ctx.clone());
                    }
                }
                UiAction::LoadNoteHistory(path) => {
                    self.request_note_history(&path);
                }
                UiAction::SelectHistoryVersion { path, sha } => {
                    self.request_history_version(&path, &sha);
                }
                UiAction::RestoreHistoryVersion { path, content } => {
                    self.restore_history_version(&path, &content);
                }
                UiAction::OpenCreateEncryptedNote => {
                    self.open_create_encrypted_modal();
                }
                UiAction::OpenEncryptCurrentNote => {
                    if let Some(path) = self.selected_path.clone() {
                        self.open_encrypt_existing_modal(&path);
                    }
                }
                UiAction::OpenUnlockModal(path) => {
                    self.open_unlock_modal(&path);
                }
                UiAction::LockVaultNow => {
                    self.lock_vault();
                }
                UiAction::CopySecretToClipboard(secret) => {
                    self.copy_secret_with_autoclear(secret);
                }
                UiAction::ExportNoteHtml => {
                    self.export_current_note_html();
                }
                UiAction::ExportNotePdf => {
                    self.export_current_note_pdf();
                }
                UiAction::ExportNoteAsPdf(path) => self.export_note_pdf(&path),
                UiAction::ExportNoteAsMarkdown(path) => self.export_note_markdown(&path),
                UiAction::QuickAddDailyTask(text) => {
                    self.quick_add_daily_task(&text);
                }
                UiAction::JumpToHeading { path, line, text } => {
                    if let Some(p) = path {
                        if self.selected_path.as_deref() != Some(p.as_str()) {
                            self.open_note(&p);
                        }
                    }
                    self.view_mode = ViewMode::Editor;
                    crate::ui::command_palette::request_heading_jump(ctx, line, text);
                    ctx.request_repaint();
                }
            }
        }
    }
}
