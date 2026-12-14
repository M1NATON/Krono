use crate::config::AppConfig;
use crate::i18n::strings;
use crate::notifications::TaskNotificationTracker;
#[cfg(debug_assertions)]
use crate::shot_runner::ShotRunner;
use crate::storage::cover_cache::CoverCache;
use crate::storage::index::{SearchHit, VaultIndex};
use crate::storage::vault::{
    ensure_starter_vault, list_vault_folders, migrate_diary_hierarchy, read_disk_file_state,
    AssetAuditEntry, DiskFileState,
};
use crate::storage::watcher::VaultWatcher;
use crate::sync::github::{canonical_sync_target_repo, CheckpointReconcileOutcome};
use crate::sync::secrets::{
    has_github_token, has_tmdb_token, load_github_token, migrate_legacy_token,
};
use crate::sync::tmdb::TmdbEvent;
use crate::sync::updater::{AvailableUpdate, UpdateWorker};
use crate::sync::worker::{SyncOrigin, SyncWorker};
use crate::tray::SystemTrayHandle;
use crate::ui::canvas_view::CanvasEditorState;
use crate::ui::collection_view::CollectionEditorState;
use crate::ui::components::{render_toasts, Toast, ToastKind};
use crate::ui::dialogs::{render_first_run_screen, FirstRunAction};
use crate::ui::graph_view::GraphState;
use crate::ui::image_cache::ImageTextureCache;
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
use crate::ui::SettingsTab;
use crate::ui::TableColumnWidths;
use crate::ui::TableSort;
use crate::ui::VaultCounts;
use crate::ui::ViewMode;
use chrono::Datelike;
use eframe::egui;
use krono_core::daily::{parse_daily_note_path, SimpleDate};
use krono_core::note::NoteStatus;
use krono_core::path::VaultFileKind;
use std::collections::HashMap;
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
mod index_refresh;
pub(crate) mod mru;
mod notes;
mod shortcuts;
mod split;
mod state;
mod storyboard;
mod sync;
mod tasks;
pub(crate) mod vault_crypto;
mod vault_ops;

