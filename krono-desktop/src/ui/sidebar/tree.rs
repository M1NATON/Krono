use crate::storage::index::CollectionMeta;
use crate::ui::icons::Icon;
use crate::ui::{CanvasAction, CollectionAction, NoteAction, ShellAction, UiAction, ViewMode};
use eframe::egui;
use eframe::egui::Rect;
use krono_core::note::NoteMeta;
use krono_core::path::VaultFileKind;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone, Copy)]
pub(super) enum TreeEntry<'a> {
    Note(&'a NoteMeta),
    Collection(&'a CollectionMeta),
}

impl<'a> TreeEntry<'a> {
    pub(super) fn path(self) -> &'a str {
        match self {
            Self::Note(n) => &n.path,
            Self::Collection(c) => &c.path,
        }
    }

    pub(super) fn title(self) -> &'a str {
        match self {
            Self::Note(n) => &n.title,
            Self::Collection(c) => &c.title,
        }
    }

    pub(super) fn modified(self) -> i64 {
        match self {
            Self::Note(n) => n.modified,
            Self::Collection(c) => c.modified,
        }
    }

    pub(super) fn pinned(self) -> bool {
        match self {
            Self::Note(n) => n.pinned,
            Self::Collection(c) => c.pinned,
        }
    }

    pub(super) fn icon(self, in_pinned: bool) -> Icon {
        match self {
            Self::Note(n) => {
                if n.is_encrypted() {
                    Icon::Lock
                } else if in_pinned {
                    Icon::Pin
                } else {
                    Icon::Document
                }
            }
            Self::Collection(c) => match c.kind {
                VaultFileKind::Table => Icon::Table,
                VaultFileKind::Canvas => Icon::Canvas,
                VaultFileKind::Storyboard => Icon::Clapperboard,
                _ => Icon::Board,
            },
        }
    }

    pub(super) fn is_selected(
        self,
        view_mode: ViewMode,
        selected_note_path: Option<&str>,
        selected_col_path: Option<&str>,
        selected_canvas_path: Option<&str>,
    ) -> bool {
        match self {
            Self::Note(n) => view_mode == ViewMode::Editor && selected_note_path == Some(&n.path),
            Self::Collection(c) => match c.kind {
                VaultFileKind::Canvas => {
                    view_mode == ViewMode::Canvas && selected_canvas_path == Some(&c.path)
                }
                _ => view_mode == ViewMode::Collection && selected_col_path == Some(&c.path),
            },
        }
    }

    pub(super) fn push_open(self, actions: &mut Vec<UiAction>) {
        match self {
            Self::Note(n) => {
                actions.push(NoteAction::OpenNote(n.path.clone()).into());
                actions.push(ShellAction::SetViewMode(ViewMode::Editor).into());
            }
            Self::Collection(c) => match c.kind {
                VaultFileKind::Canvas => {
                    actions.push(CanvasAction::OpenCanvas(c.path.clone()).into())
                }
                VaultFileKind::Storyboard => {
                    actions.push(crate::ui::StoryboardAction::OpenStoryboard(c.path.clone()).into())
                }
                _ => actions.push(CollectionAction::OpenCollection(c.path.clone()).into()),
            },
        }
    }
}

#[derive(Default)]
pub(super) struct FolderNode<'a> {
    pub(super) subfolders: BTreeMap<String, FolderNode<'a>>,
    pub(super) entries: Vec<TreeEntry<'a>>,
}

pub(super) fn folder_key_ci(subfolders: &BTreeMap<String, FolderNode<'_>>, seg: &str) -> String {
    let lower = seg.to_lowercase();
    if let Some(existing) = subfolders.keys().find(|k| k.to_lowercase() == lower) {
        existing.clone()
    } else {
        seg.to_string()
    }
}

pub(super) fn ensure_folder_path<'a, 'b>(mut node: &'b mut FolderNode<'a>, folder_path: &str) {
    for seg in folder_path.split('/').filter(|s| !s.is_empty()) {
        let key = folder_key_ci(&node.subfolders, seg);
        node = node.subfolders.entry(key).or_default();
    }
}

pub(super) fn insert_into_tree<'a>(
    node: &mut FolderNode<'a>,
    parts: &[&str],
    entry: TreeEntry<'a>,
) {
    if parts.len() <= 1 {
        node.entries.push(entry);
    } else {
        let key = folder_key_ci(&node.subfolders, parts[0]);
        let child = node.subfolders.entry(key).or_default();
        insert_into_tree(child, &parts[1..], entry);
    }
}

#[derive(Clone, Debug)]
pub(super) struct ItemDragState {
    pub(super) path: String,
    pub(super) label: String,
    pub(super) icon: Icon,
    pub(super) start_pos: egui::Pos2,
    pub(super) active: bool,
}

#[derive(Clone, Debug)]
pub(super) struct FolderDragState {
    pub(super) parent_prefix: String,
    pub(super) folder_path: String,
    pub(super) label: String,
    pub(super) is_daily_root: bool,
    pub(super) is_pinned: bool,
    pub(super) start_pos: egui::Pos2,
    pub(super) grab_offset_y: f32,
    pub(super) row_rect: Rect,
    pub(super) target_in_group: usize,
    pub(super) active: bool,
}

#[derive(Clone, Debug)]
pub(super) enum SidebarKbRow {
    Folder { path: String, is_open: bool },
    Note(String),
    Collection(String),
    Canvas(String),
}

impl SidebarKbRow {
    pub(super) fn key(&self) -> &str {
        match self {
            Self::Folder { path, .. }
            | Self::Note(path)
            | Self::Collection(path)
            | Self::Canvas(path) => path,
        }
    }
}

pub(super) fn estimate_folder_height(
    node: &FolderNode<'_>,
    prefix: &str,
    expanded_folders: &HashSet<String>,
    spacing_y: f32,
    compact_touch: bool,
) -> f32 {
    let fh = if compact_touch { 34.0 } else { 27.0 };
    let nh = if compact_touch { 38.0 } else { 28.0 };
    let mut total = 0.0_f32;
    let mut count = 0usize;
    for (folder_name, child) in &node.subfolders {
        if count > 0 {
            total += spacing_y;
        }
        total += fh;
        count += 1;
        let folder_path = if prefix.is_empty() {
            folder_name.clone()
        } else {
            format!("{prefix}/{folder_name}")
        };
        if expanded_folders.contains(&folder_path) {
            let sub_h = estimate_folder_height(
                child,
                &folder_path,
                expanded_folders,
                spacing_y,
                compact_touch,
            );
            if sub_h > 0.0 {
                total += spacing_y + sub_h;
            }
        }
    }
    for _ in &node.entries {
        if count > 0 {
            total += spacing_y;
        }
        total += nh;
        count += 1;
    }
    total
}
