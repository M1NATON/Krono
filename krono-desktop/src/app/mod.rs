use crate::config::AppConfig;
use crate::i18n::strings;
use crate::notifications::TaskNotificationTracker;
#[cfg(debug_assertions)]
use crate::shot_runner::ShotRunner;
use crate::storage::cover_cache::CoverCache;
use crate::storage::index::{
    BacklinkHit, CollectionMeta, RawLinkEdge, SearchHit, VaultIndex, VaultTaskRow,
};
use crate::storage::vault::{
    ensure_starter_vault, list_vault_folders, migrate_diary_hierarchy, AssetAuditEntry,
};
use crate::storage::watcher::VaultWatcher;
use crate::sync::secrets::{
    has_github_token, has_tmdb_token, load_github_token, migrate_legacy_token,
};
use crate::sync::tmdb::TmdbEvent;
use crate::sync::updater::{AvailableUpdate, UpdateWorker};
use crate::sync::worker::SyncWorker;
use crate::tray::SystemTrayHandle;
use crate::ui::bulk_modals::{GlobalReplaceState, TagRenameState};
use crate::ui::canvas_view::CanvasEditorState;
use crate::ui::collection_view::CollectionEditorState;
use crate::ui::components::{render_toasts, Toast, ToastKind};
use crate::ui::dialogs::{render_first_run_screen, CreateModalState, FirstRunAction};
use crate::ui::graph_view::{GraphState, LocalGraphData};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::inspector::OutgoingLinkInfo;
use crate::ui::motion::ease_in_out_cubic;
use crate::ui::scratchpad::ScratchpadState;
use crate::ui::storyboard::state::StoryboardEditorState;
use crate::ui::tasks_view::TasksViewState;
use crate::ui::theme::{apply_palette, setup_fonts, ThemePalette};
use crate::ui::vault_map_view::VaultMapState;
use crate::ui::BoardSort;
use crate::ui::EditorMode;
use crate::ui::LayoutClass;
use crate::ui::NavTarget;
use crate::ui::PagesKindFilter;
use crate::ui::PagesSortOrder;
use crate::ui::SettingsTab;
use crate::ui::TableColumnWidths;
use crate::ui::TableSort;
use crate::ui::VaultCounts;
use crate::ui::ViewMode;
use chrono::Datelike;
use eframe::egui;
use krono_core::collection::CollectionDoc;
use krono_core::daily::{parse_daily_note_path, SimpleDate};
use krono_core::markdown::Heading;
use krono_core::note::{NoteDocument, NoteMeta, NoteStatus};
use krono_core::path::VaultFileKind;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

mod actions;
mod bulk;
mod canvas;
mod capture;
mod collections;
pub(crate) mod english;
mod export;
mod frame;
pub(crate) mod history;
pub(crate) mod mru;
mod notes;
mod shortcuts;
mod split;
mod storyboard;
mod sync;
mod tasks;
pub(crate) mod vault_crypto;
mod vault_ops;

#[derive(Clone, Copy)]
enum ImagePickTarget {
    Editor,
    Canvas,
}

/// Editor caret/selection captured before the command palette opens.
#[derive(Clone)]
pub(super) struct PaletteRestore {
    pub path: String,
    pub cursor: Option<usize>,
    pub range: Option<(usize, usize)>,
}

pub(crate) fn today_local() -> SimpleDate {
    let d = chrono::Local::now().date_naive();
    SimpleDate::from_ymd(d.year(), d.month(), d.day()).unwrap_or(SimpleDate {
        year: 2026,
        month: 1,
        day: 1,
    })
}

pub(crate) struct TableFilterUiState {
    pub(crate) filter_query: String,
    pub(crate) status_filter: Option<NoteStatus>,
    pub(crate) sort: TableSort,
    pub(crate) col_widths: TableColumnWidths,
}

impl Default for TableFilterUiState {
    fn default() -> Self {
        Self {
            filter_query: String::new(),
            status_filter: None,
            sort: TableSort::ModifiedDesc,
            col_widths: TableColumnWidths::default(),
        }
    }
}

#[derive(Default)]
pub(crate) struct BoardQuickAddState {
    pub(crate) sort: BoardSort,
    pub(crate) quick_add_status: Option<NoteStatus>,
    pub(crate) quick_add_title: String,
    pub(crate) quick_add_tags: Vec<String>,
    pub(crate) quick_add_tag_input: String,
}

#[derive(Default)]
pub(crate) struct SnippetDraftState {
    pub(crate) trigger: String,
    pub(crate) label: String,
    pub(crate) content: String,
}

#[derive(Default)]
pub(crate) struct CommandPaletteState {
    pub(crate) open: bool,
    pub(crate) query: String,
    pub(crate) selected: usize,
    pub(crate) hits: Vec<SearchHit>,
    pub(super) restore: Option<PaletteRestore>,
}

pub(crate) struct SyncRuntimeState {
    pub(crate) last_sync_ts: Option<i64>,
    pub(crate) last_sync_commit: Option<String>,
    pub(crate) last_auto_sync_check: Instant,
    pub(crate) sync_angle: f32,
    pub(crate) pending_sync_changes: usize,
}

pub(crate) struct SettingsUiState {
    pub(crate) tab: SettingsTab,
    pub(crate) recording_shortcut: Option<crate::keybindings::ShortcutAction>,
    pub(crate) vault_draft: String,
    pub(crate) has_saved_github_token: bool,
    pub(crate) has_saved_tmdb_token: bool,
    pub(crate) token_replace_mode: bool,
    pub(crate) token_draft: Zeroizing<String>,
    pub(crate) tmdb_token_replace_mode: bool,
    pub(crate) tmdb_token_draft: Zeroizing<String>,
    pub(crate) test_feedback: Option<(bool, String)>,
    pub(crate) snippet_draft: SnippetDraftState,
}

#[derive(Default)]
pub(crate) struct NavHistoryState {
    pub(crate) history: Vec<NavTarget>,
    pub(crate) cursor: usize,
    pub(crate) suppress_push: bool,
    pub(crate) recent_tabs: Vec<NavTarget>,
    pub(crate) tab_mru: mru::TabMru,
    pub(crate) ctrl_tab: Option<mru::CtrlTabState>,
}

pub(crate) struct ResponsiveDrawerState {
    pub(crate) last_layout_class: LayoutClass,
    pub(crate) drawer_sidebar_open: bool,
    pub(crate) drawer_inspector_open: bool,
    pub(crate) mobile_showing_list: bool,
    pub(crate) last_notes_tab_mode: ViewMode,
    pub(crate) last_notes_showing_list: bool,
    pub(crate) mobile_board_tab: NoteStatus,
}

impl Default for ResponsiveDrawerState {
    fn default() -> Self {
        Self {
            last_layout_class: LayoutClass::Desktop,
            drawer_sidebar_open: false,
            drawer_inspector_open: false,
            mobile_showing_list: false,
            last_notes_tab_mode: ViewMode::Editor,
            last_notes_showing_list: false,
            mobile_board_tab: NoteStatus::Todo,
        }
    }
}

