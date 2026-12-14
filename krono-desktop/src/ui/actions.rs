//! Domain-scoped UI actions.
//!
//! Widgets still push `Vec<UiAction>`; each domain enum converts with `.into()`
//! so the dispatcher can delegate to one handler per feature area.

use krono_core::collection::CollectionViewKind;
use krono_core::daily::SimpleDate;
use krono_core::english::ReviewRating;
use krono_core::note::NoteStatus;

use super::english::state::EnglishTab;
use super::{
    CreateItemKind, EditorMode, NavTarget, SettingsTab, SidebarModule, TagFilterMode, ViewMode,
};

#[derive(Clone, Debug)]
pub enum NoteAction {
    OpenNote(String),
    /// Opens a read-only preview in the floating window above any view.
    OpenFloatingNote(String),
    CreateNote {
        title: String,
        status: Option<NoteStatus>,
        tags: Vec<String>,
    },
    OpenOrCreateWikilink(String),
    SaveCurrentNote,
    CommitCurrentNoteTitle,
    UpdateNoteStatus {
        path: String,
        status: Option<NoteStatus>,
    },
    MoveNoteInBoard {
        path: String,
        status: NoteStatus,
        insert_before: Option<String>,
    },
    ShiftNoteInBoard {
        path: String,
        delta: isize,
    },
    OpenOrCreateDailyNote(SimpleDate),
    OpenTodayNote,
    ToggleCalendar,
    SetTagFilter(Option<String>),
    ToggleTagFilter(String),
    SetTagFilterMode(TagFilterMode),
    ClearTagFilters,
    CreateNextEnglishLesson {
        open_note: bool,
    },
    OpenEnglishVocabulary,
    PickImageForEditor,
    ExtractSelectionToNote {
        start_char: usize,
        end_char: usize,
    },
    JumpToHeading {
        path: Option<String>,
        line: usize,
        text: String,
    },
}

#[derive(Clone, Debug)]
pub enum TaskAction {
    SendTaskToBoard {
        task_idx: usize,
        board_path: String,
        move_task: bool,
    },
    ToggleTask(usize),
    ToggleVaultTask {
        path: String,
        task_idx: usize,
    },
    CarryOverDailyTasks,
    GenerateWeeklyReview,
    ConvertTaskToNote {
        source_path: String,
        task_idx: usize,
    },
    QuickAddDailyTask(String),
}

#[derive(Clone, Debug)]
pub enum CollectionAction {
    ConvertRecordToNote {
        record_id: String,
    },
    CreateMediaReviewNote(String),
    OpenTmdbSearch,
    RequestTmdbRecommendations,
    RequestTmdbSimilar {
        kind: crate::sync::tmdb::TmdbMediaKind,
        tmdb_id: String,
    },
    RequestTmdbByGenres {
        kind: crate::sync::tmdb::TmdbMediaKind,
        genre_keys: Vec<u32>,
    },
    TmdbSearch(String),
    TmdbAddMedia {
        item: crate::sync::tmdb::TmdbSearchItem,
        status_opt: String,
    },
    BookSearch(String),
    AddBookMedia {
        item: crate::sync::tmdb::BookSearchItem,
        status_opt: String,
    },
    OpenCollection(String),
    CreateCollection {
        title: String,
        kind: CollectionViewKind,
    },
    SetCollectionView(CollectionViewKind),
    SaveCurrentCollection,
    MarkCollectionDirty,
    CollectionExternalReload,
    CollectionExternalKeepMine,
    CollectionExternalSaveConflictCopy,
    CreateLinkedBoardForCurrentNote,
    EmbeddedBoard(super::embedded_board::EmbeddedBoardAction),
}

#[derive(Clone, Debug)]
pub enum CanvasAction {
    OpenCanvas(String),
    SaveCurrentCanvas,
    MarkCanvasDirty,
    CanvasExternalReload,
    CanvasExternalKeepMine,
    CanvasExternalSaveConflictCopy,
    ExportCanvasToMarkdown,
    ConvertCanvasCardToNote {
        node_id: String,
        custom_title: String,
    },
    PickImageForCanvas,
    PasteClipboardImage,
}

#[derive(Clone, Debug)]
pub enum StoryboardAction {
    CreateStoryboardFromTemplate(krono_core::storyboard::StoryboardTemplate),
    SyncOrOpenLinkedMarkdown,
    OpenLinkedMarkdownInSplit,
    PullLinkedMarkdown,
    PickShotImage { scene_idx: usize, shot_idx: usize },
    ClearShotImage { scene_idx: usize, shot_idx: usize },
    OpenStoryboard(String),
    CreateStoryboard,
    BackToLibrary,
    DuplicateStoryboard(String),
    DeleteStoryboard(String),
    MarkStoryboardDirty,
    ExportStoryboardToMarkdown,
}

