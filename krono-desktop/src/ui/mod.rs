use crate::config::SlashTrigger;
pub use actions::*;
pub use canvas as canvas_view;
pub use collection as collection_view;
use krono_core::collection::CollectionViewKind;
use krono_core::daily::SimpleDate;
use krono_core::note::NoteStatus;
use serde::Deserialize;
use serde::Serialize;
use std::collections::HashSet;

pub mod actions;
pub mod bg_art;
pub mod board_dnd;
pub mod board_view;
pub mod bulk_modals;
pub mod calendar_widget;
pub mod canvas;
pub mod code_highlight;
pub mod collection;
pub mod collection_board;
pub mod collection_gallery;
pub mod command_palette;
pub mod components;
pub mod dialogs;
pub mod editor_view;
pub mod embedded_board;
pub mod empty_state;
pub mod english;
pub mod floating_note;
pub mod graph_view;
pub mod history_view;
pub mod icons;
pub mod image_cache;
pub mod inspector;
pub mod live_table;
pub mod markdown_assist;
pub mod markdown_editor;
pub mod markdown_preview;
pub mod mobile_nav;
pub mod motion;
pub mod scratchpad;
pub mod settings;
pub mod sidebar;
pub mod storyboard;
pub mod tab_switcher;
pub mod table_view;
pub mod tasks_view;
pub mod theme;
pub mod titlebar;
pub mod topbar;
pub mod vault_map_view;
pub mod vault_modals;
pub mod viewport_2d;
pub mod wikilink_peek;

pub fn set_frame_modal_open(ctx: &eframe::egui::Context, open: bool) {
    ctx.data_mut(|d| d.insert_temp(eframe::egui::Id::unique("krono_frame_modal_open"), open));
}

pub fn is_frame_modal_open(ctx: &eframe::egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(eframe::egui::Id::unique("krono_frame_modal_open")))
        .unwrap_or(false)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutClass {
    Desktop, // >= 900.0
    Compact, // 600.0 .. 900.0
    Mobile,  // < 600.0
}

impl LayoutClass {
    pub fn from_width(w: f32) -> Self {
        if w >= 900.0 {
            Self::Desktop
        } else if w >= 600.0 {
            Self::Compact
        } else {
            Self::Mobile
        }
    }

    pub fn is_mobile(self) -> bool {
        self == Self::Mobile
    }