pub struct KronoApp {
    pub(crate) config: AppConfig,
    palette_from: ThemePalette,
    palette_target: ThemePalette,
    pub(crate) palette: ThemePalette,
    palette_anim_at: Option<Instant>,
    index: VaultIndex,
    watcher: VaultWatcher,
    sync_worker: SyncWorker,

    pub(crate) notes: Vec<NoteMeta>,
    pub(crate) collections: Vec<CollectionMeta>,
    pub(crate) vault_tasks: Vec<VaultTaskRow>,
    pub(crate) all_links: Vec<RawLinkEdge>,
    tag_counts: Vec<(String, usize)>,
    cached_link_count: usize,
    resolved_titles: HashSet<String>,
    pub(crate) vault_revision: u64,

    pub(crate) selected_path: Option<String>,
    pub(crate) current_doc: NoteDocument,
    current_modified: i64,
    pub(crate) dirty: bool,
    last_edit_at: Option<Instant>,

    pub(crate) active_collection: CollectionEditorState,
    pub(crate) active_canvas: CanvasEditorState,
    pub(crate) active_storyboard: StoryboardEditorState,
    pub(crate) active_english: crate::ui::english::state::EnglishHubState,
    pub(crate) create_modal: CreateModalState,
    cached_custom_templates: Option<Vec<crate::storage::vault::CustomTemplateInfo>>,
    pub(crate) image_cache: ImageTextureCache,
    pub(crate) cover_cache: CoverCache,
    pub(crate) spellchecker: crate::spellcheck::SpellChecker,
    pub(crate) embedded_notes_cache:
        HashMap<String, (i64, crate::ui::markdown_preview::EmbeddedNoteData)>,
    pub(crate) lightbox_image: Option<String>,
    pub(crate) embedded_boards: HashMap<String, CollectionDoc>,
    pending_image_pick: Option<(ImagePickTarget, mpsc::Receiver<Option<PathBuf>>)>,
    pending_export: Option<mpsc::Receiver<Result<String, String>>>,
    last_local_save_at: Option<Instant>,
    last_cmd_modifier_at: Option<Instant>,
    v_key_pressed_unmodified: bool,
    insert_key_pressed_unmodified: bool,
    saw_text_paste_at: Option<Instant>,
    saw_press_paste_at: Option<Instant>,

    // Cached inspector/preview/graph derivations (never recomputed per-frame unnecessarily)
    cached_headings: Vec<Heading>,
    cached_backlinks: Vec<BacklinkHit>,
    cached_outgoing: Vec<OutgoingLinkInfo>,
    pub(crate) graph_state: GraphState,
    pub(crate) local_graph_data: LocalGraphData,
    pub(crate) local_graph_depth: usize,

    pub(crate) view_mode: ViewMode,
    previous_view_mode: ViewMode,
    view_anim_at: Option<Instant>,
    note_anim_at: Option<Instant>,
    settings_tab_anim_at: Option<Instant>,
    pub(crate) editor_mode: EditorMode,
    active_tag_filters: Vec<String>,
    tag_filter_mode: crate::ui::TagFilterMode,
    sidebar_tag_query: String,
    pub(crate) vault_ui_state: crate::config::VaultUiState,
    pub(crate) kb_nav: crate::ui::KeyboardNavState,
    pub(crate) expanded_folders: HashSet<String>,

    // Sidebar / Editor / Table / Board transient UI states
    pub(crate) pages_filter: PagesKindFilter,
    pub(crate) pages_sort: PagesSortOrder,
    pub(crate) pages_filter_open: bool,
    pub(crate) sidebar_tree_tab: crate::ui::SidebarTreeTab,
    new_tag_input: String,
    adding_tag: bool,
    table_ui: TableFilterUiState,
    board_ui: BoardQuickAddState,
    pub(crate) tasks_view_state: TasksViewState,
    task_notifier: TaskNotificationTracker,

    // Command palette
    pub(crate) cmd_palette: CommandPaletteState,

    // Settings & Dialogs & Toasts
    pub(crate) settings_ui: SettingsUiState,
    pub(crate) rename_target: Option<String>,
    rename_draft: String,
    pub(crate) delete_target: Option<String>,
    first_run_open: bool,
    first_run_seed_examples: bool,
    pub(crate) vault_folders: Vec<String>,
    create_subfolder_parent: Option<String>,
    create_subfolder_draft: String,
    toasts: Vec<Toast>,

    // Sync & Clipboard indicators
    pub(crate) sync_ui: SyncRuntimeState,
    fps_last_frame_at: Option<Instant>,
    fps_ema_ms: f32,
    fps_last_cpu_ms: f32,

    // Stage 3: Calendar, Markdown Assist & Sync status
    pub(crate) calendar_year: i32,
    pub(crate) calendar_month: u32,
    pub(crate) daily_dates: HashSet<SimpleDate>,
    pub(crate) external_conflict_open_note: bool,
    focus_title_next: bool,
    focus_body_next: bool,
    /// Reset the caret to char 0 and focus the body on the next editor frame.
    start_at_top_next: bool,
    copied_code_hash: Option<u64>,
    copied_code_at: Option<Instant>,

    // Responsive layout & mobile navigation state
    pub(crate) responsive: ResponsiveDrawerState,

    // Mega sprint: History/Recent Tabs, Global Vault Map, Global Attachment Archive
    pub(crate) nav: NavHistoryState,
    pub(crate) vault_map: VaultMapState,
    pub(crate) asset_audit: Vec<AssetAuditEntry>,
    pub(crate) asset_audit_only_unused: bool,

    // In-app GitHub Releases auto-updater
    update_worker: UpdateWorker,
    pub(crate) available_update: Option<AvailableUpdate>,
    pub(crate) update_status_msg: Option<String>,

    // Quick capture (Scratchpad + Tray)
    pub(crate) scratchpad: ScratchpadState,
    pub(crate) floating_note: crate::ui::floating_note::FloatingNoteState,
    tray: SystemTrayHandle,

    // Stage 5.1 bulk edit modals
    pub(crate) global_replace: GlobalReplaceState,
    pub(crate) tag_rename: TagRenameState,

    // Stage 5.2 / 5.3 shell state
    pub(crate) zen_mode: bool,
    pub(crate) applied_custom_titlebar: bool,
    pub(crate) split: split::SplitViewState,
    pub(crate) history: history::HistoryState,
    pub(crate) vault_crypto: vault_crypto::VaultCryptoState,

    // TMDB background channel
    pub(crate) tmdb_tx: mpsc::Sender<TmdbEvent>,
    pub(crate) tmdb_rx: mpsc::Receiver<TmdbEvent>,

    #[cfg(debug_assertions)]
    pub(crate) shot_runner: Option<ShotRunner>,
}

impl KronoApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Self, String> {
        let (mut config, config_existed) = AppConfig::load_with_existed();
        config.ui_zoom = AppConfig::clamp_ui_zoom(config.ui_zoom);
        cc.egui_ctx.options_mut(|o| o.zoom_with_keyboard = false);
        cc.egui_ctx.set_zoom_factor(config.ui_zoom);
        setup_fonts(&cc.egui_ctx);
        let palette = ThemePalette::for_preset(config.theme, config.accent);
        apply_palette(&cc.egui_ctx, &palette);