#[derive(Clone, Debug)]
pub enum VaultAction {
    OpenCreateModalInFolder(String),
    CreateInFolder {
        folder: String,
        kind: CreateItemKind,
    },
    StartCreateSubfolder(String),
    DeleteFolder(String),
    RefreshAssetAudit,
    DeleteUnusedAssets,
    DeleteSingleAsset(String),
    StartRename(String),
    DuplicateNote(String),
    RequestDelete(String),
    TogglePin(String),
    ToggleFolder(String),
    ApplyVaultDir(String),
    OpenVaultFolder,
    RebuildIndex,
    ExternalReloadFromDisk,
    ExternalKeepMine,
    ExternalSaveConflictCopy,
    OpenGlobalReplace,
    OpenTagRename(Option<String>),
    TogglePinFolder(String),
    CollapseAllFolders,
    ReorderFolderRelative {
        parent_prefix: String,
        folder_path: String,
        target_folder: String,
        place_after: bool,
    },
    MoveFolderToFolder {
        src_folder: String,
        dest_parent: String,
    },
    MoveItemToFolder {
        path: String,
        target_folder: String,
    },
    ExportNoteHtml,
    ExportNotePdf,
    ExportNoteAsPdf(String),
    ExportNoteAsMarkdown(String),
    SaveVaultMapLayout,
}

#[derive(Clone, Debug)]
pub enum SyncAction {
    SyncNow,
    TestGitHubConnection,
    SaveGitHubToken,
    DeleteGitHubToken,
    SaveTmdbToken,
    DeleteTmdbToken,
    CheckForUpdates,
    InstallUpdate,
    LoadNoteHistory(String),
    SelectHistoryVersion { path: String, sha: String },
    RestoreHistoryVersion { path: String, content: String },
}

#[derive(Clone, Debug)]
pub enum CryptoAction {
    OpenCreateEncryptedNote,
    OpenEncryptCurrentNote,
    OpenUnlockModal(String),
    LockVaultNow,
    CopySecretToClipboard(String),
}