    pub fn is_desktop(self) -> bool {
        self == Self::Desktop
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Editor,
    Tasks,
    Table,
    Board,
    Graph,
    Overview,
    Collection,
    Canvas,
    Storyboard,
    English,
    Settings,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NavTarget {
    Note(String),
    Collection(String),
    Canvas(String),
    Storyboard(String),
    View(ViewMode),
}

#[derive(Clone, Debug)]
pub struct RecentTabItem {
    pub target: NavTarget,
    pub title: String,
    pub kind: krono_core::path::VaultFileKind,
    pub active: bool,
    pub pinned: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CreateItemKind {
    #[default]
    Note,
    Board,
    Table,
    Canvas,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PagesKindFilter {
    #[default]
    All,
    Notes,
    Boards,
    Tables,
    Canvases,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PagesSortOrder {
    #[default]
    NameAsc,
    ModifiedDesc,
    NameDesc,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum SidebarTreeTab {
    #[default]
    Files,
    Tags,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum TagFilterMode {
    #[default]
    Any,
    All,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FocusZone {
    #[default]
    Editor,
    Sidebar,
    Inspector,
}

#[derive(Clone, Debug, Default)]
pub struct KeyboardNavState {
    pub focus_zone: FocusZone,
    pub sidebar_selected_key: Option<String>,
}

pub fn note_matches_tag_filters(
    note_tags: &[String],
    active_tags: &[String],
    mode: TagFilterMode,
) -> bool {
    if active_tags.is_empty() {
        return true;
    }
    let has_tag = |target: &str| {
        let t_low = target.to_lowercase();
        note_tags.iter().any(|nt| nt.to_lowercase() == t_low)
    };
    match mode {
        TagFilterMode::Any => active_tags.iter().any(|t| has_tag(t)),
        TagFilterMode::All => active_tags.iter().all(|t| has_tag(t)),
    }
}

pub struct PagesTreeUiState<'a> {
    pub vault_revision: u64,
    pub filter: &'a mut PagesKindFilter,
    pub sort: &'a mut PagesSortOrder,
    pub filter_open: &'a mut bool,
    pub tree_tab: &'a mut SidebarTreeTab,
    pub show_system_folders: &'a mut bool,
    pub tag_query: &'a mut String,
    pub tag_mode: &'a mut TagFilterMode,
    pub active_tags: &'a [String],
    pub kb_nav: &'a mut KeyboardNavState,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditorMode {
    Edit,
    Split,
    Read,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TableSort {
    ModifiedDesc,
    ModifiedAsc,
    TitleAsc,
    TitleDesc,
    StatusAsc,
    StatusDesc,
    TagsAsc,
    TagsDesc,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum BoardSort {
    #[default]
    Manual,
    ModifiedDesc,
    ModifiedAsc,
    TitleAsc,
    TitleDesc,
}

#[derive(Clone, Copy, Debug)]
pub struct TableColumnWidths {
    pub name: f32,
    pub status: f32,
    pub tags: f32,
    pub path: f32,
    pub modified: f32,
}

impl Default for TableColumnWidths {
    fn default() -> Self {
        Self {
            name: 260.0,
            status: 140.0,
            tags: 180.0,
            path: 180.0,
            modified: 110.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SidebarModule {
    MediaLibrary,
    English,
    Storyboard,
}

#[derive(Clone, Debug)]
pub struct SidebarModulesState {
    pub show_block: bool,
    pub show_media_library: bool,
    pub show_english: bool,
    pub show_storyboard: bool,
    pub study_language: String,
    pub nav_tasks: bool,
    pub nav_graph: bool,
    pub nav_overview: bool,
    pub custom_titlebar: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    Editor,
    Shortcuts,
    Storage,
    GitHub,
    About,
    MarkdownHelp,
}

#[derive(Clone, Copy, Debug)]
pub struct EditorPrefs {
    pub font_size: f32,
    pub heading_serif: bool,
    pub max_width: f32,
    pub show_footer: bool,
    pub md_slash_menu: bool,
    pub md_wikilink_autocomplete: bool,
    pub md_auto_lists: bool,
    pub md_auto_pairs: bool,
    pub spellcheck: bool,
    pub md_show_toolbar: bool,
    #[allow(dead_code)] // Consumed by the selection toolbar in Track 4C.
    pub editor_toolbar_mode: crate::config::EditorToolbarMode,
    pub md_show_minimap: bool,
    pub md_slash_trigger: SlashTrigger,
    pub zen_mode: bool,
    pub pane_salt: &'static str,
}

pub struct CalendarUiState<'a> {
    pub open: bool,
    pub year: &'a mut i32,
    pub month: &'a mut u32,
    pub today: SimpleDate,
    pub daily_dates: &'a HashSet<SimpleDate>,
}

#[derive(Clone, Copy)]
pub struct SyncUiState<'a> {
    pub busy: bool,
    pub angle: f32,
    pub configured: bool,
    pub status_text: &'a str,
    pub pending_changes: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VaultCounts {
    pub notes: usize,
    pub boards: usize,
    pub tables: usize,
    pub canvases: usize,
    pub tags: usize,
    pub links: usize,
}

impl VaultCounts {
    #[allow(dead_code)]
    pub fn total_items(&self) -> usize {
        self.notes + self.boards + self.tables + self.canvases
    }
}

pub struct EditorDocState<'a> {
    pub selected_path: Option<&'a str>,
    pub title: &'a mut String,
    pub status: &'a mut Option<NoteStatus>,
    pub tags: &'a mut Vec<String>,
    pub pinned: &'a mut bool,
    pub extra_lines: &'a mut Vec<(String, String)>,
    pub body: &'a mut String,
    pub modified: i64,
    pub external_conflict: bool,
}

#[derive(Clone, Copy)]
pub struct TopbarDocContext<'a> {
    #[allow(dead_code)] // Consumed by the new topbar in Track 4A.
    pub mode_switcher_style: crate::config::EditorModeSwitcherStyle,
    pub selected_note_path: Option<&'a str>,
    pub note_title: &'a str,
    pub active_collection_path: Option<&'a str>,
    pub collection_title: &'a str,
    pub collection_view: CollectionViewKind,
    pub active_canvas_path: Option<&'a str>,
    pub canvas_title: &'a str,
    pub notes: &'a [krono_core::note::NoteMeta],
    pub collections: &'a [crate::storage::index::CollectionMeta],
}

#[derive(Clone, Debug)]
pub struct WorkspaceDragPayload {
    pub path: String,
    pub kind: krono_core::path::VaultFileKind,
}

#[derive(Clone, Debug)]
pub struct PendingWorkspaceDrop {
    pub payload: WorkspaceDragPayload,
    pub pos: eframe::egui::Pos2,
}

fn workspace_drag_id() -> eframe::egui::Id {
    eframe::egui::Id::unique("krono_workspace_drag_payload")
}

fn workspace_drop_id() -> eframe::egui::Id {
    eframe::egui::Id::unique("krono_workspace_pending_drop")
}

pub fn set_active_workspace_drag(ctx: &eframe::egui::Context, payload: WorkspaceDragPayload) {
    ctx.data_mut(|d| d.insert_temp(workspace_drag_id(), payload));
}

pub fn active_workspace_drag(ctx: &eframe::egui::Context) -> Option<WorkspaceDragPayload> {
    ctx.data(|d| d.get_temp::<WorkspaceDragPayload>(workspace_drag_id()))
}

pub fn publish_workspace_drop(
    ctx: &eframe::egui::Context,
    payload: WorkspaceDragPayload,
    pos: eframe::egui::Pos2,
) {
    ctx.data_mut(|d| {
        d.remove::<WorkspaceDragPayload>(workspace_drag_id());
        d.insert_temp(workspace_drop_id(), PendingWorkspaceDrop { payload, pos });
    });
}

pub fn take_workspace_drop_in(
    ctx: &eframe::egui::Context,
    rect: eframe::egui::Rect,
) -> Option<PendingWorkspaceDrop> {
    let pending = ctx.data(|d| d.get_temp::<PendingWorkspaceDrop>(workspace_drop_id()))?;
    if rect.contains(pending.pos) {
        ctx.data_mut(|d| d.remove::<PendingWorkspaceDrop>(workspace_drop_id()));
        Some(pending)
    } else {
        None
    }
}

pub fn clear_workspace_drag_frame(ctx: &eframe::egui::Context) {
    if !ctx.input(|i| i.pointer.primary_down()) {
        ctx.data_mut(|d| {
            d.remove::<WorkspaceDragPayload>(workspace_drag_id());
            d.remove::<PendingWorkspaceDrop>(workspace_drop_id());
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_responsive_breakpoints() {
        assert_eq!(LayoutClass::from_width(360.0), LayoutClass::Mobile);
        assert_eq!(LayoutClass::from_width(599.0), LayoutClass::Mobile);
        assert_eq!(LayoutClass::from_width(600.0), LayoutClass::Compact);
        assert_eq!(LayoutClass::from_width(899.0), LayoutClass::Compact);
        assert_eq!(LayoutClass::from_width(900.0), LayoutClass::Desktop);
        assert_eq!(LayoutClass::from_width(1280.0), LayoutClass::Desktop);
    }
}
