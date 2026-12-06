use crate::storage::index::CollectionMeta;
use crate::storage::vault::read_storyboard;
use eframe::egui::Vec2;
use krono_core::storyboard::{
    dominant_shot_kind, effective_scene_duration, total_duration_sec, ShotKind, StoryboardDoc,
};
use std::collections::HashMap;
use std::path::Path;
use std::time::Instant;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum StoryboardViewMode {
    #[default]
    Board,
    Strip,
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
    pub library_cache: HashMap<String, (i64, StoryboardCardSummary)>,
}

impl Default for StoryboardEditorState {
    fn default() -> Self {
        Self {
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
    pub fn reset_transient(&mut self) {
        self.scroll_to_scene = None;
        self.drag = None;
        self.card_heights.clear();
    }

    pub fn ensure_library_summaries(&mut self, vault_dir: &Path, storyboards: &[&CollectionMeta]) {
        for sb in storyboards {
            if self
                .library_cache
                .get(&sb.path)
                .is_some_and(|(m, _)| *m == sb.modified)
            {
                continue;
            }
            if let Ok((doc, _, _)) = read_storyboard(vault_dir, &sb.path) {
                let preview = doc
                    .scenes
                    .iter()
                    .find_map(|sc| {
                        let sp = sc.speech.trim();
                        if !sp.is_empty() {
                            Some(sp.to_string())
                        } else if !sc.title.trim().is_empty() {
                            Some(sc.title.trim().to_string())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_default();
                let rhythm = doc
                    .scenes
                    .iter()
                    .map(|sc| {
                        (
                            dominant_shot_kind(sc),
                            effective_scene_duration(sc, doc.wpm).max(3),
                        )
                    })
                    .collect();
                let summary = StoryboardCardSummary {
                    total_sec: total_duration_sec(&doc),
                    scene_count: doc.scenes.len(),
                    preview,
                    rhythm,
                };
                self.library_cache
                    .insert(sb.path.clone(), (sb.modified, summary));
            }
        }
    }
}