#[derive(Clone, Debug)]
pub enum ShellAction {
    NavBack,
    NavForward,
    OpenNavTarget(NavTarget),
    CloseRecentTab(NavTarget),
    SetViewMode(ViewMode),
    ReturnToNotesTab,
    SetEditorMode(EditorMode),
    MobileShowNotesList,
    OpenCreateModal(Option<CreateItemKind>),
    CreateFromModal {
        kind: CreateItemKind,
        title: String,
        folder: String,
        preset_id: String,
    },
    ToggleSidebar,
    ToggleInspector,
    ToggleTheme,
    ToggleLang,
    OpenPalette,
    OpenScratchpad,
    OpenSettings(SettingsTab),
    OpenMarkdownHelp,
    CloseSettings,
    MarkDirty,
    ToastInfo(String),
    OpenSidebarModule(SidebarModule),
    ToggleSidebarModules,
    CopyText(String),
    ConfigChanged,
    OpenGraphForNode(String),
    OpenImageLightbox(String),
    AddWordToDictionary(String),
    AdjustUiZoom(f32),
    ResetUiZoom,
    ToggleZenMode,
    TogglePinTab(NavTarget),
    ReorderRecentTab {
        target: NavTarget,
        to_index: usize,
    },
    OpenInSplit(NavTarget),
    ToggleSplitRight,
    CloseSplit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionPane {
    Main,
    SplitRight,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DocumentActionTarget {
    pub pane: ActionPane,
    pub path: String,
}

/// Transport wrapper kept by every widget signature (`Vec<UiAction>`).
#[derive(Clone, Debug)]
pub enum UiAction {
    Bound {
        target: DocumentActionTarget,
        action: Box<UiAction>,
    },
    Note(NoteAction),
    Task(TaskAction),
    Collection(CollectionAction),
    Canvas(CanvasAction),
    Storyboard(StoryboardAction),
    Vault(VaultAction),
    Sync(SyncAction),
    Crypto(CryptoAction),
    Shell(ShellAction),
    English(EnglishAction),
}

#[derive(Clone, Debug)]
pub enum EnglishAction {
    SelectTab(EnglishTab),
    AddWord {
        en: String,
        ru: String,
        example_en: String,
        example_ru: String,
        tag: String,
    },
    UpdateWord {
        id: String,
        en: String,
        ru: String,
        example_en: String,
        example_ru: String,
        tag: String,
    },
    DeleteWord(String),
    UndoDeleteWord,
    RateWord {
        id: String,
        rating: ReviewRating,
    },
    UndoLastReview,
    SetDailyGoal(u32),
    BulkImport(String),
    TakeFromPack {
        pack_id: String,
        count: usize,
    },
    TakeNextNewWords(usize),
    ImportLessonVocab {
        lesson_path: String,
        lesson_title: String,
    },
    OpenLesson(String),
    CreateLesson,
    TogglePinLesson(String),
}

impl UiAction {
    pub fn is_document_scoped(&self) -> bool {
        matches!(
            self,
            Self::Bound { .. }
                | Self::Shell(ShellAction::MarkDirty)
                | Self::Note(
                    NoteAction::SaveCurrentNote
                        | NoteAction::CommitCurrentNoteTitle
                        | NoteAction::ExtractSelectionToNote { .. }
                        | NoteAction::PickImageForEditor
                )
                | Self::Task(TaskAction::ToggleTask(_))
                | Self::Vault(
                    VaultAction::ExternalReloadFromDisk
                        | VaultAction::ExternalKeepMine
                        | VaultAction::ExternalSaveConflictCopy
                )
                | Self::Collection(
                    CollectionAction::SaveCurrentCollection
                        | CollectionAction::MarkCollectionDirty
                        | CollectionAction::CollectionExternalReload
                        | CollectionAction::CollectionExternalKeepMine
                        | CollectionAction::CollectionExternalSaveConflictCopy
                        | CollectionAction::SetCollectionView(_)
                        | CollectionAction::CreateLinkedBoardForCurrentNote
                        | CollectionAction::ConvertRecordToNote { .. }
                        | CollectionAction::CreateMediaReviewNote(_)
                        | CollectionAction::TmdbAddMedia { .. }
                        | CollectionAction::AddBookMedia { .. }
                )
                | Self::Canvas(
                    CanvasAction::SaveCurrentCanvas
                        | CanvasAction::MarkCanvasDirty
                        | CanvasAction::CanvasExternalReload
                        | CanvasAction::CanvasExternalKeepMine
                        | CanvasAction::CanvasExternalSaveConflictCopy
                        | CanvasAction::ExportCanvasToMarkdown
                        | CanvasAction::ConvertCanvasCardToNote { .. }
                        | CanvasAction::PickImageForCanvas
                        | CanvasAction::PasteClipboardImage
                )
                | Self::Storyboard(
                    StoryboardAction::MarkStoryboardDirty
                        | StoryboardAction::ExportStoryboardToMarkdown
                        | StoryboardAction::SyncOrOpenLinkedMarkdown
                        | StoryboardAction::OpenLinkedMarkdownInSplit
                        | StoryboardAction::PullLinkedMarkdown
                        | StoryboardAction::PickShotImage { .. }
                        | StoryboardAction::ClearShotImage { .. }
                )
        )
    }

    pub fn bind_to_document(self, pane: ActionPane, path: impl Into<String>) -> Self {
        if matches!(self, Self::Bound { .. }) || !self.is_document_scoped() {
            return self;
        }
        Self::Bound {
            target: DocumentActionTarget {
                pane,
                path: path.into(),
            },
            action: Box::new(self),
        }
    }

    pub fn bind_all_to_document(
        actions: Vec<Self>,
        pane: ActionPane,
        path: Option<&str>,
    ) -> Vec<Self> {
        let Some(path) = path else {
            return actions;
        };
        actions
            .into_iter()
            .map(|a| a.bind_to_document(pane, path))
            .collect()
    }
}

impl From<EnglishAction> for UiAction {
    fn from(action: EnglishAction) -> Self {
        Self::English(action)
    }
}

impl From<NoteAction> for UiAction {
    fn from(action: NoteAction) -> Self {
        Self::Note(action)
    }
}

impl From<TaskAction> for UiAction {
    fn from(action: TaskAction) -> Self {
        Self::Task(action)
    }
}

impl From<CollectionAction> for UiAction {
    fn from(action: CollectionAction) -> Self {
        Self::Collection(action)
    }
}

impl From<CanvasAction> for UiAction {
    fn from(action: CanvasAction) -> Self {
        Self::Canvas(action)
    }
}

impl From<StoryboardAction> for UiAction {
    fn from(action: StoryboardAction) -> Self {
        Self::Storyboard(action)
    }
}

impl From<VaultAction> for UiAction {
    fn from(action: VaultAction) -> Self {
        Self::Vault(action)
    }
}

impl From<SyncAction> for UiAction {
    fn from(action: SyncAction) -> Self {
        Self::Sync(action)
    }
}

impl From<CryptoAction> for UiAction {
    fn from(action: CryptoAction) -> Self {
        Self::Crypto(action)
    }
}

impl From<ShellAction> for UiAction {
    fn from(action: ShellAction) -> Self {
        Self::Shell(action)
    }
}