        #[cfg(debug_assertions)]
        let shot_runner = ShotRunner::from_env();
        let is_shot_mode = {
            #[cfg(debug_assertions)]
            {
                shot_runner.is_some()
            }
            #[cfg(not(debug_assertions))]
            {
                false
            }
        };

        let first_run_open = !config_existed && !is_shot_mode;

        let mut startup_migration_err: Option<String> = None;
        if !is_shot_mode && !config.legacy_github_token.trim().is_empty() {
            match migrate_legacy_token(&mut config.legacy_github_token) {
                Ok(true) => {
                    if config_existed {
                        let _ = config.save();
                    }
                }
                Ok(false) => {}
                Err(e) => {
                    startup_migration_err = Some(e);
                }
            }
        }
        let has_saved_github_token = if is_shot_mode {
            false
        } else {
            has_github_token()
        };

        let (mut index, index_recovered) = if first_run_open {
            match VaultIndex::open_in_memory_checked() {
                Ok(idx) => (idx, false),
                Err(_) => VaultIndex::open_or_recover(&config.vault_dir)?,
            }
        } else {
            let _ = ensure_starter_vault(&config.vault_dir, config.language);
            if !is_shot_mode {
                let _ = migrate_diary_hierarchy(&config.vault_dir, config.language);
            }
            let (mut idx, rec) = VaultIndex::open_or_recover(&config.vault_dir)?;
            let _ = idx.sync_from_disk(&config.vault_dir);
            (idx, rec)
        };
        let today = today_local();

        let last_sync_ts = index
            .get_meta("last_sync_time")
            .ok()
            .flatten()
            .and_then(|v| v.parse::<i64>().ok());
        let last_sync_commit = index.get_meta("last_sync_commit").ok().flatten();

        let watcher = VaultWatcher::spawn(config.vault_dir.clone(), cc.egui_ctx.clone());
        let mut sync_worker = SyncWorker::new();
        let mut update_worker = UpdateWorker::new();
        let tray = SystemTrayHandle::start(cc.egui_ctx.clone(), config.language);

        if config.auto_sync_on_start && config.is_github_configured(has_saved_github_token) {
            if let Ok(Some(token)) = load_github_token() {
                let base =
                    crate::sync::github::reconcile_sync_checkpoint(&config.vault_dir, &mut index);
                sync_worker.start_sync(
                    crate::sync::worker::SyncRequest {
                        vault_dir: config.vault_dir.clone(),
                        base_hashes: base,
                        repo: config.github_repo.clone(),
                        branch: config.github_branch.clone(),
                        token,
                        lang: config.language,
                    },
                    cc.egui_ctx.clone(),
                );
            }
        }

        if !is_shot_mode && config.auto_check_updates {
            update_worker.start_check(
                config.include_prerelease_updates,
                true,
                config.language,
                cc.egui_ctx.clone(),
            );
        }

        let vault_draft = config.vault_dir.to_string_lossy().to_string();
        let cover_cache = CoverCache::new(config.vault_dir.clone());
        let spellchecker = crate::spellcheck::SpellChecker::new(&config.vault_dir);
        let (tmdb_tx, tmdb_rx) = mpsc::channel::<TmdbEvent>();
        let applied_custom_titlebar = config.custom_titlebar;
        let vault_ui_state = crate::config::VaultUiState::load(&config.vault_dir);
        let restored_table_status = vault_ui_state
            .table
            .status_filter
            .as_deref()
            .and_then(|raw| {
                NoteStatus::ALL
                    .iter()
                    .copied()
                    .find(|st| st.as_yaml_str() == raw)
            });

        let mut app = Self {
            config,
            palette_from: palette,
            palette_target: palette,
            palette,
            palette_anim_at: None,
            index,
            watcher,
            sync_worker,
            notes: Vec::new(),
            collections: Vec::new(),
            vault_tasks: Vec::new(),
            all_links: Vec::new(),
            tag_counts: Vec::new(),
            cached_link_count: 0,
            resolved_titles: HashSet::new(),
            vault_revision: 1,
            selected_path: None,
            current_doc: NoteDocument::parse("", ""),
            current_modified: 0,
            dirty: false,
            last_edit_at: None,
            active_collection: CollectionEditorState::default(),
            active_canvas: CanvasEditorState::default(),
            active_storyboard: StoryboardEditorState::default(),
            active_english: crate::ui::english::state::EnglishHubState::default(),
            create_modal: CreateModalState::default(),
            cached_custom_templates: None,
            image_cache: ImageTextureCache::default(),
            cover_cache,
            spellchecker,
            embedded_notes_cache: HashMap::new(),
            lightbox_image: None,
            embedded_boards: HashMap::new(),
            pending_image_pick: None,
            pending_export: None,
            last_local_save_at: None,
            last_cmd_modifier_at: None,
            v_key_pressed_unmodified: false,
            insert_key_pressed_unmodified: false,
            saw_text_paste_at: None,
            saw_press_paste_at: None,
            cached_headings: Vec::new(),
            cached_backlinks: Vec::new(),
            cached_outgoing: Vec::new(),
            graph_state: GraphState::default(),
            local_graph_data: LocalGraphData::default(),
            local_graph_depth: 1,
            view_mode: ViewMode::Editor,
            previous_view_mode: ViewMode::Editor,
            view_anim_at: None,
            note_anim_at: None,
            settings_tab_anim_at: None,
            editor_mode: EditorMode::Edit,
            active_tag_filters: vault_ui_state.sidebar.active_tags.clone(),
            tag_filter_mode: vault_ui_state.sidebar.tag_mode,
            sidebar_tag_query: String::new(),
            expanded_folders: HashSet::new(),
            pages_filter: vault_ui_state.sidebar.pages_filter,
            pages_sort: vault_ui_state.sidebar.pages_sort,
            pages_filter_open: false,
            sidebar_tree_tab: vault_ui_state.sidebar.tree_tab,
            new_tag_input: String::new(),
            adding_tag: false,
            table_ui: TableFilterUiState {
                filter_query: vault_ui_state.table.filter_query.clone(),
                status_filter: restored_table_status,
                sort: vault_ui_state.table.sort,
                ..Default::default()
            },
            board_ui: BoardQuickAddState {
                sort: vault_ui_state.board_sort,
                ..Default::default()
            },
            vault_ui_state,
            kb_nav: crate::ui::KeyboardNavState::default(),
            tasks_view_state: TasksViewState::default(),
            task_notifier: TaskNotificationTracker::default(),
            cmd_palette: CommandPaletteState::default(),
            settings_ui: SettingsUiState {
                tab: SettingsTab::General,
                recording_shortcut: None,
                vault_draft,
                has_saved_github_token,
                has_saved_tmdb_token: has_tmdb_token(),
                token_replace_mode: false,
                token_draft: Zeroizing::new(String::new()),
                tmdb_token_replace_mode: false,
                tmdb_token_draft: Zeroizing::new(String::new()),
                test_feedback: None,
                snippet_draft: SnippetDraftState::default(),
            },
            rename_target: None,
            rename_draft: String::new(),
            delete_target: None,
            first_run_open,
            first_run_seed_examples: true,
            vault_folders: Vec::new(),
            create_subfolder_parent: None,
            create_subfolder_draft: String::new(),
            toasts: Vec::new(),
            sync_ui: SyncRuntimeState {
                last_sync_ts,
                last_sync_commit,
                last_auto_sync_check: Instant::now(),
                sync_angle: 0.0,
                pending_sync_changes: 0,
            },
            fps_last_frame_at: None,
            fps_ema_ms: 0.0,
            fps_last_cpu_ms: 0.0,
            calendar_year: today.year,
            calendar_month: today.month,
            daily_dates: HashSet::new(),
            external_conflict_open_note: false,
            focus_title_next: false,
            focus_body_next: false,
            start_at_top_next: false,
            copied_code_hash: None,
            copied_code_at: None,
            responsive: ResponsiveDrawerState::default(),
            nav: NavHistoryState::default(),
            vault_map: VaultMapState::default(),
            asset_audit: Vec::new(),
            asset_audit_only_unused: false,
            update_worker,
            available_update: None,
            update_status_msg: None,
            scratchpad: ScratchpadState::default(),
            floating_note: Default::default(),
            tray,
            global_replace: GlobalReplaceState::default(),
            tag_rename: TagRenameState::default(),
            zen_mode: false,
            applied_custom_titlebar,
            split: split::SplitViewState::default(),
            history: history::HistoryState::default(),
            vault_crypto: vault_crypto::VaultCryptoState::default(),
            tmdb_tx,
            tmdb_rx,
            #[cfg(debug_assertions)]
            shot_runner,
        };

