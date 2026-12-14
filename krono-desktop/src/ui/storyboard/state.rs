use eframe::egui::Vec2;
use krono_core::storyboard::{ProductionStage, ShotKind, StoryboardDoc};
use std::collections::HashMap;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoryboardViewMode {
    #[default]
    Board,
    Strip,
    ShotList,
    ScriptMd,
    Prompter,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoryboardLibrarySort {
    #[default]
    ByDate,
    ByTitle,
}

#[derive(Clone, Debug, Default)]
pub struct StoryboardCardSummary {
    pub stage: ProductionStage,
    pub target_sec: u32,
    pub linked_md_path: Option<String>,
    pub shots_done: usize,
    pub shots_total: usize,
    pub total_sec: u32,
    pub scene_count: usize,
    pub preview: String,
    pub rhythm: Vec<(ShotKind, u32)>,
}

#[derive(Clone, Debug)]
pub struct SceneDragState {
    pub from_idx: usize,
    pub grab_offset: Vec2,
    pub card_size: Vec2,
    pub target_idx: usize,
}

#[derive(Clone, Debug)]
pub struct StoryboardEditorState {
    pub brief_open: bool,
    pub stage_filter: Option<ProductionStage>,
    pub shot_list_filter: Option<ShotKind>,
    pub shot_list_pending_only: bool,
    pub strip_zoom: f32,
    pub md_draft: String,
    pub md_base_doc: Option<StoryboardDoc>,
    pub md_draft_dirty: bool,
    pub md_sync_rev: u64,
    /// Last version shared by both files, independent of editor save baselines.
    pub linked_md_sha: Option<String>,
    pub prompter_playing: bool,
    pub prompter_scroll_y: f32,
    pub prompter_last_tick: Option<Instant>,
    pub prompter_show_cues: bool,
    pub prompter_focus_guide: bool,
    pub path: Option<String>,
    pub doc: StoryboardDoc,
    pub modified: i64,
    pub dirty: bool,
    pub last_edit_at: Option<Instant>,
    pub external_conflict: bool,
    pub mode: StoryboardViewMode,
    pub prompter_font_px: f32,
    pub scroll_to_scene: Option<usize>,
    pub drag: Option<SceneDragState>,
    pub card_heights: HashMap<String, f32>,
    pub library_query: String,
    pub library_sort: StoryboardLibrarySort,
    pub library_cache: HashMap<String, (i64, Option<StoryboardCardSummary>)>,
}

impl Default for StoryboardEditorState {
    fn default() -> Self {
        Self {
            brief_open: false,
            stage_filter: None,
            shot_list_filter: None,
            shot_list_pending_only: false,
            strip_zoom: 1.0,
            md_draft: String::new(),
            md_base_doc: None,
            md_draft_dirty: false,
            md_sync_rev: 0,
            linked_md_sha: None,
            prompter_playing: false,
            prompter_scroll_y: 0.,
            prompter_last_tick: None,
            prompter_show_cues: true,
            prompter_focus_guide: true,
            path: None,
            doc: StoryboardDoc::default(),
            modified: 0,
            dirty: false,
            last_edit_at: None,
            external_conflict: false,
            mode: StoryboardViewMode::Board,
            prompter_font_px: 20.0,
            scroll_to_scene: None,
            drag: None,
            card_heights: HashMap::new(),
            library_query: String::new(),
            library_sort: StoryboardLibrarySort::ByDate,
            library_cache: HashMap::new(),
        }
    }
}

impl StoryboardEditorState {
    pub fn sync_md_draft_from_doc(&mut self) {
        self.md_base_doc = Some(self.doc.clone());
        self.md_draft = krono_core::storyboard::to_editable_markdown(&self.doc);
        self.md_draft_dirty = false;
        self.md_sync_rev = self.md_sync_rev.wrapping_add(1);
    }
    pub fn reset_transient(&mut self) {
        self.prompter_playing = false;
        self.prompter_scroll_y = 0.;
        self.prompter_last_tick = None;
        self.sync_md_draft_from_doc();
        self.scroll_to_scene = None;
        self.drag = None;
        self.card_heights.clear();
    }
}
