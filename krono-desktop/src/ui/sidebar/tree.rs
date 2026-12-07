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

fn normalize_folder_key(seg: &str) -> String {
    seg.trim()
        .to_lowercase()
        .replace("и\u{0306}", "й")
        .replace("е\u{0308}", "ё")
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
    After,
}

pub fn classify_drop_zone(
    pointer_y: f32,
    row_top: f32,
    row_bottom: f32,
    _allow_reorder: bool,
) -> FolderDropZone {
    let mid = (row_top + row_bottom) * 0.5;
    if pointer_y < mid {
        FolderDropZone::Before
    } else {
        FolderDropZone::After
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
        if !allow_reorder {
            return None;
        }
        let zone = classify_drop_zone(pos_y, cand.rect.top(), cand.rect.bottom(), true);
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
    let is_daily = |p: &str| {
        p.eq_ignore_ascii_case("daily") || p.to_ascii_lowercase().starts_with("daily/")
    };
    if is_daily(src) || is_daily(dest) {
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EntryRef {
    Note(usize),
    Collection(usize),
}

impl EntryRef {
    pub(super) fn resolve<'a>(
        self,
        notes: &'a [NoteMeta],
        collections: &'a [CollectionMeta],
    ) -> TreeEntry<'a> {
        match self {
            Self::Note(i) => TreeEntry::Note(&notes[i]),
            Self::Collection(i) => TreeEntry::Collection(&collections[i]),
        }
    }
}

#[derive(Clone, Debug)]
pub(super) enum FlatSidebarRow {
    Folder {
        folder_path: String,
        parent_prefix: String,
        display_name: String,
        depth: usize,
        is_open: bool,
        is_pinned: bool,
        is_daily_root: bool,
        is_daily_boards: bool,
        is_daily_inner: bool,
    },
    Entry {
        entry: EntryRef,
        depth: usize,
    },
}

#[derive(Clone, Debug)]
pub(super) struct CachedSidebarTree {
    pub(super) key: u64,
    pub(super) pinned: Vec<EntryRef>,
    pub(super) rows: Vec<FlatSidebarRow>,
    pub(super) kb_rows: Vec<SidebarKbRow>,
    pub(super) notes_n: usize,
    pub(super) boards_n: usize,
    pub(super) tables_n: usize,
    pub(super) canvases_n: usize,
    pub(super) filtered_count: usize,
    pub(super) total_all: usize,
}

fn fnv_mix(h: &mut u64, bytes: &[u8]) {
    for &b in bytes {
        *h ^= b as u64;
        *h = h.wrapping_mul(1099511628211);
    }
}

fn hash_str(s: &str) -> u64 {
    let mut h: u64 = 14695981039346656037;
    fnv_mix(&mut h, s.as_bytes());
    h
}

#[allow(clippy::too_many_arguments)]
pub(super) fn sidebar_cache_key(
    vault_revision: u64,
    filter: crate::ui::PagesKindFilter,
    sort: crate::ui::PagesSortOrder,
    tag_mode: crate::ui::TagFilterMode,
    show_system_folders: bool,
    lang: crate::i18n::Lang,
    active_tags: &[String],
    expanded_folders: &HashSet<String>,
    pinned_folders: &[String],
    folder_order: &[String],
    modules: Option<&crate::ui::SidebarModulesState>,
    notes_len: usize,
    collections_len: usize,
    folders_len: usize,
) -> u64 {
    let mut h: u64 = 14695981039346656037;
    fnv_mix(&mut h, &vault_revision.to_le_bytes());
    fnv_mix(&mut h, &(filter as u8).to_le_bytes());
    fnv_mix(&mut h, &(sort as u8).to_le_bytes());
    fnv_mix(&mut h, &(tag_mode as u8).to_le_bytes());
    fnv_mix(&mut h, &[u8::from(show_system_folders)]);
    fnv_mix(&mut h, &[u8::from(lang == crate::i18n::Lang::Ru)]);
    fnv_mix(&mut h, &notes_len.to_le_bytes());
    fnv_mix(&mut h, &collections_len.to_le_bytes());
    fnv_mix(&mut h, &folders_len.to_le_bytes());

    fnv_mix(&mut h, &active_tags.len().to_le_bytes());
    for t in active_tags {
        fnv_mix(&mut h, t.as_bytes());
        fnv_mix(&mut h, &[0xff]);
    }

    // Order-independent hash for expanded_folders.
    let mut exp_xor: u64 = 0;
    let mut exp_sum: u64 = 0;
    for f in expanded_folders {
        let fh = hash_str(f);
        exp_xor ^= fh;
        exp_sum = exp_sum.wrapping_add(fh);
    }
    fnv_mix(&mut h, &expanded_folders.len().to_le_bytes());
    fnv_mix(&mut h, &exp_xor.to_le_bytes());
    fnv_mix(&mut h, &exp_sum.to_le_bytes());

    fnv_mix(&mut h, &pinned_folders.len().to_le_bytes());
    for f in pinned_folders {
        fnv_mix(&mut h, f.as_bytes());
        fnv_mix(&mut h, &[0xfe]);
    }

    fnv_mix(&mut h, &folder_order.len().to_le_bytes());
    for f in folder_order {
        fnv_mix(&mut h, f.as_bytes());
        fnv_mix(&mut h, &[0xfd]);
    }

    let mod_bits: u8 = modules.map_or(0, |m| {
        u8::from(m.show_english)
            | (u8::from(m.show_storyboard) << 1)
            | (u8::from(m.show_media_library) << 2)
    });
    fnv_mix(&mut h, &[mod_bits]);
    h
}

#[derive(Default)]
struct IdxFolderNode {
    subfolders: BTreeMap<String, IdxFolderNode>,
    entries: Vec<EntryRef>,
}

fn insert_idx_entry(root: &mut IdxFolderNode, parts: &[&str], entry: EntryRef) {
    if parts.len() <= 1 {
        root.entries.push(entry);
        return;
    }
    let key = {
        let norm = normalize_folder_key(parts[0]);
        root.subfolders
            .keys()
            .find(|k| normalize_folder_key(k) == norm)
            .cloned()
            .unwrap_or_else(|| parts[0].to_string())
    };
    let child = root.subfolders.entry(key).or_default();
    insert_idx_entry(child, &parts[1..], entry);
}

fn ensure_idx_folder(root: &mut IdxFolderNode, folder_rel: &str) {
    let mut cur = root;
    for seg in folder_rel.split('/').filter(|s| !s.is_empty()) {
        let key = {
            let norm = normalize_folder_key(seg);
            cur.subfolders
                .keys()
                .find(|k| normalize_folder_key(k) == norm)
                .cloned()
                .unwrap_or_else(|| seg.to_string())
        };
        cur = cur.subfolders.entry(key).or_default();
    }
}

#[allow(clippy::too_many_arguments)]
fn flatten_idx_node(
    node: &IdxFolderNode,
    prefix: &str,
    depth: usize,
    notes: &[NoteMeta],
    collections: &[CollectionMeta],
    lang: crate::i18n::Lang,
    expanded_folders: &HashSet<String>,
    pinned_folders: &[String],
    folder_order: &[String],
    pages_sort: crate::ui::PagesSortOrder,
    rows: &mut Vec<FlatSidebarRow>,
    kb_rows: &mut Vec<SidebarKbRow>,
) {
    let s = crate::i18n::strings(lang);
    let is_diary_root_lvl = prefix.eq_ignore_ascii_case("daily");
    let is_diary_boards_lvl =
        prefix.eq_ignore_ascii_case("daily/boards") || prefix.starts_with("daily/boards/");
    let in_daily_notes =
        is_diary_root_lvl || (prefix.starts_with("daily/") && !is_diary_boards_lvl);

    let mut subfolders: Vec<(&String, &IdxFolderNode)> = node.subfolders.iter().collect();
    if is_diary_root_lvl {
        subfolders.sort_by(|(a, _), (b, _)| {
            let a_boards = a.eq_ignore_ascii_case("boards");
            let b_boards = b.eq_ignore_ascii_case("boards");
            a_boards.cmp(&b_boards).then_with(|| b.cmp(a))
        });
    } else if in_daily_notes || is_diary_boards_lvl {
        subfolders.reverse();
    } else {
        subfolders.sort_by(|(a, _), (b, _)| {
            let pa = if prefix.is_empty() {
                (*a).clone()
            } else {
                format!("{prefix}/{a}")
            };
            let pb = if prefix.is_empty() {
                (*b).clone()
            } else {
                format!("{prefix}/{b}")
            };
            let a_pin = pinned_folders.contains(&pa);
            let b_pin = pinned_folders.contains(&pb);
            let a_ord = folder_order
                .iter()
                .position(|x| x == &pa)
                .unwrap_or(usize::MAX);
            let b_ord = folder_order
                .iter()
                .position(|x| x == &pb)
                .unwrap_or(usize::MAX);
            b_pin
                .cmp(&a_pin)
                .then_with(|| a_ord.cmp(&b_ord))
                .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
        });
    }

    for (folder_name, child) in subfolders {
        let folder_path = if prefix.is_empty() {
            folder_name.clone()
        } else {
            format!("{prefix}/{folder_name}")
        };
        let is_open = expanded_folders.contains(&folder_path);
        let is_daily_root = prefix.is_empty() && folder_name.eq_ignore_ascii_case("daily");
        let is_daily_boards = is_diary_root_lvl && folder_name.eq_ignore_ascii_case("boards");
        let is_daily_inner = is_daily_boards || in_daily_notes || is_diary_boards_lvl;
        let is_pinned = !is_daily_inner && pinned_folders.contains(&folder_path);
        let display_name = if is_daily_root {
            s.diary_section.to_string()
        } else if is_daily_boards {
            s.diary_boards_folder.to_string()
        } else if prefix.starts_with("daily/") && folder_name.len() == 2 {
            if let Ok(m) = folder_name.parse::<u32>() {
                if (1..=12).contains(&m) {
                    format!("{folder_name} · {}", crate::i18n::month_name(lang, m))
                } else {
                    folder_name.clone()
                }
            } else {
                folder_name.clone()
            }
        } else {
            folder_name.clone()
        };

        kb_rows.push(SidebarKbRow::Folder {
            path: folder_path.clone(),
            is_open,
        });
        rows.push(FlatSidebarRow::Folder {
            folder_path: folder_path.clone(),
            parent_prefix: prefix.to_string(),
            display_name,
            depth,
            is_open,
            is_pinned,
            is_daily_root,
            is_daily_boards,
            is_daily_inner,
        });

        if is_open {
            flatten_idx_node(
                child,
                &folder_path,
                depth + 1,
                notes,
                collections,
                lang,
                expanded_folders,
                pinned_folders,
                folder_order,
                pages_sort,
                rows,
                kb_rows,
            );
        }
    }

    let mut sorted_entries = node.entries.clone();
    if in_daily_notes {
        sorted_entries.sort_by(|&a, &b| {
            let ea = a.resolve(notes, collections);
            let eb = b.resolve(notes, collections);
            let ah = krono_core::daily::is_daily_hub_path(ea.path());
            let bh = krono_core::daily::is_daily_hub_path(eb.path());
            bh.cmp(&ah).then_with(|| eb.path().cmp(ea.path()))
        });
    } else {
        match pages_sort {
            crate::ui::PagesSortOrder::NameAsc => {
                sorted_entries
                    .sort_by_key(|a| a.resolve(notes, collections).title().to_lowercase());
            }
            crate::ui::PagesSortOrder::ModifiedDesc => {
                sorted_entries.sort_by(|a, b| {
                    let ea = a.resolve(notes, collections);
                    let eb = b.resolve(notes, collections);
                    eb.modified()
                        .cmp(&ea.modified())
                        .then_with(|| ea.title().to_lowercase().cmp(&eb.title().to_lowercase()))
                });
            }
            crate::ui::PagesSortOrder::NameDesc => {
                sorted_entries.sort_by_key(|a| {
                    std::cmp::Reverse(a.resolve(notes, collections).title().to_lowercase())
                });
            }
        }
    }

    for entry_ref in sorted_entries {
        let entry = entry_ref.resolve(notes, collections);
        let kb_row = match entry {
            TreeEntry::Note(n) => SidebarKbRow::Note(n.path.clone()),
            TreeEntry::Collection(c) if c.kind == VaultFileKind::Canvas => {
                SidebarKbRow::Canvas(c.path.clone())
            }
            TreeEntry::Collection(c) => SidebarKbRow::Collection(c.path.clone()),
        };
        kb_rows.push(kb_row);
        rows.push(FlatSidebarRow::Entry {
            entry: entry_ref,
            depth,
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn build_flat_sidebar_tree(
    key: u64,
    notes: &[NoteMeta],
    collections: &[CollectionMeta],
    vault_folders: &[String],
    active_tags: &[String],
    expanded_folders: &HashSet<String>,
    pinned_folders: &[String],
    folder_order: &[String],
    filter: crate::ui::PagesKindFilter,
    sort: crate::ui::PagesSortOrder,
    tag_mode: crate::ui::TagFilterMode,
    show_system_folders: bool,
    lang: crate::i18n::Lang,
    modules: Option<&crate::ui::SidebarModulesState>,
) -> CachedSidebarTree {
    let mut pinned: Vec<EntryRef> = Vec::new();
    for (idx, n) in notes.iter().enumerate() {
        if n.pinned
            && super::search::entry_matches_filter(TreeEntry::Note(n), filter)
            && crate::ui::note_matches_tag_filters(&n.tags, active_tags, tag_mode)
        {
            pinned.push(EntryRef::Note(idx));
        }
    }
    if active_tags.is_empty() {
        for (idx, c) in collections.iter().enumerate() {
            if c.pinned && super::search::entry_matches_filter(TreeEntry::Collection(c), filter) {
                pinned.push(EntryRef::Collection(idx));
            }
        }
    }
    pinned.sort_by_key(|r| r.resolve(notes, collections).title().to_lowercase());

    let mut root = IdxFolderNode::default();
    let mut notes_n = 0usize;
    let mut boards_n = 0usize;
    let mut tables_n = 0usize;
    let mut canvases_n = 0usize;
    let mut filtered_count = 0usize;
    let hide_system = !show_system_folders && active_tags.is_empty();

    for (idx, note) in notes.iter().enumerate() {
        if !crate::ui::note_matches_tag_filters(&note.tags, active_tags, tag_mode) {
            continue;
        }
        if hide_system {
            if let (Some(m), Some((top, _))) = (modules, note.path.split_once('/')) {
                if super::search::is_system_root_folder(top, m) {
                    continue;
                }
            }
        }
        notes_n += 1;
        let entry = TreeEntry::Note(note);
        if !super::search::entry_matches_filter(entry, filter) {
            continue;
        }
        let parts: Vec<&str> = note.path.split('/').collect();
        insert_idx_entry(&mut root, &parts, EntryRef::Note(idx));
        filtered_count += 1;
    }

    if active_tags.is_empty() {
        for (idx, col) in collections.iter().enumerate() {
            if hide_system {
                if let (Some(m), Some((top, _))) = (modules, col.path.split_once('/')) {
                    if super::search::is_system_root_folder(top, m) {
                        continue;
                    }
                }
            }
            match col.kind {
                VaultFileKind::Board => boards_n += 1,
                VaultFileKind::Table => tables_n += 1,
                VaultFileKind::Canvas => canvases_n += 1,
                _ => {}
            }
            let entry = TreeEntry::Collection(col);
            if !super::search::entry_matches_filter(entry, filter) {
                continue;
            }
            let parts: Vec<&str> = col.path.split('/').collect();
            insert_idx_entry(&mut root, &parts, EntryRef::Collection(idx));
            filtered_count += 1;
        }
        for folder in vault_folders {
            let top = folder.split('/').next().unwrap_or(folder.as_str());
            if hide_system && modules.is_some_and(|m| super::search::is_system_root_folder(top, m))
            {
                continue;
            }
            ensure_idx_folder(&mut root, folder);
        }
    }

    let total_all = notes_n + boards_n + tables_n + canvases_n;
    let mut rows = Vec::with_capacity(filtered_count + vault_folders.len());
    let mut kb_rows = Vec::with_capacity(filtered_count + vault_folders.len());
    flatten_idx_node(
        &root,
        "",
        0,
        notes,
        collections,
        lang,
        expanded_folders,
        pinned_folders,
        folder_order,
        sort,
        &mut rows,
        &mut kb_rows,
    );

    CachedSidebarTree {
        key,
        pinned,
        rows,
        kb_rows,
        notes_n,
        boards_n,
        tables_n,
        canvases_n,
        filtered_count,
        total_all,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_key_ci_merges_case_and_cyrillic_nfd_variants() {
        let mut root = IdxFolderNode::default();
        ensure_idx_folder(&mut root, "английский");
        ensure_idx_folder(&mut root, "Английский");
        ensure_idx_folder(&mut root, "англии\u{0306}ский");
        assert_eq!(root.subfolders.len(), 1);
        assert!(root.subfolders.contains_key("английский"));
    }

    #[test]
    fn drop_zone_and_move_guards_work_accurately() {
        assert_eq!(
            classify_drop_zone(102.0, 100.0, 128.0, true),
            FolderDropZone::Before
        );
        assert_eq!(
            classify_drop_zone(114.0, 100.0, 128.0, true),
            FolderDropZone::After
        );
        assert_eq!(
            classify_drop_zone(126.0, 100.0, 128.0, true),
            FolderDropZone::After
        );
        assert_eq!(
            classify_drop_zone(102.0, 100.0, 128.0, false),
            FolderDropZone::Before
        );

        assert!(!is_folder_move_allowed("a", "a"));
        assert!(!is_folder_move_allowed("a", "a/b"));
        assert!(!is_folder_move_allowed("a/b", "a"));
        assert!(!is_folder_move_allowed("a", ""));
        assert!(is_folder_move_allowed("a/b", ""));
        assert!(is_folder_move_allowed("a", "c"));
        assert!(is_folder_move_allowed("a/b", "c/d"));

        // Daily system folder and its children cannot be moved or targeted
        assert!(!is_folder_move_allowed("daily", "other"));
        assert!(!is_folder_move_allowed("daily/2026", ""));
        assert!(!is_folder_move_allowed("other", "daily"));
        assert!(!is_folder_move_allowed("other", "daily/2026"));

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
                parent_prefix: "a".into(),
                folder_path: "a/sub".into(),
                is_pinned: false,
                is_daily_inner: false,
                is_open: false,
                rect: Rect::from_min_max(egui::pos2(0.0, 130.0), egui::pos2(200.0, 155.0)),
            },
        ];
        // Dragging root folder over a nested folder must not nest it
        assert!(resolve_folder_drop_target(140.0, "b", "", false, &geoms).is_none());
        // Dragging root folder over a pinned/unpinned sibling only reorders Before/After
        let sib_hit = resolve_folder_drop_target(110.0, "b", "", false, &geoms);
        assert!(matches!(
            sib_hit,
            Some((ref p, FolderDropZone::Before, _, _)) if p == "a"
        ));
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