        app.reload_index_caches();
        if let Some(err) = startup_migration_err {
            app.push_toast(err, ToastKind::Error);
        }
        if index_recovered {
            let s = strings(app.config.language);
            app.push_toast(s.toast_index_recovered, ToastKind::Info);
        }
        match app.config.startup_mode {
            crate::config::StartupMode::EmptyScreen => {
                app.nav.recent_tabs.clear();
                app.seed_tab_mru(None);
                app.enter_empty_state();
            }
            crate::config::StartupMode::RestoreTabs => {
                let saved_keys = app.config.open_tab_keys.clone();
                for key in &saved_keys {
                    if let Some(tgt) = vault_ops::nav_target_from_key(key) {
                        let exists = match &tgt {
                            NavTarget::Note(p) => app.notes.iter().any(|n| n.path == *p),
                            NavTarget::Collection(p)
                            | NavTarget::Canvas(p)
                            | NavTarget::Storyboard(p) => {
                                app.collections.iter().any(|c| c.path == *p)
                            }
                            NavTarget::View(_) => false,
                        };
                        if exists && !app.nav.recent_tabs.contains(&tgt) {
                            app.nav.recent_tabs.push(tgt);
                        }
                    }
                }
                app.sync_pinned_tabs_into_recent();
                let active_tgt = app
                    .config
                    .last_active_tab_key
                    .as_deref()
                    .and_then(vault_ops::nav_target_from_key)
                    .filter(|t| app.nav.recent_tabs.contains(t))
                    .or_else(|| app.nav.recent_tabs.last().cloned());
                let active_for_seed = active_tgt.clone();
                app.seed_tab_mru(active_for_seed.as_ref());
                if let Some(tgt) = active_tgt {
                    app.navigate_to_target(tgt, false);
                } else {
                    let initial_path = app
                        .notes
                        .iter()
                        .find(|n| n.path.eq_ignore_ascii_case("welcome.md"))
                        .or_else(|| app.notes.first())
                        .map(|n| n.path.clone());
                    if let Some(first) = initial_path {
                        app.open_note(&first);
                    }
                }
            }
        }
        app.expanded_folders.clear();
        Ok(app)
    }

    fn push_toast(&mut self, msg: impl Into<String>, kind: ToastKind) {
        self.toasts.push(Toast::new(msg, kind));
    }

    pub(crate) fn reload_index_caches(&mut self) {
        self.reload_dirty_caches(DirtyCaches::ALL);
    }

    pub(crate) fn reload_dirty_caches(&mut self, dirty: DirtyCaches) {
        if dirty.contains(DirtyCaches::NOTES) {
            self.notes = self.index.list_notes().unwrap_or_default();
            self.resolved_titles.clear();
            self.daily_dates.clear();
            for n in &self.notes {
                self.resolved_titles.insert(n.title.to_lowercase());
                if let Some(no_ext) = n.path.strip_suffix(".md") {
                    self.resolved_titles.insert(no_ext.to_lowercase());
                }
                if let Some(stem) = std::path::Path::new(&n.path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                {
                    self.resolved_titles.insert(stem.to_lowercase());
                }
                if let Some(date) = parse_daily_note_path(&n.path) {
                    self.daily_dates.insert(date);
                }
            }
        }
        if dirty.contains(DirtyCaches::COLLECTIONS) {
            self.collections = self.index.list_collections().unwrap_or_default();
        }
        if dirty.contains(DirtyCaches::TASKS) {
            self.vault_tasks = self.index.list_tasks().unwrap_or_default();
        }
        if dirty.contains(DirtyCaches::FOLDERS) {
            self.vault_folders = if self.first_run_open {
                Vec::new()
            } else {
                list_vault_folders(&self.config.vault_dir)
            };
        }
        if dirty.contains(DirtyCaches::LINKS) {
            self.all_links = self.index.list_all_links().unwrap_or_default();
            self.cached_link_count = self.index.total_links_count();
        }
        if dirty.contains(DirtyCaches::TAGS) {
            self.tag_counts = self.index.tag_counts().unwrap_or_default();
        }
        if dirty.contains(DirtyCaches::SYNC) {
            self.sync_ui.pending_sync_changes = if self
                .config
                .is_github_configured(self.settings_ui.has_saved_github_token)
            {
                self.index.count_unsynced_changes()
            } else {
                0
            };
        }
        if dirty == DirtyCaches::ALL
            || (self.cmd_palette.open
                && (dirty.contains(DirtyCaches::NOTES) || dirty.contains(DirtyCaches::COLLECTIONS)))
        {
            self.refresh_palette_hits();
        }
        if dirty != DirtyCaches::SYNC {
            self.vault_revision = self.vault_revision.wrapping_add(1).max(1);
            self.cached_custom_templates = None;
        }
    }

    fn vault_counts(&self) -> VaultCounts {
        let mut counts = VaultCounts {
            notes: self.notes.len(),
            tags: self.tag_counts.len(),
            links: self.cached_link_count,
            ..Default::default()
        };
        for c in &self.collections {
            match c.kind {
                VaultFileKind::Board => counts.boards += 1,
                VaultFileKind::Table => counts.tables += 1,
                VaultFileKind::Canvas => counts.canvases += 1,
                VaultFileKind::Storyboard => {}
                VaultFileKind::EnglishVocab
                | VaultFileKind::Asset
                | VaultFileKind::Markdown
                | VaultFileKind::EncryptedMarkdown => {}
            }
        }
        counts
    }

    pub(crate) fn set_target_palette(&mut self, ctx: &egui::Context, snap: bool) {
        let next = ThemePalette::for_preset(self.config.theme, self.config.accent);
        if snap {
            self.palette_from = next;
            self.palette_target = next;
            self.palette = next;
            self.palette_anim_at = None;
            apply_palette(ctx, &next);
        } else if self.palette_target.is_dark != next.is_dark
            || self.palette_target.bg_canvas != next.bg_canvas
            || self.palette_target.accent != next.accent
        {
            self.palette_from = self.palette;
            self.palette_target = next;
            self.palette_anim_at = Some(Instant::now());
        }
    }

    pub(super) fn should_auto_save_note(&self) -> bool {
        self.dirty && !self.external_conflict_open_note && self.config.auto_save_enabled
    }

    pub(super) fn flush_unsaved_documents(&mut self) {
        if self.dirty {
            self.save_current_note();
        }
        if self.active_collection.dirty {
            self.save_current_collection();
        }
        if self.active_canvas.dirty {
            self.save_current_canvas();
        }
        if self.active_storyboard.dirty {
            self.save_current_storyboard();
        }
        if self.active_english.dirty {
            self.save_current_english_vocab();
        }
        self.save_split_pane();
    }

    fn refresh_palette_hits(&mut self) {
        if crate::ui::command_palette::parse_palette_mode(&self.cmd_palette.query)
            != crate::ui::command_palette::PaletteMode::All
        {
            self.cmd_palette.hits.clear();
            return;
        }
        self.cmd_palette.hits = self
            .index
            .search(&self.cmd_palette.query)
            .unwrap_or_default();
    }
}