pub(crate) use state::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum FlushFailureReason {
    Conflict,
    LockedVault,
    DiskReadError(String),
    WriteError(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct FlushFailure {
    pub(crate) path: String,
    pub(crate) reason: FlushFailureReason,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[must_use]
pub(crate) struct FlushOutcome {
    pub(crate) saved: usize,
    pub(crate) failures: Vec<FlushFailure>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BaselineSha<'a> {
    Known(&'a str),
    Unknown,
}

impl FlushOutcome {
    pub(crate) fn is_ok(&self) -> bool {
        self.failures.is_empty()
    }
}

pub(crate) fn compute_debounce_remaining(elapsed: Duration, delay: Duration) -> Option<Duration> {
    if elapsed >= delay {
        None
    } else {
        Some((delay - elapsed).max(Duration::from_millis(16)))
    }
}

pub(crate) fn min_some_duration(a: Option<Duration>, b: Option<Duration>) -> Option<Duration> {
    match (a, b) {
        (Some(x), Some(y)) => Some(x.min(y)),
        (Some(x), None) | (None, Some(x)) => Some(x),
        (None, None) => None,
    }
}

pub(crate) fn compute_frame_pace_sleep(
    mode: crate::config::FrameRateMode,
    frame_elapsed: Duration,
) -> Option<Duration> {
    let period = match mode {
        crate::config::FrameRateMode::Hz144 => Duration::from_micros(6_944),
        crate::config::FrameRateMode::Hz240 => Duration::from_micros(4_167),
        crate::config::FrameRateMode::AutoVsync | crate::config::FrameRateMode::Uncapped => {
            return None
        }
    };
    let remaining = period.checked_sub(frame_elapsed)?;
    (remaining >= Duration::from_micros(500)).then_some(remaining)
}

pub(crate) fn check_safe_to_overwrite(
    disk_state: Result<DiskFileState, String>,
    baseline: BaselineSha<'_>,
    shown_conflict_sha: Option<&Option<String>>,
    force_overwrite_shown: bool,
) -> Result<(), (FlushFailureReason, Option<Option<String>>)> {
    let state = disk_state.map_err(|e| (FlushFailureReason::DiskReadError(e), None))?;
    match state {
        DiskFileState::Present { blob_sha, .. } => {
            if force_overwrite_shown {
                if shown_conflict_sha == Some(&Some(blob_sha.clone())) {
                    Ok(())
                } else {
                    Err((FlushFailureReason::Conflict, Some(Some(blob_sha))))
                }
            } else {
                match baseline {
                    BaselineSha::Known(base) if base == blob_sha => Ok(()),
                    BaselineSha::Known(_) | BaselineSha::Unknown => {
                        Err((FlushFailureReason::Conflict, Some(Some(blob_sha))))
                    }
                }
            }
        }
        DiskFileState::Missing => {
            if force_overwrite_shown {
                if shown_conflict_sha == Some(&None) {
                    Ok(())
                } else {
                    Err((FlushFailureReason::Conflict, Some(None)))
                }
            } else {
                Err((FlushFailureReason::Conflict, Some(None)))
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum ImagePickTarget {
    Editor {
        pane: crate::ui::actions::ActionPane,
        path: String,
    },
    Canvas {
        path: String,
    },
}

/// Editor caret/selection captured before the command palette opens.
#[derive(Clone)]
pub(super) struct PaletteRestore {
    pub pane: crate::ui::actions::ActionPane,
    pub path: String,
    pub focused_id: egui::Id,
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

#[derive(Clone, Debug)]
pub(crate) struct PendingLocalSyncCommit {
    pub(crate) repo: String,
    pub(crate) branch: String,
    pub(crate) base_hashes: HashMap<String, String>,
    pub(crate) head_sha: String,
    pub(crate) synced_at: i64,
}

pub(crate) struct SyncRuntimeState {
    pub(crate) last_sync_ts: Option<i64>,
    pub(crate) last_sync_commit: Option<String>,
    pub(crate) last_auto_sync_check: Instant,
    pub(crate) next_sync_attempt_at: Option<Instant>,
    pub(crate) consecutive_sync_failures: u32,
    pub(crate) last_bg_sync_error: Option<String>,
    pub(crate) last_sync_attempt_at: Option<Instant>,
    vault_epoch: u64,
    last_save_at_sync_start: Option<Instant>,
    pub(crate) sync_angle: f32,
    pub(crate) pending_sync_changes: usize,
    pub(crate) pending_local_sync_reconcile: bool,
    pub(crate) pending_local_sync_commits: HashMap<(String, String), PendingLocalSyncCommit>,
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
    pub(crate) palette: ThemePalette,
    index: VaultIndex,
    watcher: VaultWatcher,
    sync_worker: SyncWorker,
    pub(crate) index_refresh_worker: index_refresh::IndexRefreshWorker,

    pub(crate) vault: VaultCaches,
    pub(crate) note: ActiveNoteState,
    pub(crate) sidebar: SidebarFilterState,
    pub(crate) modals: ModalDialogsState,
    pub(crate) input: InputTelemetryState,

    pub(crate) active_collection: CollectionEditorState,
    pub(crate) active_canvas: CanvasEditorState,
    pub(crate) active_storyboard: StoryboardEditorState,
    pub(crate) active_english: crate::ui::english::state::EnglishHubState,
    pub(crate) image_cache: ImageTextureCache,
    pub(crate) cover_cache: CoverCache,
    pub(crate) spellchecker: crate::spellcheck::SpellChecker,
    pending_image_pick: Option<(ImagePickTarget, u64, mpsc::Receiver<Option<PathBuf>>)>,
    pending_export: Option<mpsc::Receiver<Result<String, String>>>,

    pub(crate) graph_state: GraphState,

    pub(crate) view_mode: ViewMode,
    previous_view_mode: ViewMode,
    pub(crate) editor_mode: EditorMode,
    pub(crate) vault_ui_state: crate::config::VaultUiState,

    // Sidebar / Editor / Table / Board transient UI states
    table_ui: TableFilterUiState,
    board_ui: BoardQuickAddState,
    pub(crate) tasks_view_state: TasksViewState,
    task_notifier: TaskNotificationTracker,

    // Command palette
    pub(crate) cmd_palette: CommandPaletteState,

    // Settings & Dialogs & Toasts
    pub(crate) settings_ui: SettingsUiState,

    // Sync & Clipboard indicators
    pub(crate) sync_ui: SyncRuntimeState,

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
        let palette = ThemePalette::for_preset_styled(
            config.theme,
            config.accent,
            config.effective_surface_style(),
        );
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

        let mut warm_startup_reconcile = false;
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
            let is_warm_cache =
                !rec && !is_shot_mode && idx.list_notes().is_ok_and(|notes| !notes.is_empty());
            if is_warm_cache {
                warm_startup_reconcile = true;
            } else {
                let _ = idx.sync_from_disk(&config.vault_dir);
            }
            (idx, rec)
        };
        let today = today_local();

        let github_configured = config.is_github_configured(has_saved_github_token);
        let mut recovered_metadata = (None, None);
        let mut pending_local_sync_reconcile = false;
        if github_configured {
            match crate::sync::github::try_reconcile_pending_checkpoint_for_target(
                &config.vault_dir,
                &mut index,
                &config.github_repo,
                &config.github_branch,
            ) {
                Ok(CheckpointReconcileOutcome::Applied {
                    synced_at,
                    head_sha,
                    ..
                }) => recovered_metadata = (synced_at, head_sha),
                Ok(
                    CheckpointReconcileOutcome::Missing
                    | CheckpointReconcileOutcome::TargetMismatch,
                ) => {}
                Err(err) => {
                    eprintln!("startup local sync checkpoint reconciliation failed: {err}");
                    pending_local_sync_reconcile = true;
                }
            }
        }

        let watcher = VaultWatcher::spawn(config.vault_dir.clone(), cc.egui_ctx.clone());
        let mut index_refresh_worker = index_refresh::IndexRefreshWorker::new(cc.egui_ctx.clone());
        if warm_startup_reconcile {
            match index.snapshot_index_fingerprints() {
                Ok(existing) => {
                    index_refresh_worker.schedule(index_refresh::IndexRefreshJob {
                        job_id: 0,
                        vault_epoch: watcher.vault_epoch(),
                        base_mutation_seq: index.mutation_seq(),
                        vault_dir: config.vault_dir.clone(),
                        existing,
                        hinted_paths: Vec::new(),
                        force_full_hash_check: false,
                        reload_active_docs: true,
                        from_github_sync: false,
                    });
                }
                Err(_) => {
                    let _ = index.sync_from_disk(&config.vault_dir);
                }
            }
        }
        let mut sync_worker = SyncWorker::new();
        let mut update_worker = UpdateWorker::new();
        let tray = SystemTrayHandle::start(cc.egui_ctx.clone(), config.language);

        if config.auto_sync_on_start && github_configured && !pending_local_sync_reconcile {
            match crate::sync::github::reconcile_sync_checkpoint_for_target(
                &config.vault_dir,
                &mut index,
                &config.github_repo,
                &config.github_branch,
            ) {
                Ok(reconciled) => {
                    if let Ok(Some(token)) = load_github_token() {
                        sync_worker.start_sync(
                            crate::sync::worker::SyncRequest {
                                vault_dir: config.vault_dir.clone(),
                                base_hashes: reconciled.base_hashes,
                                repo: config.github_repo.clone(),
                                branch: config.github_branch.clone(),
                                token,
                                lang: config.language,
                                vault_epoch: watcher.vault_epoch(),
                                origin: SyncOrigin::Auto,
                                save_revision: 0,
                            },
                            cc.egui_ctx.clone(),
                        );
                    }
                }
                Err(err) => eprintln!("startup sync aborted: {err}"),
            }
        }
        let last_sync_ts = recovered_metadata.0.or_else(|| {
            index
                .get_meta("last_sync_time")
                .ok()
                .flatten()?
                .parse()
                .ok()
        });
        let last_sync_commit = recovered_metadata
            .1
            .or_else(|| index.get_meta("last_sync_commit").ok().flatten());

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
            palette,
            index,
            watcher,
            sync_worker,
            index_refresh_worker,
            vault: VaultCaches::default(),
            note: ActiveNoteState::default(),
            sidebar: SidebarFilterState {
                active_tag_filters: vault_ui_state.sidebar.active_tags.clone(),
                tag_filter_mode: vault_ui_state.sidebar.tag_mode,
                pages_filter: vault_ui_state.sidebar.pages_filter,
                pages_sort: vault_ui_state.sidebar.pages_sort,
                sidebar_tree_tab: vault_ui_state.sidebar.tree_tab,
                calendar_year: today.year,
                calendar_month: today.month,
                ..Default::default()
            },
            modals: ModalDialogsState {
                first_run_open,
                first_run_seed_examples: true,
                ..Default::default()
            },
            input: InputTelemetryState::for_palette(palette),
            active_collection: CollectionEditorState::default(),
            active_canvas: CanvasEditorState::default(),
            active_storyboard: StoryboardEditorState::default(),
            active_english: crate::ui::english::state::EnglishHubState::default(),
            image_cache: ImageTextureCache::default(),
            cover_cache,
            spellchecker,
            pending_image_pick: None,
            pending_export: None,
            graph_state: GraphState::default(),
            view_mode: ViewMode::Editor,
            previous_view_mode: ViewMode::Editor,
            editor_mode: EditorMode::Edit,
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
            sync_ui: SyncRuntimeState {
                last_sync_ts,
                last_sync_commit,
                last_auto_sync_check: Instant::now(),
                next_sync_attempt_at: None,
                consecutive_sync_failures: 0,
                last_bg_sync_error: None,
                last_sync_attempt_at: None,
                vault_epoch: 1,
                last_save_at_sync_start: None,
                sync_angle: 0.0,
                pending_sync_changes: 0,
                pending_local_sync_reconcile,
                pending_local_sync_commits: HashMap::new(),
            },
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
                            NavTarget::Note(p) => app.vault.notes.iter().any(|n| n.path == *p),
                            NavTarget::Collection(p)
                            | NavTarget::Canvas(p)
                            | NavTarget::Storyboard(p) => {
                                app.vault.collections.iter().any(|c| c.path == *p)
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
                        .vault
                        .notes
                        .iter()
                        .find(|n| n.path.eq_ignore_ascii_case("welcome.md"))
                        .or_else(|| app.vault.notes.first())
                        .map(|n| n.path.clone());
                    if let Some(first) = initial_path {
                        app.open_note(&first);
                    }
                }
            }
        }
        app.sidebar.expanded_folders.clear();
        Ok(app)
    }

    fn push_toast(&mut self, msg: impl Into<String>, kind: ToastKind) {
        Toast::enqueue(&mut self.modals.toasts, Toast::new(msg, kind));
    }

    pub(super) fn push_toast_with_key(
        &mut self,
        msg: impl Into<String>,
        kind: ToastKind,
        dedup_key: impl Into<String>,
        details: Option<String>,
    ) {
        let mut toast = Toast::new(msg, kind).with_dedup_key(dedup_key);
        if let Some(details) = details {
            toast = toast.with_details(details);
        }
        Toast::enqueue(&mut self.modals.toasts, toast);
    }

    pub(super) fn schedule_background_index_refresh(
        &mut self,
        _ctx: &egui::Context,
        hinted_paths: Vec<String>,
        force_full_hash_check: bool,
        reload_active_docs: bool,
        from_github_sync: bool,
    ) {
        let Ok(existing) = self.index.snapshot_index_fingerprints() else {
            return;
        };
        self.index_refresh_worker
            .schedule(index_refresh::IndexRefreshJob {
                job_id: 0,
                vault_epoch: self.watcher.vault_epoch(),
                base_mutation_seq: self.index.mutation_seq(),
                vault_dir: self.config.vault_dir.clone(),
                existing,
                hinted_paths,
                force_full_hash_check,
                reload_active_docs,
                from_github_sync,
            });
    }

    pub(super) fn schedule_index_recovery(&mut self, hinted_paths: Vec<String>) {
        let existing = self.index.snapshot_index_fingerprints().unwrap_or_default();
        self.index_refresh_worker
            .schedule(index_refresh::IndexRefreshJob {
                job_id: 0,
                vault_epoch: self.watcher.vault_epoch(),
                base_mutation_seq: self.index.mutation_seq(),
                vault_dir: self.config.vault_dir.clone(),
                existing,
                hinted_paths,
                force_full_hash_check: true,
                reload_active_docs: false,
                from_github_sync: false,
            });
    }

    fn refresh_sync_vault_epoch(&mut self) {
        let epoch = self.watcher.vault_epoch();
        if self.sync_ui.vault_epoch != epoch {
            self.sync_ui.vault_epoch = epoch;
            self.sync_ui.pending_local_sync_reconcile = false;
            self.sync_ui.pending_local_sync_commits.clear();
            self.sync_ui.last_auto_sync_check = Instant::now();
            self.sync_ui.last_sync_attempt_at = None;
            self.sync_ui.next_sync_attempt_at = None;
            self.sync_ui.consecutive_sync_failures = 0;
            if self
                .settings_ui
                .test_feedback
                .as_ref()
                .is_some_and(|(_, msg)| self.sync_ui.last_bg_sync_error.as_ref() == Some(msg))
            {
                self.settings_ui.test_feedback = None;
            }
            self.sync_ui.last_bg_sync_error = None;
            self.sync_ui.last_save_at_sync_start = None;
            self.input.clear_last_local_save();
            self.vault.open_doc_saved_shas.clear();
            self.vault.conflict_disk_shas.clear();
        }
    }

    pub(super) fn ensure_flushed_or_toast(&mut self) -> bool {
        let outcome = self.flush_unsaved_documents();
        if !outcome.is_ok() || self.active_storyboard.md_draft_dirty {
            let msg = strings(self.config.language).toast_action_blocked_unsaved;
            self.push_toast_with_key(msg, ToastKind::Error, "action_blocked_unsaved", None);
            return false;
        }
        true
    }

    pub(super) fn set_doc_baseline_sha(&mut self, rel_path: &str, blob_sha: String) {
        self.refresh_sync_vault_epoch();
        self.update_doc_baseline(rel_path, blob_sha);
    }

    // Multi-document operations also update any other editors they changed.
    fn update_doc_baseline(&mut self, rel_path: &str, blob_sha: String) {
        self.vault
            .open_doc_saved_shas
            .insert(rel_path.to_owned(), blob_sha);
        self.vault.conflict_disk_shas.remove(rel_path);
    }

    pub(super) fn verify_safe_to_overwrite(
        &mut self,
        rel_path: &str,
        force_overwrite_shown: bool,
    ) -> Result<(), FlushFailureReason> {
        let baseline = match self.vault.open_doc_saved_shas.get(rel_path) {
            Some(sha) => BaselineSha::Known(sha.as_str()),
            None => BaselineSha::Unknown,
        };
        let shown = self.vault.conflict_disk_shas.get(rel_path);
        match check_safe_to_overwrite(
            read_disk_file_state(&self.config.vault_dir, rel_path),
            baseline,
            shown,
            force_overwrite_shown,
        ) {
            Ok(()) => Ok(()),
            Err((reason, disk_sha)) => {
                if let Some(disk_sha) = disk_sha {
                    self.vault
                        .conflict_disk_shas
                        .insert(rel_path.to_owned(), disk_sha);
                }
                Err(reason)
            }
        }
    }

    pub(in crate::app) fn on_local_commit(&mut self, commit: LocalCommit<'_>) {
        self.refresh_sync_vault_epoch();
        if let Some((rel_path, blob_sha)) = commit.baseline {
            self.update_doc_baseline(rel_path, blob_sha);
        }
        self.input.save_revision += 1;
        self.input.record_local_save();
        if !commit.dirty_caches.is_empty() {
            self.reload_dirty_caches(commit.dirty_caches);
        }
    }

    // A secondary file was created even if saving the referencing editor failed.
    fn finish_creation_with_editor_save(&mut self, revision_before_save: u64) {
        if self.input.save_revision == revision_before_save {
            self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
        } else {
            self.reload_index_caches();
        }
    }

    pub(super) fn compute_sync_backoff_secs(consecutive_failures: u32, salt: u64) -> u64 {
        let step = consecutive_failures.saturating_sub(1).min(4) as usize;
        [30, 60, 120, 300, 600][step] + salt % 10
    }

    fn current_sync_target_key(&self) -> (String, String) {
        (
            canonical_sync_target_repo(&self.config.github_repo),
            self.config.github_branch.trim().to_owned(),
        )
    }

    pub(crate) fn has_pending_local_sync_reconcile(&self) -> bool {
        self.sync_ui.pending_local_sync_reconcile
            || self
                .sync_ui
                .pending_local_sync_commits
                .contains_key(&self.current_sync_target_key())
    }

    fn schedule_auto_sync(&mut self, ctx: &egui::Context) {
        if self.sync_worker.is_busy() {
            return;
        }
        let now = Instant::now();
        let max_periodic_sleep = Duration::from_secs(60);
        if self.has_pending_local_sync_reconcile() {
            if self.sync_ui.next_sync_attempt_at.is_none_or(|at| now >= at)
                && self.try_reconcile_pending_local_sync()
            {
                ctx.request_repaint();
            } else if let Some(at) = self.sync_ui.next_sync_attempt_at {
                ctx.request_repaint_after(
                    at.saturating_duration_since(now).min(max_periodic_sleep),
                );
            }
            return;
        }
        if self.note.dirty
            || self.active_collection.dirty
            || self.active_canvas.dirty
            || self.active_storyboard.dirty
            || self.active_english.dirty
            || self.split.right.as_ref().is_some_and(|r| r.is_dirty())
            || !self
                .config
                .is_github_configured(self.settings_ui.has_saved_github_token)
        {
            return;
        }
        if let Some(at) = self.sync_ui.next_sync_attempt_at.filter(|&at| now < at) {
            ctx.request_repaint_after(at.saturating_duration_since(now).min(max_periodic_sleep));
            return;
        }

        if self.config.auto_sync_interval_mins > 0 {
            let interval = Duration::from_secs(u64::from(self.config.auto_sync_interval_mins) * 60);
            let since_success = self.sync_ui.last_sync_ts.map_or_else(
                || now.duration_since(self.sync_ui.last_auto_sync_check),
                |ts| {
                    Duration::from_secs(
                        chrono::Utc::now().timestamp().saturating_sub(ts).max(0) as u64
                    )
                },
            );
            let since_attempt = self
                .sync_ui
                .last_sync_attempt_at
                .map_or(interval, |at| now.duration_since(at));
            let remaining = interval.saturating_sub(since_success.min(since_attempt));
            if remaining.is_zero() {
                self.trigger_sync_with_origin(ctx, SyncOrigin::Auto);
                return;
            }
            ctx.request_repaint_after(remaining.min(max_periodic_sleep));
        }
        if self.config.auto_sync_after_save && self.sync_ui.pending_sync_changes > 0 {
            if let Some(saved_at) = self.input.last_local_save_at() {
                let remaining =
                    Duration::from_secs(15).saturating_sub(now.duration_since(saved_at));
                if remaining.is_zero() {
                    self.trigger_sync_with_origin(ctx, SyncOrigin::Auto);
                } else {
                    ctx.request_repaint_after(remaining);
                }
            }
        }
    }

    pub(crate) fn reload_index_caches(&mut self) {
        self.refresh_sync_vault_epoch();
        self.reload_dirty_caches(DirtyCaches::ALL);
    }

    pub(crate) fn reload_dirty_caches(&mut self, dirty: DirtyCaches) {
        if dirty.contains(DirtyCaches::NOTES) {
            self.vault.notes = self.index.list_notes().unwrap_or_default();
            self.vault.resolved_titles.clear();
            self.vault.daily_dates.clear();
            for n in &self.vault.notes {
                self.vault.resolved_titles.insert(n.title.to_lowercase());
                if let Some(no_ext) = n.path.strip_suffix(".md") {
                    self.vault.resolved_titles.insert(no_ext.to_lowercase());
                }
                if let Some(stem) = std::path::Path::new(&n.path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                {
                    self.vault.resolved_titles.insert(stem.to_lowercase());
                }
                if let Some(date) = parse_daily_note_path(&n.path) {
                    self.vault.daily_dates.insert(date);
                }
            }
        }
        if dirty.contains(DirtyCaches::COLLECTIONS) {
            self.vault.collections = self.index.list_collections().unwrap_or_default();
        }
        if dirty.contains(DirtyCaches::TASKS) {
            self.vault.vault_tasks = self.index.list_tasks().unwrap_or_default();
        }
        if dirty.contains(DirtyCaches::FOLDERS) {
            self.vault.vault_folders = if self.modals.first_run_open {
                Vec::new()
            } else {
                list_vault_folders(&self.config.vault_dir)
            };
        }
        if dirty.contains(DirtyCaches::LINKS) {
            self.vault.all_links = self.index.list_all_links().unwrap_or_default();
            self.vault.cached_link_count = self.index.total_links_count();
        }
        if dirty.contains(DirtyCaches::TAGS) {
            self.vault.tag_counts = self.index.tag_counts().unwrap_or_default();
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
            self.vault.vault_revision = self.vault.vault_revision.wrapping_add(1).max(1);
            self.vault.cached_custom_templates = None;
        }
    }

    fn vault_counts(&self) -> VaultCounts {
        let mut counts = VaultCounts {
            notes: self.vault.notes.len(),
            tags: self.vault.tag_counts.len(),
            links: self.vault.cached_link_count,
            ..Default::default()
        };
        for c in &self.vault.collections {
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
        let next = ThemePalette::for_preset_styled(
            self.config.theme,
            self.config.accent,
            self.config.effective_surface_style(),
        );
        if snap {
            self.input.palette_from = next;
            self.input.palette_target = next;
            self.palette = next;
            self.input.palette_anim_at = None;
            apply_palette(ctx, &next);
        } else if self.input.palette_target.is_dark != next.is_dark
            || self.input.palette_target.bg_canvas != next.bg_canvas
            || self.input.palette_target.bg_card != next.bg_card
            || self.input.palette_target.border_hairline != next.border_hairline
            || self.input.palette_target.accent != next.accent
        {
            self.input.palette_from = self.palette;
            self.input.palette_target = next;
            self.input.palette_anim_at = Some(Instant::now());
        }
    }

    pub(super) fn should_auto_save_note(&self) -> bool {
        self.note.dirty && !self.note.external_conflict
    }

    pub(super) fn flush_unsaved_documents(&mut self) -> FlushOutcome {
        let mut outcome = FlushOutcome::default();
        if self.note.dirty || self.note.external_conflict {
            let path = self.note.selected_path.clone().unwrap_or_default();
            match self.save_current_note_guarded(false, false) {
                Ok(()) => outcome.saved += 1,
                Err(reason) => outcome.failures.push(FlushFailure { path, reason }),
            }
        }
        if self.active_collection.dirty || self.active_collection.external_conflict {
            let path = self.active_collection.path.clone().unwrap_or_default();
            match self.save_current_collection_guarded(false) {
                Ok(()) => outcome.saved += 1,
                Err(reason) => outcome.failures.push(FlushFailure { path, reason }),
            }
        }
        if self.active_canvas.dirty || self.active_canvas.external_conflict {
            let path = self.active_canvas.path.clone().unwrap_or_default();
            match self.save_current_canvas_guarded(false) {
                Ok(()) => outcome.saved += 1,
                Err(reason) => outcome.failures.push(FlushFailure { path, reason }),
            }
        }
        if self.active_storyboard.dirty || self.active_storyboard.external_conflict {
            let path = self.active_storyboard.path.clone().unwrap_or_default();
            match self.save_current_storyboard_guarded(false) {
                Ok(()) => outcome.saved += 1,
                Err(reason) => outcome.failures.push(FlushFailure { path, reason }),
            }
        }
        if self.active_english.dirty || self.active_english.external_conflict {
            let path = self.active_english.vocab_path.clone().unwrap_or_default();
            match self.save_current_english_vocab_guarded(false) {
                Ok(()) => outcome.saved += 1,
                Err(reason) => outcome.failures.push(FlushFailure { path, reason }),
            }
        }
        if self
            .split
            .right
            .as_ref()
            .is_some_and(|r| r.is_dirty() || r.has_external_conflict())
        {
            let path = self
                .split
                .right
                .as_ref()
                .and_then(|r| r.path())
                .unwrap_or_default()
                .to_owned();
            match self.save_split_pane_guarded(false) {
                Ok(()) => outcome.saved += 1,
                Err(reason) => outcome.failures.push(FlushFailure { path, reason }),
            }
        }
        outcome
    }

    pub(super) fn handle_window_lifecycle(
        &mut self,
        ctx: &egui::Context,
        focused: Option<bool>,
        close_requested: bool,
    ) {
        let lost_focus = self.input.last_window_focused == Some(true) && focused == Some(false);
        self.input.last_window_focused = focused;
        if lost_focus {
            let _ = self.flush_unsaved_documents();
        }
        if close_requested && !self.modals.force_close_confirmed {
            let outcome = self.flush_unsaved_documents();
            let active_dirty = self.note.dirty
                || self.note.external_conflict
                || self.active_collection.dirty
                || self.active_collection.external_conflict
                || self
                    .split
                    .right
                    .as_ref()
                    .is_some_and(|r| r.is_dirty() || r.has_external_conflict());
            if !outcome.is_ok() || active_dirty {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.modals.confirm_close_dirty = true;
                self.push_toast_with_key(
                    strings(self.config.language).toast_close_blocked_unsaved,
                    ToastKind::Error,
                    "close_blocked",
                    None,
                );
            } else {
                self.persist_scratchpad_draft();
                let _ = self.config.save();
            }
        }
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
        if let Some(prev) = self.input.fps_last_frame_at {
            let dt_ms = prev.elapsed().as_secs_f32() * 1000.0;
            if dt_ms > 0.1 && dt_ms < 250.0 {
                self.input.fps_ema_ms = if self.input.fps_ema_ms <= 0.01 {
                    dt_ms
                } else {
                    self.input.fps_ema_ms * 0.9 + dt_ms * 0.1
                };
            }
        }
        self.input.fps_last_frame_at = Some(frame_start);

        let ctx = &ui.ctx().clone();
        let (window_focused, close_requested) =
            ctx.input(|i| (i.viewport().focused, i.viewport().close_requested()));
        self.poll_background_events(ctx);
        self.handle_window_lifecycle(ctx, window_focused, close_requested);
        self.history
            .reset_for_path(self.note.selected_path.as_deref());
        self.poll_history_channels(ctx);
        self.tick_vault_autolock(ctx);
        self.poll_tray_commands(ctx);
        self.process_dropped_files(ctx);
        self.handle_shortcuts(ctx);

        #[cfg(debug_assertions)]
        self.drive_screenshots(ctx);

        if self.modals.first_run_open {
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
                        &mut self.modals.first_run_seed_examples,
                    );
                });
            render_toasts(ctx, &palette, self.config.language, &mut self.modals.toasts);
            if let Some(act) = first_run_action {
                match act {
                    FirstRunAction::SetLang(next_lang) => {
                        self.config.language = next_lang;
                    }
                    FirstRunAction::StartWorkspace | FirstRunAction::StartAndConfigureSync => {
                        let target = self.settings_ui.vault_draft.trim().to_string();
                        if !target.is_empty() {
                            let target_path = std::path::PathBuf::from(&target);
                            let prep_res = if self.modals.first_run_seed_examples {
                                ensure_starter_vault(&target_path, self.config.language)
                            } else {
                                std::fs::create_dir_all(&target_path).map_err(|e| e.to_string())
                            };
                            match prep_res {
                                Ok(()) => {
                                    self.modals.first_run_open = false;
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
        if let Some(at) = self.input.palette_anim_at {
            let raw = (at.elapsed().as_secs_f32() / 0.24).clamp(0.0, 1.0);
            let t = ease_in_out_cubic(raw);
            self.palette =
                ThemePalette::lerp(&self.input.palette_from, &self.input.palette_target, t);
            apply_palette(ctx, &self.palette);
            if raw >= 0.999 {
                self.palette = self.input.palette_target;
                apply_palette(ctx, &self.palette);
                self.input.palette_anim_at = None;
            } else {
                ctx.request_repaint();
            }
        }

        // Debounced auto-save (~1.4s after last keystroke)
        self.tick_task_notifications();
        let mut debounce_remaining = None;
        if self.should_auto_save_note() {
            if let Some(t) = self.note.last_edit_at {
                match compute_debounce_remaining(t.elapsed(), Duration::from_millis(1400)) {
                    None => self.save_current_note(),
                    rem => debounce_remaining = min_some_duration(debounce_remaining, rem),
                }
            }
        }
        if self.active_collection.dirty && !self.active_collection.external_conflict {
            if let Some(t) = self.active_collection.last_edit_at {
                match compute_debounce_remaining(t.elapsed(), Duration::from_millis(1200)) {
                    None => self.save_current_collection(),
                    rem => debounce_remaining = min_some_duration(debounce_remaining, rem),
                }
            }
        }
        if self.active_canvas.dirty && !self.active_canvas.external_conflict {
            if let Some(t) = self.active_canvas.last_edit_at {
                match compute_debounce_remaining(t.elapsed(), Duration::from_millis(1200)) {
                    None => self.save_current_canvas(),
                    rem => debounce_remaining = min_some_duration(debounce_remaining, rem),
                }
            }
        }
        if self.active_storyboard.dirty && !self.active_storyboard.external_conflict {
            if let Some(t) = self.active_storyboard.last_edit_at {
                match compute_debounce_remaining(t.elapsed(), Duration::from_millis(1200)) {
                    None => self.save_current_storyboard(),
                    rem => debounce_remaining = min_some_duration(debounce_remaining, rem),
                }
            }
        }
        if self
            .split
            .right
            .as_ref()
            .is_some_and(|r| r.is_dirty() && !r.has_external_conflict())
        {
            if let Some(t) = self.split.right.as_ref().and_then(|r| r.last_edit_at()) {
                match compute_debounce_remaining(t.elapsed(), Duration::from_millis(1200)) {
                    None => self.save_split_pane(),
                    rem => debounce_remaining = min_some_duration(debounce_remaining, rem),
                }
            }
        }
        if let Some(remaining) = debounce_remaining {
            ctx.request_repaint_after(remaining);
        }

        // Optional background auto-sync
        #[cfg(debug_assertions)]
        let running_shots = self.shot_runner.is_some();
        #[cfg(not(debug_assertions))]
        let running_shots = false;

        if !running_shots {
            self.schedule_auto_sync(ctx);
        }

        if let Some(at) = self.note.copied_code_at {
            let elapsed = at.elapsed();
            if elapsed >= Duration::from_secs(2) {
                self.note.copied_code_hash = None;
                self.note.copied_code_at = None;
            } else {
                ctx.request_repaint_after(Duration::from_secs(2).saturating_sub(elapsed));
            }
        }

        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        if self.sync_worker.is_busy() {
            if !minimized {
                let dt = ctx.input(|i| i.stable_dt.min(0.1));
                self.sync_ui.sync_angle =
                    (self.sync_ui.sync_angle + dt * 5.2) % std::f32::consts::TAU;
                ctx.request_repaint_after(Duration::from_millis(42));
            }
        } else {
            self.sync_ui.sync_angle = 0.0;
        }

        self.render_workspace_frame(ui);

        self.input.fps_last_cpu_ms = frame_start.elapsed().as_secs_f32() * 1000.0;
        if self.config.show_fps_overlay {
            let fps = if self.input.fps_ema_ms > 0.01 {
                1000.0 / self.input.fps_ema_ms
            } else {
                0.0
            };
            let label = format!("{fps:.0} FPS · {:.1} ms", self.input.fps_last_cpu_ms);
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
            if let Some(remaining) =
                compute_frame_pace_sleep(self.config.frame_rate_mode, frame_start.elapsed())
            {
                std::thread::sleep(remaining);
            }
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.flush_unsaved_documents();
        self.persist_scratchpad_draft();
        #[cfg(debug_assertions)]
        if self.shot_runner.is_some() {
            return;
        }
        if !self.modals.first_run_open {
            let _ = self.config.save();
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct DirtyCaches(u8);

/// Post-commit bookkeeping for any successful local write, rename, or delete on disk.
pub(in crate::app) struct LocalCommit<'a> {
    pub baseline: Option<(&'a str, String)>,
    pub dirty_caches: DirtyCaches,
}

impl<'a> LocalCommit<'a> {
    pub fn with_baseline(rel_path: &'a str, blob_sha: String, dirty_caches: DirtyCaches) -> Self {
        Self {
            dirty_caches,
            ..Self::baseline_only(rel_path, blob_sha)
        }
    }

    pub const fn caches(dirty_caches: DirtyCaches) -> Self {
        Self {
            baseline: None,
            dirty_caches,
        }
    }

    pub fn baseline_only(rel_path: &'a str, blob_sha: String) -> Self {
        Self {
            baseline: Some((rel_path, blob_sha)),
            dirty_caches: DirtyCaches::NONE,
        }
    }
}

impl DirtyCaches {
    pub const NONE: Self = Self(0);

    pub const fn is_empty(self) -> bool {
        self.0 == 0
    }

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
    fn compute_debounce_remaining_uses_exact_clamped_deadline() {
        let delay = Duration::from_millis(1200);
        assert_eq!(compute_debounce_remaining(delay, delay), None);
        assert_eq!(
            compute_debounce_remaining(delay + Duration::from_secs(1), delay),
            None
        );
        assert_eq!(
            compute_debounce_remaining(Duration::from_millis(900), delay),
            Some(Duration::from_millis(300))
        );
        assert_eq!(
            compute_debounce_remaining(Duration::from_millis(1199), delay),
            Some(Duration::from_millis(16))
        );
        assert_ne!(
            compute_debounce_remaining(Duration::from_millis(900), delay),
            Some(Duration::from_millis(350))
        );
    }

    #[test]
    fn min_some_duration_ignores_none_for_non_note_autosave() {
        let a = Duration::from_millis(300);
        let b = Duration::from_millis(120);
        assert_eq!(min_some_duration(None, Some(a)), Some(a));
        assert_eq!(min_some_duration(Some(a), None), Some(a));
        assert_eq!(min_some_duration(Some(a), Some(b)), Some(b));
        assert_eq!(min_some_duration(None, None), None);
    }

    #[test]
    fn compute_frame_pace_sleep_has_no_spin_wait() {
        assert_eq!(
            compute_frame_pace_sleep(crate::config::FrameRateMode::AutoVsync, Duration::ZERO),
            None
        );
        assert_eq!(
            compute_frame_pace_sleep(crate::config::FrameRateMode::Uncapped, Duration::ZERO),
            None
        );
        assert_eq!(
            compute_frame_pace_sleep(
                crate::config::FrameRateMode::Hz144,
                Duration::from_micros(6_944)
            ),
            None
        );
        assert_eq!(
            compute_frame_pace_sleep(
                crate::config::FrameRateMode::Hz240,
                Duration::from_micros(5_000)
            ),
            None
        );
        assert_eq!(
            compute_frame_pace_sleep(
                crate::config::FrameRateMode::Hz144,
                Duration::from_micros(5_944)
            ),
            Some(Duration::from_micros(1_000))
        );
        assert_eq!(
            compute_frame_pace_sleep(
                crate::config::FrameRateMode::Hz240,
                Duration::from_micros(3_667)
            ),
            Some(Duration::from_micros(500))
        );
        assert_eq!(
            compute_frame_pace_sleep(
                crate::config::FrameRateMode::Hz240,
                Duration::from_micros(3_668)
            ),
            None
        );
    }

    #[test]
    fn safe_overwrite_guard_checks_baseline_and_banner_version() {
        let present = |sha: &str| DiskFileState::Present {
            modified: 1,
            size: 1,
            blob_sha: sha.into(),
        };
        assert!(
            check_safe_to_overwrite(Ok(present("a")), BaselineSha::Known("a"), None, false).is_ok()
        );
        assert!(
            matches!(check_safe_to_overwrite(Ok(present("b")), BaselineSha::Known("a"), None, false), Err((FlushFailureReason::Conflict, Some(Some(sha)))) if sha == "b")
        );
        let shown = Some("b".into());
        assert!(check_safe_to_overwrite(
            Ok(present("b")),
            BaselineSha::Known("a"),
            Some(&shown),
            true
        )
        .is_ok());
        assert!(
            matches!(check_safe_to_overwrite(Ok(present("c")), BaselineSha::Known("a"), Some(&shown), true), Err((FlushFailureReason::Conflict, Some(Some(sha)))) if sha == "c")
        );
        assert!(matches!(
            check_safe_to_overwrite(
                Ok(DiskFileState::Missing),
                BaselineSha::Known("a"),
                None,
                false
            ),
            Err((FlushFailureReason::Conflict, Some(None)))
        ));
        assert!(
            matches!(check_safe_to_overwrite(Err("temporary".into()), BaselineSha::Unknown, None, true), Err((FlushFailureReason::DiskReadError(e), None)) if e == "temporary")
        );
    }

    #[test]
    fn sync_backoff_grows_to_ten_minutes_plus_jitter() {
        for salt in 0..20 {
            let delays = (1..=7)
                .map(|failures| super::KronoApp::compute_sync_backoff_secs(failures, salt))
                .collect::<Vec<_>>();
            assert_eq!(
                delays,
                [30, 60, 120, 300, 600, 600, 600].map(|base| base + salt % 10)
            );
        }
        assert_eq!(super::KronoApp::compute_sync_backoff_secs(0, 0), 30);
    }

    #[test]
    fn autolock_decision_expires_before_activity_reset() {
        assert_eq!(
            vault_crypto::evaluate_autolock(true, 1, Duration::from_secs(60)),
            vault_crypto::AutolockDecision::LockNow
        );
        assert_eq!(
            vault_crypto::evaluate_autolock(true, 1, Duration::from_secs(30)),
            vault_crypto::AutolockDecision::Wait(Duration::from_secs(30))
        );
        assert_eq!(
            vault_crypto::evaluate_autolock(true, 0, Duration::from_secs(60)),
            vault_crypto::AutolockDecision::Disabled
        );
        assert_eq!(
            vault_crypto::evaluate_autolock(false, 1, Duration::from_secs(60)),
            vault_crypto::AutolockDecision::Disabled
        );
    }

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
            let palette = crate::ui::theme::ThemePalette::for_preset_styled(
                config.theme,
                config.accent,
                config.effective_surface_style(),
            );
            let mut index = crate::storage::index::VaultIndex::open_for_vault(&vault_dir).unwrap();
            let _ = index.sync_from_disk(&vault_dir);
            let ctx = eframe::egui::Context::default();
            let watcher =
                crate::storage::watcher::VaultWatcher::spawn(vault_dir.clone(), ctx.clone());
            let (tmdb_tx, tmdb_rx) = std::sync::mpsc::channel();
            let today = today_local();
            let mut app = Self {
                config,
                palette,
                index,
                watcher,
                sync_worker: SyncWorker::new(),
                index_refresh_worker: index_refresh::IndexRefreshWorker::new(ctx.clone()),
                vault: VaultCaches::default(),
                note: ActiveNoteState::default(),
                sidebar: SidebarFilterState {
                    calendar_year: today.year,
                    calendar_month: today.month,
                    ..Default::default()
                },
                modals: ModalDialogsState::default(),
                input: InputTelemetryState::for_palette(palette),
                active_collection: CollectionEditorState::default(),
                active_canvas: CanvasEditorState::default(),
                active_storyboard: StoryboardEditorState::default(),
                active_english: crate::ui::english::state::EnglishHubState::default(),
                image_cache: ImageTextureCache::default(),
                cover_cache: CoverCache::new(vault_dir.clone()),
                spellchecker: crate::spellcheck::SpellChecker::new(&vault_dir),
                pending_image_pick: None,
                pending_export: None,
                graph_state: GraphState::default(),
                view_mode: ViewMode::Editor,
                previous_view_mode: ViewMode::Editor,
                editor_mode: EditorMode::Edit,
                vault_ui_state: crate::config::VaultUiState::default(),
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
                sync_ui: SyncRuntimeState {
                    last_sync_ts: None,
                    last_sync_commit: None,
                    last_auto_sync_check: Instant::now(),
                    next_sync_attempt_at: None,
                    consecutive_sync_failures: 0,
                    last_bg_sync_error: None,
                    last_sync_attempt_at: None,
                    vault_epoch: 1,
                    last_save_at_sync_start: None,
                    sync_angle: 0.0,
                    pending_sync_changes: 0,
                    pending_local_sync_reconcile: false,
                    pending_local_sync_commits: HashMap::new(),
                },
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
        app.note.dirty = true;
        app.note.external_conflict = true;
        assert!(!app.should_auto_save_note());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn autosave_runs_even_when_legacy_config_has_auto_save_disabled() {
        let cfg: crate::config::AppConfig =
            serde_json::from_str(r#"{"auto_save_enabled": false}"#).unwrap();
        assert!(!cfg.auto_save_enabled);

        let dir = test_vault_dir("seamless_legacy_cfg");
        let mut app = super::KronoApp::new_for_test(dir.clone());
        app.config = cfg;
        app.note.dirty = true;
        app.note.external_conflict = false;
        assert!(app.should_auto_save_note());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn focus_loss_flushes_dirty_note_but_respects_external_conflict() {
        let dir = test_vault_dir("seamless_focus_loss");
        std::fs::write(dir.join("n.md"), "---\ntitle: N\n---\n\ninitial\n").unwrap();
        let mut app = super::KronoApp::new_for_test(dir.clone());
        app.open_note("n.md");

        app.note.current_doc.body = "FOCUS_FLUSHED_BODY".to_string();
        app.note.dirty = true;
        app.note.external_conflict = false;

        app.handle_window_lifecycle(&egui::Context::default(), Some(true), false);
        app.handle_window_lifecycle(&egui::Context::default(), Some(false), false);

        let disk = std::fs::read_to_string(dir.join("n.md")).unwrap();
        assert!(disk.contains("FOCUS_FLUSHED_BODY"));
        assert!(!app.note.dirty);

        std::fs::write(
            dir.join("n.md"),
            "---\ntitle: N\n---\n\nEXTERNAL_DISK_VERSION\n",
        )
        .unwrap();
        app.note.current_doc.body = "LOCAL_CONFLICT_EDIT".to_string();
        app.note.dirty = true;
        app.note.external_conflict = true;

        app.handle_window_lifecycle(&egui::Context::default(), Some(true), false);
        app.handle_window_lifecycle(&egui::Context::default(), Some(false), false);

        let disk_after = std::fs::read_to_string(dir.join("n.md")).unwrap();
        assert!(disk_after.contains("EXTERNAL_DISK_VERSION"));
        assert!(!disk_after.contains("LOCAL_CONFLICT_EDIT"));
        assert!(app.note.dirty);
        assert!(app.note.external_conflict);

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn commit_fixture(name: &str) -> KronoApp {
        use crate::storage::vault::{save_canvas, save_collection, save_storyboard};
        let dir = test_vault_dir(name);
        std::fs::write(dir.join("main.md"), "initial").unwrap();
        std::fs::write(dir.join("right.md"), "- [ ] background\n").unwrap();
        save_collection(&dir, "test.board.json", &Default::default()).unwrap();
        save_canvas(&dir, "test.canvas", &Default::default()).unwrap();
        save_storyboard(&dir, "test.storyboard.json", &Default::default()).unwrap();
        KronoApp::new_for_test(dir)
    }

    fn assert_disk_baseline(app: &KronoApp, path: &str) {
        let text = std::fs::read_to_string(app.config.vault_dir.join(path)).unwrap();
        assert_eq!(
            app.vault.open_doc_saved_shas[path],
            crate::storage::vault::compute_text_blob_sha(&text),
            "{path}"
        );
    }

    #[test]
    fn opening_documents_records_baseline_without_bumping_local_commit() {
        let mut app = commit_fixture("commit_open");
        app.open_note("main.md");
        app.open_collection("test.board.json");
        app.open_canvas("test.canvas");
        app.open_storyboard("test.storyboard.json");
        for path in [
            "main.md",
            "test.board.json",
            "test.canvas",
            "test.storyboard.json",
        ] {
            assert_disk_baseline(&app, path);
        }
        assert_eq!(app.input.save_revision, 0);
        assert!(app.input.last_local_save_at().is_none());
        let _ = std::fs::remove_dir_all(&app.config.vault_dir);
    }

    #[test]
    fn document_save_matrix_commits_once_per_save_across_all_types() {
        use super::split::SplitContent;
        let mut app = commit_fixture("commit_save");
        fn check(app: &mut KronoApp, path: &str, revision: u64) {
            assert_eq!(app.input.save_revision, revision, "{path}");
            assert!(app.input.last_local_save_at().is_some());
            assert_disk_baseline(app, path);
            app.input.clear_last_local_save();
        }
        app.open_note("main.md");
        app.note.current_doc.body = "edited".into();
        app.note.dirty = true;
        app.save_current_note_guarded(false, false).unwrap();
        assert!(!app.note.dirty && !app.note.external_conflict);
        check(&mut app, "main.md", 1);

        app.open_in_split(NavTarget::Note("right.md".into()));
        let Some(SplitContent::Note(n)) = &mut app.split.right else {
            panic!("missing split note")
        };
        n.doc.body = "edited right".into();
        n.dirty = true;
        app.save_split_pane_guarded(false).unwrap();
        assert!(
            matches!(&app.split.right, Some(SplitContent::Note(n)) if !n.dirty && !n.external_conflict)
        );
        check(&mut app, "right.md", 2);

        app.open_collection("test.board.json");
        app.active_collection.doc.title = "edited board".into();
        app.active_collection.dirty = true;
        app.save_current_collection_guarded(false).unwrap();
        assert!(!app.active_collection.dirty && !app.active_collection.external_conflict);
        check(&mut app, "test.board.json", 3);

        app.open_canvas("test.canvas");
        app.active_canvas.doc.title = "edited canvas".into();
        app.active_canvas.dirty = true;
        app.save_current_canvas_guarded(false).unwrap();
        assert!(!app.active_canvas.dirty && !app.active_canvas.external_conflict);
        check(&mut app, "test.canvas", 4);

        app.open_storyboard("test.storyboard.json");
        app.active_storyboard.doc.title = "edited script".into();
        app.active_storyboard.dirty = true;
        app.save_current_storyboard_guarded(false).unwrap();
        assert!(!app.active_storyboard.dirty && !app.active_storyboard.external_conflict);
        check(&mut app, "test.storyboard.json", 5);

        crate::storage::vault::save_english_vocab(
            &app.config.vault_dir,
            "words.english.json",
            &Default::default(),
        )
        .unwrap();
        app.load_english_vocab_or_migrate("words.english.json", "legacy.table.json");
        app.active_english.vocab_path = Some("words.english.json".into());
        app.active_english.doc.daily_goal = 37;
        app.active_english.dirty = true;
        app.save_current_english_vocab_guarded(false).unwrap();
        assert!(!app.active_english.dirty && !app.active_english.external_conflict);
        check(&mut app, "words.english.json", 6);
        let _ = std::fs::remove_dir_all(&app.config.vault_dir);
    }

    #[test]
    fn save_with_filename_change_commits_final_path_once() {
        let mut app = commit_fixture("commit_rename");
        app.open_note("main.md");
        app.note.current_doc.frontmatter.title = "Renamed".into();
        app.note.dirty = true;
        app.save_current_note_guarded(true, false).unwrap();
        assert_eq!(app.input.save_revision, 1);
        assert_eq!(app.note.selected_path.as_deref(), Some("renamed.md"));
        assert_disk_baseline(&app, "renamed.md");
        let _ = std::fs::remove_dir_all(&app.config.vault_dir);
    }

    #[test]
    fn failed_saves_never_commit_or_clear_dirty_or_bump_revision() {
        let mut app = commit_fixture("commit_failure");
        app.open_note("main.md");
        app.open_collection("test.board.json");
        app.open_canvas("test.canvas");
        let baselines = app.vault.open_doc_saved_shas.clone();
        for path in ["main.md", "test.board.json", "test.canvas"] {
            std::fs::write(app.config.vault_dir.join(path), "external").unwrap();
        }
        app.note.dirty = true;
        assert_eq!(
            app.save_current_note_guarded(false, false),
            Err(FlushFailureReason::Conflict)
        );
        assert!(app.note.dirty && app.note.external_conflict);
        app.note.selected_path = Some("locked.md.enc".into());
        app.note.external_conflict = false;
        assert_eq!(
            app.save_current_note_guarded(false, false),
            Err(FlushFailureReason::LockedVault)
        );
        assert!(app.note.dirty);
        app.active_collection.dirty = true;
        assert_eq!(
            app.save_current_collection_guarded(false),
            Err(FlushFailureReason::Conflict)
        );
        assert!(app.active_collection.dirty && app.active_collection.external_conflict);
        app.active_canvas.dirty = true;
        assert_eq!(
            app.save_current_canvas_guarded(false),
            Err(FlushFailureReason::Conflict)
        );
        assert!(app.active_canvas.dirty && app.active_canvas.external_conflict);
        assert_eq!(app.input.save_revision, 0);
        assert!(app.input.last_local_save_at().is_none());
        assert_eq!(app.vault.open_doc_saved_shas, baselines);
        let _ = std::fs::remove_dir_all(&app.config.vault_dir);
    }

    #[test]
    fn background_task_toggle_and_bulk_replace_commit_via_on_local_commit() {
        let mut app = commit_fixture("commit_background");
        app.open_note("main.md");
        app.toggle_vault_task("right.md", 0);
        assert_eq!(app.input.save_revision, 1);
        assert!(app.input.last_local_save_at().is_some());
        app.input.clear_last_local_save();
        app.modals.global_replace.find = "background".into();
        app.modals.global_replace.replace = "changed".into();
        app.scan_global_replace();
        app.apply_global_replace();
        assert_eq!(app.input.save_revision, 2);
        assert!(app.input.last_local_save_at().is_some());
        let saved = app.input.last_local_save_at();
        app.apply_global_replace();
        assert_eq!(app.input.save_revision, 2);
        assert_eq!(app.input.last_local_save_at(), saved);
        let _ = std::fs::remove_dir_all(&app.config.vault_dir);
    }

    #[test]
    fn autosave_updates_pending_sync_changes() {
        let dir = test_vault_dir("seamless_sync_count");
        std::fs::write(dir.join("sync.md"), "---\ntitle: Sync\n---\n\nv1\n").unwrap();
        let mut app = super::KronoApp::new_for_test(dir.clone());
        app.config.github_repo = "owner/repo".to_string();
        app.settings_ui.has_saved_github_token = true;

        app.open_note("sync.md");
        app.note.current_doc.body = "v2_edited".to_string();
        app.note.dirty = true;
        app.save_current_note();

        assert!(app.sync_ui.pending_sync_changes > 0);
        assert!(app.input.last_local_save_at().is_some());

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
        app.note.selected_path = Some("secret.md.enc".to_string());
        app.note.current_doc =
            krono_core::note::NoteDocument::parse("TOP_SECRET_CONFLICT_BODY", "Secret");
        app.note.dirty = true;
        app.note.external_conflict = true;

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
        app.note.current_doc.body = "SAVED_MAIN_A".to_string();
        app.note.dirty = true;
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
        app.note.current_doc.body.push_str("\nUNSAVED_USER_LINE\n");
        app.note.dirty = true;
        app.scratchpad.text = "SCRATCH_ENTRY".to_string();

        let ctx = eframe::egui::Context::default();
        app.handle_scratchpad_action(&ctx, crate::ui::scratchpad::ScratchpadAction::SendToDaily);

        let disk = std::fs::read_to_string(dir.join(&day_path)).unwrap();
        assert!(disk.contains("UNSAVED_USER_LINE"));
        assert!(disk.contains("SCRATCH_ENTRY"));
        assert!(app.note.current_doc.body.contains("UNSAVED_USER_LINE"));
        assert!(app.note.current_doc.body.contains("SCRATCH_ENTRY"));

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
        app.note.current_doc.body = "DIRTY_BEFORE_UNLOCK".to_string();
        app.note.dirty = true;
        app.vault_crypto.modal = Some(crate::app::vault_crypto::CryptoModalKind::Unlock {
            target_path: "sec.md.enc".to_string(),
        });
        app.vault_crypto.password_draft = zeroize::Zeroizing::new(pw.to_string());
        app.submit_crypto_modal();
        assert!(std::fs::read_to_string(dir.join("plain.md"))
            .unwrap()
            .contains("DIRTY_BEFORE_UNLOCK"));

        app.open_note("plain.md");
        app.note.current_doc.body = "DIRTY_BEFORE_CREATE_ENC".to_string();
        app.note.dirty = true;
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

        assert_eq!(app.note.selected_path.as_deref(), Some("dest/old/note.md"));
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
        app.modals.global_replace.find = "foo".to_string();
        app.modals.global_replace.replace = "bar".to_string();
        app.scan_global_replace();
        app.apply_global_replace();
        let b_disk = std::fs::read_to_string(dir.join("b.md")).unwrap();
        assert!(b_disk.contains("UNSAVED_SPLIT bar"), "got: {b_disk}");

        app.open_canvas("c1.canvas");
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
