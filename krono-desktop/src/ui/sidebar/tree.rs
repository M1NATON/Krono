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

fn normalize_folder_key(seg: &str) -> String {
    seg.trim()
        .to_lowercase()
        .replace("и\u{0306}", "й")
        .replace("е\u{0308}", "ё")
}

pub(super) fn folder_key_ci(subfolders: &BTreeMap<String, FolderNode<'_>>, seg: &str) -> String {
    let norm = normalize_folder_key(seg);
    if let Some(existing) = subfolders.keys().find(|k| normalize_folder_key(k) == norm) {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderDropZone {
    Before,
    Inside,
    After,
}

pub fn classify_drop_zone(
    pointer_y: f32,
    row_top: f32,
    row_bottom: f32,
    allow_reorder: bool,
) -> FolderDropZone {
    if !allow_reorder {
        return FolderDropZone::Inside;
    }
    let h = (row_bottom - row_top).max(1.0);
    let frac = ((pointer_y - row_top) / h).clamp(0.0, 1.0);
    if frac < 0.30 {
        FolderDropZone::Before
    } else if frac > 0.70 {
        FolderDropZone::After
    } else {
        FolderDropZone::Inside
    }
}

pub(super) fn resolve_folder_drop_target(
    pos_y: f32,
    src_path: &str,
    src_parent: &str,
    src_pinned: bool,
    geoms: &[FolderRowGeom],
) -> Option<(String, FolderDropZone, bool, Rect)> {
    if let Some(cand) = geoms
        .iter()
        .find(|g| pos_y >= g.rect.top() && pos_y <= g.rect.bottom())
    {
        if cand.folder_path == src_path {
            return None;
        }
        let allow_reorder = cand.parent_prefix == src_parent
            && cand.is_pinned == src_pinned
            && !cand.is_daily_inner;
        let mut zone =
            classify_drop_zone(pos_y, cand.rect.top(), cand.rect.bottom(), allow_reorder);
        if zone == FolderDropZone::Inside && !is_folder_move_allowed(src_path, &cand.folder_path) {
            if allow_reorder {
                zone = if pos_y < cand.rect.center().y {
                    FolderDropZone::Before
                } else {
                    FolderDropZone::After
                };
            } else {
                return None;
            }
        }
        return Some((cand.folder_path.clone(), zone, cand.is_open, cand.rect));
    }

    // Gap between rows: snap to nearest sibling in the same group within 14px
    geoms
        .iter()
        .filter(|g| {
            g.folder_path != src_path
                && g.parent_prefix == src_parent
                && g.is_pinned == src_pinned
                && !g.is_daily_inner
        })
        .filter_map(|g| {
            let dist = if pos_y < g.rect.top() {
                g.rect.top() - pos_y
            } else if pos_y > g.rect.bottom() {
                pos_y - g.rect.bottom()
            } else {
                0.0
            };
            (dist <= 14.0).then_some((dist, g))
        })
        .min_by(|(da, _), (db, _)| da.total_cmp(db))
        .map(|(_, g)| {
            let zone = if pos_y < g.rect.center().y {
                FolderDropZone::Before
            } else {
                FolderDropZone::After
            };
            (g.folder_path.clone(), zone, g.is_open, g.rect)
        })
}

pub fn is_folder_move_allowed(src_folder: &str, dest_parent: &str) -> bool {
    let src = src_folder.trim().trim_matches('/');
    let dest = dest_parent.trim().trim_matches('/');
    if src.is_empty() {
        return false;
    }
    if src.eq_ignore_ascii_case(dest) {
        return false;
    }
    let src_prefix = format!("{}/", src.to_lowercase());
    if dest.to_lowercase().starts_with(&src_prefix) {
        return false;
    }
    let cur_parent = src.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
    !cur_parent.eq_ignore_ascii_case(dest)
}

pub fn compute_reordered_siblings(
    siblings: &[String],
    src: &str,
    target: &str,
    zone: FolderDropZone,
) -> Option<Vec<String>> {
    if src == target || !matches!(zone, FolderDropZone::Before | FolderDropZone::After) {
        return None;
    }
    let mut out = siblings.to_vec();
    let from_idx = out.iter().position(|s| s == src)?;
    let item = out.remove(from_idx);
    let target_idx = out.iter().position(|s| s == target)?;
    let insert_idx = match zone {
        FolderDropZone::Before => target_idx,
        FolderDropZone::After => target_idx + 1,
        FolderDropZone::Inside => return None,
    };
    out.insert(insert_idx.min(out.len()), item);
    if out == siblings {
        None
    } else {
        Some(out)
    }
}

#[derive(Clone, Debug)]
pub(super) struct FolderRowGeom {
    pub(super) parent_prefix: String,
    pub(super) folder_path: String,
    pub(super) is_pinned: bool,
    pub(super) is_daily_inner: bool,
    pub(super) is_open: bool,
    pub(super) rect: Rect,
}

#[derive(Clone, Debug)]
pub(super) struct FolderDragState {
    pub(super) parent_prefix: String,
    pub(super) folder_path: String,
    pub(super) label: String,
    pub(super) is_daily_root: bool,
    pub(super) is_pinned: bool,
    pub(super) start_pos: egui::Pos2,
    pub(super) drop_target: Option<(String, FolderDropZone)>,
    pub(super) hover_expand: Option<(String, std::time::Instant)>,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_key_ci_merges_case_and_cyrillic_nfd_variants() {
        let mut map = BTreeMap::new();
        map.insert("английский".to_string(), FolderNode::default());
        assert_eq!(folder_key_ci(&map, "Английский"), "английский");
        assert_eq!(folder_key_ci(&map, "англии\u{0306}ский"), "английский");
    }

    #[test]
    fn drop_zone_and_move_guards_work_accurately() {
        assert_eq!(
            classify_drop_zone(102.0, 100.0, 128.0, true),
            FolderDropZone::Before
        );
        assert_eq!(
            classify_drop_zone(114.0, 100.0, 128.0, true),
            FolderDropZone::Inside
        );
        assert_eq!(
            classify_drop_zone(126.0, 100.0, 128.0, true),
            FolderDropZone::After
        );
        assert_eq!(
            classify_drop_zone(102.0, 100.0, 128.0, false),
            FolderDropZone::Inside
        );

        assert!(!is_folder_move_allowed("a", "a"));
        assert!(!is_folder_move_allowed("a", "a/b"));
        assert!(!is_folder_move_allowed("a/b", "a"));
        assert!(!is_folder_move_allowed("a", ""));
        assert!(is_folder_move_allowed("a/b", ""));
        assert!(is_folder_move_allowed("a", "c"));
        assert!(is_folder_move_allowed("a/b", "c/d"));
    }

    #[test]
    fn compute_reordered_siblings_avoids_off_by_one_down_and_up() {
        let sibs = vec!["a".into(), "b".into(), "c".into(), "d".into()];
        assert_eq!(
            compute_reordered_siblings(&sibs, "a", "c", FolderDropZone::After),
            Some(vec!["b".into(), "c".into(), "a".into(), "d".into()])
        );
        assert_eq!(
            compute_reordered_siblings(&sibs, "a", "c", FolderDropZone::Before),
            Some(vec!["b".into(), "a".into(), "c".into(), "d".into()])
        );
        assert_eq!(
            compute_reordered_siblings(&sibs, "d", "b", FolderDropZone::Before),
            Some(vec!["a".into(), "d".into(), "b".into(), "c".into()])
        );

        let geoms = vec![
            FolderRowGeom {
                parent_prefix: String::new(),
                folder_path: "a".into(),
                is_pinned: false,
                is_daily_inner: false,
                is_open: false,
                rect: Rect::from_min_max(egui::pos2(0.0, 100.0), egui::pos2(200.0, 125.0)),
            },
            FolderRowGeom {
                parent_prefix: String::new(),
                folder_path: "b".into(),
                is_pinned: false,
                is_daily_inner: false,
                is_open: false,
                rect: Rect::from_min_max(egui::pos2(0.0, 130.0), egui::pos2(200.0, 155.0)),
            },
        ];
        // Pointer in 5px gap between "a" and "b" snaps cleanly without dropping target
        let gap_hit = resolve_folder_drop_target(127.0, "c", "", false, &geoms);
        assert!(gap_hit.is_some());
    }
}