impl eframe::App for KronoApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let frame_start = Instant::now();
        if let Some(prev) = self.fps_last_frame_at {
            let dt_ms = prev.elapsed().as_secs_f32() * 1000.0;
            if dt_ms > 0.1 && dt_ms < 250.0 {
                self.fps_ema_ms = if self.fps_ema_ms <= 0.01 {
                    dt_ms
                } else {
                    self.fps_ema_ms * 0.9 + dt_ms * 0.1
                };
            }
        }
        self.fps_last_frame_at = Some(frame_start);

        let ctx = &ui.ctx().clone();
        self.poll_background_events(ctx);
        self.history.reset_for_path(self.selected_path.as_deref());
        self.poll_history_channels(ctx);
        self.tick_vault_autolock(ctx);
        self.poll_tray_commands(ctx);
        self.process_dropped_files(ctx);
        self.handle_shortcuts(ctx);

        #[cfg(debug_assertions)]
        self.drive_screenshots(ctx);

        if self.first_run_open {
            let palette = self.palette;
            let lang = self.config.language;
            crate::ui::titlebar::render_custom_titlebar(
                ui,
                &palette,
                lang,
                "",
                self.config.custom_titlebar,
            );
            let mut first_run_action = None;
            egui::CentralPanel::default()
                .frame(egui::Frame::NONE.fill(palette.bg_canvas))
                .show(ui, |ui| {
                    first_run_action = render_first_run_screen(
                        ui,
                        &palette,
                        lang,
                        &mut self.settings_ui.vault_draft,
                        &mut self.first_run_seed_examples,
                    );
                });
            render_toasts(ctx, &palette, &mut self.toasts);
            if let Some(act) = first_run_action {
                match act {
                    FirstRunAction::SetLang(next_lang) => {
                        self.config.language = next_lang;
                    }
                    FirstRunAction::StartWorkspace | FirstRunAction::StartAndConfigureSync => {
                        let target = self.settings_ui.vault_draft.trim().to_string();
                        if !target.is_empty() {
                            let target_path = std::path::PathBuf::from(&target);
                            let prep_res = if self.first_run_seed_examples {
                                ensure_starter_vault(&target_path, self.config.language)
                            } else {
                                std::fs::create_dir_all(&target_path).map_err(|e| e.to_string())
                            };
                            match prep_res {
                                Ok(()) => {
                                    self.first_run_open = false;
                                    self.switch_vault(&target);
                                    let _ = self.config.save();
                                    if act == FirstRunAction::StartAndConfigureSync {
                                        self.view_mode = ViewMode::Settings;
                                        self.settings_ui.tab = SettingsTab::GitHub;
                                    }
                                }
                                Err(err) => {
                                    self.push_toast(err, ToastKind::Error);
                                }
                            }
                        }
                    }
                }
            }
            return;
        }

        // Smooth 60fps cross-fade between themes and accent presets
        if let Some(at) = self.palette_anim_at {
            let raw = (at.elapsed().as_secs_f32() / 0.24).clamp(0.0, 1.0);
            let t = ease_in_out_cubic(raw);
            self.palette = ThemePalette::lerp(&self.palette_from, &self.palette_target, t);
            apply_palette(ctx, &self.palette);
            if raw >= 0.999 {
                self.palette = self.palette_target;
                apply_palette(ctx, &self.palette);
                self.palette_anim_at = None;
            } else {
                ctx.request_repaint();
            }
        }

        // Debounced auto-save (~1.4s after last keystroke)
        self.tick_task_notifications();
        if self.should_auto_save_note() {
            if let Some(t) = self.last_edit_at {
                if t.elapsed() >= Duration::from_millis(1400) {
                    self.save_current_note();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(350));
                }
            }
        }
        if self.active_collection.dirty
            && !self.active_collection.external_conflict
            && self.config.auto_save_enabled
        {
            if let Some(t) = self.active_collection.last_edit_at {
                if t.elapsed() >= Duration::from_millis(1200) {
                    self.save_current_collection();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(350));
                }
            }
        }
        if self.active_canvas.dirty
            && !self.active_canvas.external_conflict
            && self.config.auto_save_enabled
        {
            if let Some(t) = self.active_canvas.last_edit_at {
                if t.elapsed() >= Duration::from_millis(1200) {
                    self.save_current_canvas();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(350));
                }
            }
        }
        if self.active_storyboard.dirty
            && !self.active_storyboard.external_conflict
            && self.config.auto_save_enabled
        {
            if let Some(t) = self.active_storyboard.last_edit_at {
                if t.elapsed() >= Duration::from_millis(1200) {
                    self.save_current_storyboard();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(350));
                }
            }
        }
        if self.config.auto_save_enabled
            && self
                .split
                .right
                .as_ref()
                .is_some_and(|r| r.is_dirty() && !r.has_external_conflict())
        {
            if let Some(t) = self.split.right.as_ref().and_then(|r| r.last_edit_at()) {
                if t.elapsed() >= Duration::from_millis(1200) {
                    self.save_split_pane();
                } else {
                    ctx.request_repaint_after(Duration::from_millis(350));
                }
            }
        }

        // Optional background auto-sync
        #[cfg(debug_assertions)]
        let running_shots = self.shot_runner.is_some();
        #[cfg(not(debug_assertions))]
        let running_shots = false;

        if !running_shots
            && self.config.auto_sync_interval_mins > 0
            && !self.dirty
            && !self.active_collection.dirty
            && !self.active_canvas.dirty
            && !self.active_storyboard.dirty
            && !self.active_english.dirty
            && !self.split.right.as_ref().is_some_and(|r| r.is_dirty())
            && !self.sync_worker.is_busy()
            && self
                .config
                .is_github_configured(self.settings_ui.has_saved_github_token)
        {
            let interval_secs = u64::from(self.config.auto_sync_interval_mins) * 60;
            let due = match self.sync_ui.last_sync_ts {
                Some(ts) => (chrono::Utc::now().timestamp() - ts).max(0) as u64 >= interval_secs,
                None => self.sync_ui.last_auto_sync_check.elapsed().as_secs() >= interval_secs,
            };
            if due {
                self.sync_ui.last_auto_sync_check = Instant::now();
                self.trigger_sync(ctx);
            }
        }
        if !running_shots
            && self.config.auto_sync_after_save
            && !self.dirty
            && !self.active_collection.dirty
            && !self.active_canvas.dirty
            && !self.active_storyboard.dirty
            && !self.active_english.dirty
            && !self.split.right.as_ref().is_some_and(|r| r.is_dirty())
            && !self.sync_worker.is_busy()
            && self.sync_ui.pending_sync_changes > 0
            && self
                .config
                .is_github_configured(self.settings_ui.has_saved_github_token)
        {
            if let Some(saved_at) = self.last_local_save_at {
                if saved_at.elapsed() >= Duration::from_secs(15) {
                    self.last_local_save_at = None;
                    self.trigger_sync(ctx);
                } else {
                    ctx.request_repaint_after(Duration::from_secs(2));
                }
            }
        }

        if let Some(at) = self.copied_code_at {
            if at.elapsed() >= Duration::from_secs(2) {
                self.copied_code_hash = None;
                self.copied_code_at = None;
            }
        }

        if self.sync_worker.is_busy() {
            let dt = ctx.input(|i| i.stable_dt.min(0.1));
            self.sync_ui.sync_angle = (self.sync_ui.sync_angle + dt * 5.2) % std::f32::consts::TAU;
            ctx.request_repaint();
        } else {
            self.sync_ui.sync_angle = 0.0;
        }

        self.render_workspace_frame(ui);

        self.fps_last_cpu_ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        if self.config.show_fps_overlay {
            let fps = if self.fps_ema_ms > 0.01 {
                1000.0 / self.fps_ema_ms
            } else {
                0.0
            };
            let label = format!("{fps:.0} FPS · {:.1} ms", self.fps_last_cpu_ms);
            egui::Area::new(egui::Id::unique("krono_fps_overlay"))
                .order(egui::Order::Foreground)
                .interactable(false)
                .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-10.0, -8.0))
                .show(ctx, |ui| {
                    egui::Frame::NONE
                        .fill(crate::ui::motion::with_alpha(
                            self.palette.bg_elevated,
                            0.86,
                        ))
                        .stroke(egui::Stroke::new(1.0, self.palette.border_subtle))
                        .corner_radius(egui::CornerRadius::same(6))
                        .inner_margin(egui::Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(label)
                                    .font(crate::ui::theme::font_mono(11.0))
                                    .color(self.palette.text_secondary),
                            );
                        });
                });
        }

        if ctx.has_requested_repaint() {
            let target = match self.config.frame_rate_mode {
                crate::config::FrameRateMode::Hz144 => Some(Duration::from_micros(6_944)),
                crate::config::FrameRateMode::Hz240 => Some(Duration::from_micros(4_167)),
                _ => None,
            };
            if let Some(period) = target {
                let spin_margin = Duration::from_micros(1_500);
                loop {
                    let elapsed = frame_start.elapsed();
                    if elapsed >= period {
                        break;
                    }
                    let remaining = period - elapsed;
                    if remaining > spin_margin {
                        std::thread::sleep(remaining - spin_margin);
                    } else {
                        std::thread::yield_now();
                    }
                }
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.flush_unsaved_documents();
        self.persist_scratchpad_draft();
        #[cfg(debug_assertions)]
        if self.shot_runner.is_some() {
            return;
        }
        if !self.first_run_open {
            let _ = self.config.save();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DirtyCaches(u8);

impl DirtyCaches {
    pub const NOTES: Self = Self(1 << 0);
    pub const COLLECTIONS: Self = Self(1 << 1);
    pub const TASKS: Self = Self(1 << 2);
    pub const FOLDERS: Self = Self(1 << 3);
    pub const LINKS: Self = Self(1 << 4);
    pub const TAGS: Self = Self(1 << 5);
    pub const SYNC: Self = Self(1 << 6);
    pub const ALL: Self = Self(0b0111_1111);

    pub const NOTE_CONTENT_SAVE: Self =
        Self(Self::NOTES.0 | Self::TASKS.0 | Self::LINKS.0 | Self::TAGS.0 | Self::SYNC.0);
    pub const COLLECTION_SAVE: Self = Self(Self::COLLECTIONS.0 | Self::SYNC.0);
    pub const CANVAS_SAVE: Self = Self(Self::COLLECTIONS.0 | Self::LINKS.0 | Self::SYNC.0);
    pub const TASK_TOGGLE: Self = Self(Self::NOTES.0 | Self::TASKS.0 | Self::SYNC.0);

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dirty_caches_masks_exclude_disk_folder_scan_on_content_save() {
        assert!(DirtyCaches::NOTE_CONTENT_SAVE.contains(DirtyCaches::NOTES));
        assert!(DirtyCaches::NOTE_CONTENT_SAVE.contains(DirtyCaches::TASKS));
        assert!(DirtyCaches::NOTE_CONTENT_SAVE.contains(DirtyCaches::LINKS));
        assert!(!DirtyCaches::NOTE_CONTENT_SAVE.contains(DirtyCaches::FOLDERS));
        assert!(!DirtyCaches::NOTE_CONTENT_SAVE.contains(DirtyCaches::COLLECTIONS));
        assert!(!DirtyCaches::COLLECTION_SAVE.contains(DirtyCaches::FOLDERS));
        assert!(DirtyCaches::ALL.contains(DirtyCaches::FOLDERS));
    }

    fn test_vault_dir(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static SEQ: AtomicUsize = AtomicUsize::new(0);
        let n = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("krono_app_{tag}_{}_{}", std::process::id(), n));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    impl super::KronoApp {
        pub(crate) fn new_for_test(vault_dir: std::path::PathBuf) -> Self {
            let mut config = crate::config::AppConfig {
                vault_dir: vault_dir.clone(),
                ..Default::default()
            };
            config.language = crate::i18n::Lang::En;
            let palette = crate::ui::theme::ThemePalette::for_preset(config.theme, config.accent);
            let mut index = crate::storage::index::VaultIndex::open_for_vault(&vault_dir).unwrap();
            let _ = index.sync_from_disk(&vault_dir);
            let ctx = eframe::egui::Context::default();
            let watcher = crate::storage::watcher::VaultWatcher::spawn(vault_dir.clone(), ctx);
            let (tmdb_tx, tmdb_rx) = std::sync::mpsc::channel();
            let today = today_local();
            let mut app = Self {
                config,
                palette_from: palette,
                palette_target: palette,
                palette,
                palette_anim_at: None,
                index,
                watcher,
                sync_worker: SyncWorker::new(),
                notes: Vec::new(),
                collections: Vec::new(),
                vault_tasks: Vec::new(),
                all_links: Vec::new(),
                tag_counts: Vec::new(),
                cached_link_count: 0,
                resolved_titles: HashSet::new(),
                vault_revision: 1,
                selected_path: None,
                current_doc: NoteDocument::parse("", ""),
                current_modified: 0,
                dirty: false,
                last_edit_at: None,
                active_collection: CollectionEditorState::default(),
                active_canvas: CanvasEditorState::default(),
                active_storyboard: StoryboardEditorState::default(),
                active_english: crate::ui::english::state::EnglishHubState::default(),
                create_modal: CreateModalState::default(),
                cached_custom_templates: None,
                image_cache: ImageTextureCache::default(),
                cover_cache: CoverCache::new(vault_dir.clone()),
                spellchecker: crate::spellcheck::SpellChecker::new(&vault_dir),
                embedded_notes_cache: HashMap::new(),
                lightbox_image: None,
                embedded_boards: HashMap::new(),
                pending_image_pick: None,
                pending_export: None,
                last_local_save_at: None,
                last_cmd_modifier_at: None,
                v_key_pressed_unmodified: false,
                insert_key_pressed_unmodified: false,
                saw_text_paste_at: None,
                saw_press_paste_at: None,
                cached_headings: Vec::new(),
                cached_backlinks: Vec::new(),
                cached_outgoing: Vec::new(),
                graph_state: GraphState::default(),
                local_graph_data: LocalGraphData::default(),
                local_graph_depth: 1,
                view_mode: ViewMode::Editor,
                previous_view_mode: ViewMode::Editor,
                view_anim_at: None,
                note_anim_at: None,
                settings_tab_anim_at: None,
                editor_mode: EditorMode::Edit,
                active_tag_filters: Vec::new(),
                tag_filter_mode: crate::ui::TagFilterMode::Any,
                sidebar_tag_query: String::new(),
                vault_ui_state: crate::config::VaultUiState::default(),
                kb_nav: crate::ui::KeyboardNavState::default(),
                expanded_folders: HashSet::new(),
                pages_filter: PagesKindFilter::All,
                pages_sort: PagesSortOrder::ModifiedDesc,
                pages_filter_open: false,
                sidebar_tree_tab: crate::ui::SidebarTreeTab::Files,
                new_tag_input: String::new(),
                adding_tag: false,
                table_ui: TableFilterUiState::default(),
                board_ui: BoardQuickAddState::default(),
                tasks_view_state: TasksViewState::default(),
                task_notifier: TaskNotificationTracker::default(),
                cmd_palette: CommandPaletteState::default(),
                settings_ui: SettingsUiState {
                    tab: SettingsTab::General,
                    recording_shortcut: None,
                    vault_draft: vault_dir.to_string_lossy().to_string(),
                    has_saved_github_token: false,
                    has_saved_tmdb_token: false,
                    token_replace_mode: false,
                    token_draft: Zeroizing::new(String::new()),
                    tmdb_token_replace_mode: false,
                    tmdb_token_draft: Zeroizing::new(String::new()),
                    test_feedback: None,
                    snippet_draft: SnippetDraftState::default(),
                },
                rename_target: None,
                rename_draft: String::new(),
                delete_target: None,
                first_run_open: false,
                first_run_seed_examples: false,
                vault_folders: Vec::new(),
                create_subfolder_parent: None,
                create_subfolder_draft: String::new(),
                toasts: Vec::new(),
                sync_ui: SyncRuntimeState {
                    last_sync_ts: None,
                    last_sync_commit: None,
                    last_auto_sync_check: Instant::now(),
                    sync_angle: 0.0,
                    pending_sync_changes: 0,
                },
                fps_last_frame_at: None,
                fps_ema_ms: 0.0,
                fps_last_cpu_ms: 0.0,
                calendar_year: today.year,
                calendar_month: today.month,
                daily_dates: HashSet::new(),
                external_conflict_open_note: false,
                focus_title_next: false,
                focus_body_next: false,
                start_at_top_next: false,
                copied_code_hash: None,
                copied_code_at: None,
                responsive: ResponsiveDrawerState::default(),
                nav: NavHistoryState::default(),
                vault_map: VaultMapState::default(),
                asset_audit: Vec::new(),
                asset_audit_only_unused: false,
                update_worker: UpdateWorker::new(),
                available_update: None,
                update_status_msg: None,
                scratchpad: ScratchpadState::default(),
                floating_note: Default::default(),
                tray: crate::tray::SystemTrayHandle::noop(),
                global_replace: GlobalReplaceState::default(),
                tag_rename: TagRenameState::default(),
                zen_mode: false,
                applied_custom_titlebar: false,
                split: split::SplitViewState::default(),
                history: history::HistoryState::default(),
                vault_crypto: vault_crypto::VaultCryptoState::default(),
                tmdb_tx,
                tmdb_rx,
                #[cfg(debug_assertions)]
                shot_runner: None,
            };
            app.reload_index_caches();
            app
        }
    }

    #[test]
    fn external_conflict_blocks_note_autosave() {
        let dir = test_vault_dir("c07");
        let mut app = super::KronoApp::new_for_test(dir.clone());
        app.dirty = true;
        app.config.auto_save_enabled = true;
        app.external_conflict_open_note = true;
        assert!(!app.should_auto_save_note());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn encrypted_conflict_copy_stays_encrypted_and_out_of_fts() {
        let dir = test_vault_dir("c08");
        let mut app = super::KronoApp::new_for_test(dir.clone());
        let pw = "secret-pass-123";
        let doc = krono_core::note::NoteDocument::parse("initial body", "Secret");
        app.save_encrypted_note_doc("secret.md.enc", &doc, pw)
            .unwrap();
        app.vault_crypto.master_password = Some(zeroize::Zeroizing::new(pw.to_string()));
        app.selected_path = Some("secret.md.enc".to_string());
        app.current_doc =
            krono_core::note::NoteDocument::parse("TOP_SECRET_CONFLICT_BODY", "Secret");
        app.dirty = true;
        app.external_conflict_open_note = true;

        app.save_external_conflict_copy();

        let conflict_file = std::fs::read_dir(&dir)
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().to_string())
            .find(|n| n.starts_with("secret.conflict-") && n.ends_with(".md.enc"))
            .expect("conflict copy must use .conflict-<ts>.md.enc extension");
        let raw = std::fs::read_to_string(dir.join(&conflict_file)).unwrap();
        assert!(!raw.contains("TOP_SECRET_CONFLICT_BODY"));
        let _env: krono_core::crypto::EncryptedEnvelope = serde_json::from_str(&raw).unwrap();
        let plain = krono_core::crypto::decrypt_note_str(&raw, pw).unwrap();
        assert!(plain.contains("TOP_SECRET_CONFLICT_BODY"));
        assert!(app
            .index
            .search("TOP_SECRET_CONFLICT_BODY")
            .unwrap()
            .is_empty());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn close_tab_flushes_dirty_main_and_split_right() {
        let dir = test_vault_dir("c09a");
        std::fs::write(dir.join("a.md"), "---\ntitle: A\n---\n\nold A\n").unwrap();
        std::fs::write(dir.join("b.md"), "---\ntitle: B\n---\n\nold B\n").unwrap();
        let mut app = super::KronoApp::new_for_test(dir.clone());

        app.open_note("a.md");
        app.current_doc.body = "SAVED_MAIN_A".to_string();
        app.dirty = true;
        app.close_tab_and_update_view(&NavTarget::Note("a.md".into()));
        assert!(std::fs::read_to_string(dir.join("a.md"))
            .unwrap()
            .contains("SAVED_MAIN_A"));

        app.open_note("a.md");
        app.open_in_split(NavTarget::Note("b.md".into()));
        if let Some(crate::app::split::SplitContent::Note(ref mut sn)) = app.split.right {
            sn.doc.body = "SAVED_SPLIT_B".to_string();
            sn.dirty = true;
        }
        app.close_tab_and_update_view(&NavTarget::Note("b.md".into()));
        assert!(std::fs::read_to_string(dir.join("b.md"))
            .unwrap()
            .contains("SAVED_SPLIT_B"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn send_to_daily_preserves_unsaved_open_daily_buffer() {
        let dir = test_vault_dir("c09b");
        let today = today_local();
        let created = crate::storage::vault::create_daily_note_with_template(
            &dir,
            today,
            crate::i18n::Lang::En,
            None,
        )
        .unwrap();
        let day_path = created.day_path;
        let mut app = super::KronoApp::new_for_test(dir.clone());
        app.open_note(&day_path);
        app.current_doc.body.push_str("\nUNSAVED_USER_LINE\n");
        app.dirty = true;
        app.scratchpad.text = "SCRATCH_ENTRY".to_string();

        let ctx = eframe::egui::Context::default();
        app.handle_scratchpad_action(&ctx, crate::ui::scratchpad::ScratchpadAction::SendToDaily);

        let disk = std::fs::read_to_string(dir.join(&day_path)).unwrap();
        assert!(disk.contains("UNSAVED_USER_LINE"));
        assert!(disk.contains("SCRATCH_ENTRY"));
        assert!(app.current_doc.body.contains("UNSAVED_USER_LINE"));
        assert!(app.current_doc.body.contains("SCRATCH_ENTRY"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn crypto_modal_unlock_and_create_flush_dirty_note() {
        let dir = test_vault_dir("c09c");
        std::fs::write(dir.join("plain.md"), "---\ntitle: Plain\n---\n\nold\n").unwrap();
        let mut app = super::KronoApp::new_for_test(dir.clone());
        let pw = "pw-12345";
        let sec = krono_core::note::NoteDocument::parse("secret", "Sec");
        app.save_encrypted_note_doc("sec.md.enc", &sec, pw).unwrap();

        app.open_note("plain.md");
        app.current_doc.body = "DIRTY_BEFORE_UNLOCK".to_string();
        app.dirty = true;
        app.vault_crypto.modal = Some(crate::app::vault_crypto::CryptoModalKind::Unlock {
            target_path: "sec.md.enc".to_string(),
        });
        app.vault_crypto.password_draft = zeroize::Zeroizing::new(pw.to_string());
        app.submit_crypto_modal();
        assert!(std::fs::read_to_string(dir.join("plain.md"))
            .unwrap()
            .contains("DIRTY_BEFORE_UNLOCK"));

        app.open_note("plain.md");
        app.current_doc.body = "DIRTY_BEFORE_CREATE_ENC".to_string();
        app.dirty = true;
        app.vault_crypto.modal = Some(crate::app::vault_crypto::CryptoModalKind::CreateEncrypted);
        app.vault_crypto.title_draft = "NewEnc".to_string();
        app.submit_crypto_modal();
        assert!(std::fs::read_to_string(dir.join("plain.md"))
            .unwrap()
            .contains("DIRTY_BEFORE_CREATE_ENC"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn move_folder_remaps_open_tabs_split_and_wikilinks() {
        let dir = test_vault_dir("c10");
        std::fs::create_dir_all(dir.join("old")).unwrap();
        std::fs::create_dir_all(dir.join("dest")).unwrap();
        std::fs::write(dir.join("old/note.md"), "---\ntitle: Note\n---\n\nBody\n").unwrap();
        std::fs::write(
            dir.join("old/split_note.md"),
            "---\ntitle: Split\n---\n\nSplit\n",
        )
        .unwrap();
        std::fs::write(
            dir.join("ref.md"),
            "---\ntitle: Ref\n---\n\nSee [[old/note]].\n",
        )
        .unwrap();
        let mut app = super::KronoApp::new_for_test(dir.clone());
        app.open_note("old/note.md");
        app.open_in_split(NavTarget::Note("old/split_note.md".into()));
        app.config.pinned_tabs = vec!["note:old/note.md".to_string()];

        app.move_folder_to_folder("old", "dest");

        assert_eq!(app.selected_path.as_deref(), Some("dest/old/note.md"));
        assert!(app
            .nav
            .recent_tabs
            .contains(&NavTarget::Note("dest/old/note.md".into())));
        assert!(app
            .nav
            .tab_mru
            .merged_with(&app.nav.recent_tabs)
            .contains(&NavTarget::Note("dest/old/note.md".into())));
        assert_eq!(
            app.config.pinned_tabs,
            vec!["note:dest/old/note.md".to_string()]
        );
        match app.split.right.as_ref() {
            Some(crate::app::split::SplitContent::Note(sn)) => {
                assert_eq!(sn.path, "dest/old/split_note.md");
            }
            _ => panic!("unexpected split.right"),
        }
        let ref_disk = std::fs::read_to_string(dir.join("ref.md")).unwrap();
        assert!(ref_disk.contains("dest/old/note"), "got: {ref_disk}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bulk_replace_and_english_map_flush_unsaved_buffers() {
        let dir = test_vault_dir("h19c_n03");
        std::fs::write(dir.join("a.md"), "---\ntitle: A\n---\n\n# A\n").unwrap();
        std::fs::write(dir.join("b.md"), "---\ntitle: B\n---\n\nfoo\n").unwrap();
        std::fs::create_dir_all(dir.join("english")).unwrap();
        std::fs::write(dir.join("c1.canvas"), "{}").unwrap();
        std::fs::write(dir.join("english/map.canvas"), "{}").unwrap();

        let mut app = super::KronoApp::new_for_test(dir.clone());
        app.open_note("a.md");
        app.open_in_split(NavTarget::Note("b.md".into()));
        if let Some(crate::app::split::SplitContent::Note(ref mut sn)) = app.split.right {
            sn.doc.body = "UNSAVED_SPLIT foo".to_string();
            sn.dirty = true;
        }
        app.global_replace.find = "foo".to_string();
        app.global_replace.replace = "bar".to_string();
        app.scan_global_replace();
        app.apply_global_replace();
        let b_disk = std::fs::read_to_string(dir.join("b.md")).unwrap();
        assert!(b_disk.contains("UNSAVED_SPLIT bar"), "got: {b_disk}");

        app.active_canvas.path = Some("c1.canvas".to_string());
        app.active_canvas.dirty = true;
        let node = krono_core::canvas::CanvasNode {
            id: "n1".to_string(),
            text: Some("UNSAVED_CANVAS_NODE".to_string()),
            ..Default::default()
        };
        app.active_canvas.doc.nodes.push(node);

        app.load_english_map_canvas("english/map.canvas");
        let c1_disk = std::fs::read_to_string(dir.join("c1.canvas")).unwrap();
        assert!(c1_disk.contains("UNSAVED_CANVAS_NODE"), "got: {c1_disk}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
