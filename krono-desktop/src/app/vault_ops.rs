use super::{
    mru::{CtrlTabState, TabSwitchEntry},
    split::{SplitContent, SplitPane},
    DirtyCaches, KronoApp, LocalCommit,
};
use crate::i18n::{strings, Lang};
use crate::storage::{
    index::VaultIndex,
    vault::{
        audit_vault_assets, compute_text_blob_sha, delete_note, delete_vault_folder,
        duplicate_canvas, duplicate_collection, duplicate_note, ensure_starter_vault,
        full_vault_path, list_vault_files, migrate_diary_hierarchy, move_vault_file_to_folder,
        read_canvas, read_collection, read_note, read_storyboard, rename_canvas, rename_collection,
        rename_note, rewrite_vault_canvas_links, rewrite_vault_collection_links,
        rewrite_vault_wikilinks, save_canvas, save_collection, save_note, save_storyboard,
        write_note_bytes_atomic,
    },
};
use crate::ui::{
    components::ToastKind,
    empty_state::EmptyRecentEntry,
    icons::Icon,
    sidebar::tree::{compute_reordered_siblings, is_folder_move_allowed, FolderDropZone},
    CreateItemKind, NavTarget, RecentTabItem, VaultAction, ViewMode,
};
use krono_core::{
    note::NoteDocument,
    path::{unique_vault_path, vault_file_stem, VaultFileKind},
};
use std::{path::PathBuf, time::Instant};

use crate::config::open_in_file_manager;
use eframe::egui;

pub(super) fn nav_target_key(t: &NavTarget) -> Option<String> {
    match t {
        NavTarget::Note(p) => Some(format!("note:{p}")),
        NavTarget::Collection(p) => Some(format!("col:{p}")),
        NavTarget::Canvas(p) => Some(format!("canvas:{p}")),
        NavTarget::Storyboard(p) => Some(format!("storyboard:{p}")),
        NavTarget::View(_) => None,
    }
}

pub(super) fn nav_target_from_key(k: &str) -> Option<NavTarget> {
    if let Some(p) = k.strip_prefix("note:") {
        Some(NavTarget::Note(p.to_string()))
    } else if let Some(p) = k.strip_prefix("col:") {
        Some(NavTarget::Collection(p.to_string()))
    } else if let Some(p) = k.strip_prefix("storyboard:") {
        Some(NavTarget::Storyboard(p.to_string()))
    } else {
        k.strip_prefix("canvas:")
            .map(|p| NavTarget::Canvas(p.to_string()))
    }
}

impl KronoApp {
    pub(super) fn is_tab_pinned(&self, t: &NavTarget) -> bool {
        nav_target_key(t).is_some_and(|k| self.config.pinned_tabs.contains(&k))
    }

    pub(super) fn nav_target_exists(&self, t: &NavTarget) -> bool {
        match t {
            NavTarget::Note(p) => self.vault.notes.iter().any(|n| n.path == *p),
            NavTarget::Collection(p) | NavTarget::Canvas(p) | NavTarget::Storyboard(p) => {
                self.vault.collections.iter().any(|c| c.path == *p)
            }
            _ => true,
        }
    }

    pub(super) fn remap_nav_path(&mut self, old_path: &str, new_path: &str) {
        if old_path == new_path {
            return;
        }
        if let Some(sha) = self.vault.open_doc_saved_shas.remove(old_path) {
            self.vault
                .open_doc_saved_shas
                .insert(new_path.to_string(), sha);
        }
        if let Some(conflict_sha) = self.vault.conflict_disk_shas.remove(old_path) {
            self.vault
                .conflict_disk_shas
                .insert(new_path.to_string(), conflict_sha);
        }
        let remap_target = |t: &mut NavTarget| {
            if let NavTarget::Note(p)
            | NavTarget::Collection(p)
            | NavTarget::Canvas(p)
            | NavTarget::Storyboard(p) = t
            {
                if p == old_path {
                    *p = new_path.to_string();
                }
            }
        };
        for item in &mut self.nav.history {
            remap_target(item);
        }
        for item in &mut self.nav.recent_tabs {
            remap_target(item);
        }
        self.nav.tab_mru.remap(remap_target);
        let mut pinned_changed = false;
        for key in &mut self.config.pinned_tabs {
            if let Some(mut t) = nav_target_from_key(key) {
                remap_target(&mut t);
                if let Some(next_key) = nav_target_key(&t) {
                    if next_key != *key {
                        *key = next_key;
                        pinned_changed = true;
                    }
                }
            }
        }
        if pinned_changed {
            let _ = self.config.save();
        }
    }

    pub(super) fn sync_pinned_tabs_into_recent(&mut self) {
        let index_loaded = !self.vault.notes.is_empty() || !self.vault.collections.is_empty();
        let mut pinned_targets = Vec::new();
        for key in &self.config.pinned_tabs {
            if let Some(t) = nav_target_from_key(key) {
                if !index_loaded || self.nav_target_exists(&t) {
                    pinned_targets.push(t);
                }
            }
        }
        let unpinned: Vec<NavTarget> = self
            .nav
            .recent_tabs
            .iter()
            .filter(|t| !pinned_targets.contains(t))
            .cloned()
            .collect();
        self.nav.recent_tabs = pinned_targets;
        self.nav.recent_tabs.extend(unpinned);
    }

    pub(super) fn toggle_pin_tab(&mut self, target: &NavTarget) {
        let Some(key) = nav_target_key(target) else {
            return;
        };
        if let Some(pos) = self.config.pinned_tabs.iter().position(|k| k == &key) {
            self.config.pinned_tabs.remove(pos);
        } else {
            self.config.pinned_tabs.push(key);
            if !self.nav.recent_tabs.contains(target) {
                self.nav.recent_tabs.push(target.clone());
            }
        }
        self.sync_pinned_tabs_into_recent();
        let _ = self.config.save();
    }

    pub(super) fn reorder_recent_tab(&mut self, target: &NavTarget, to_index: usize) {
        let Some(from_idx) = self.nav.recent_tabs.iter().position(|t| t == target) else {
            return;
        };
        let is_pinned = self.is_tab_pinned(target);
        let pinned_count = self
            .nav
            .recent_tabs
            .iter()
            .filter(|t| self.is_tab_pinned(t))
            .count();
        let (min_idx, max_idx) = if is_pinned {
            (0usize, pinned_count.saturating_sub(1))
        } else {
            (pinned_count, self.nav.recent_tabs.len().saturating_sub(1))
        };
        if min_idx > max_idx {
            return;
        }
        let target_idx = to_index.clamp(min_idx, max_idx);
        if target_idx == from_idx {
            return;
        }
        let item = self.nav.recent_tabs.remove(from_idx);
        self.nav.recent_tabs.insert(target_idx, item);
        if is_pinned {
            self.config.pinned_tabs = self
                .nav
                .recent_tabs
                .iter()
                .take(pinned_count)
                .filter_map(nav_target_key)
                .collect();
            let _ = self.config.save();
        }
    }

    pub(super) fn reorder_folder_relative(
        &mut self,
        parent_prefix: &str,
        folder_path: &str,
        target_folder: &str,
        place_after: bool,
    ) {
        let mut siblings: Vec<String> = Vec::new();
        let mut push_if_sibling = |candidate: &str| {
            let parent = candidate.rsplit_once('/').map(|(p, _)| p).unwrap_or("");
            if parent == parent_prefix
                && !candidate.starts_with("daily/")
                && !siblings.iter().any(|s| s == candidate)
            {
                siblings.push(candidate.to_string());
            }
        };
        for f in &self.vault.vault_folders {
            push_if_sibling(f);
        }
        for p in self
            .vault
            .notes
            .iter()
            .map(|n| n.path.as_str())
            .chain(self.vault.collections.iter().map(|c| c.path.as_str()))
        {
            let mut cur = p.rsplit_once('/').map(|(dir, _)| dir).unwrap_or("");
            while !cur.is_empty() {
                push_if_sibling(cur);
                cur = cur.rsplit_once('/').map(|(parent, _)| parent).unwrap_or("");
            }
        }
        siblings.sort_by(|a, b| {
            let ap = self.config.pinned_folders.contains(a);
            let bp = self.config.pinned_folders.contains(b);
            let ao = self
                .config
                .folder_order
                .iter()
                .position(|x| x == a)
                .unwrap_or(usize::MAX);
            let bo = self
                .config
                .folder_order
                .iter()
                .position(|x| x == b)
                .unwrap_or(usize::MAX);
            bp.cmp(&ap)
                .then_with(|| ao.cmp(&bo))
                .then_with(|| a.to_lowercase().cmp(&b.to_lowercase()))
        });
        let zone = if place_after {
            FolderDropZone::After
        } else {
            FolderDropZone::Before
        };
        if let Some(updated) =
            compute_reordered_siblings(&siblings, folder_path, target_folder, zone)
        {
            self.config
                .folder_order
                .retain(|x| !updated.iter().any(|s| s == x));
            self.config.folder_order.extend(updated);
            let _ = self.config.save();
        }
    }

    pub(super) fn move_folder_to_folder(&mut self, src_folder: &str, dest_parent: &str) {
        let src = src_folder.trim().trim_matches('/');
        let dest = dest_parent.trim().trim_matches('/');
        if !is_folder_move_allowed(src, dest) {
            return;
        }
        let leaf = src.rsplit('/').next().unwrap_or(src);
        let new_path = if dest.is_empty() {
            leaf.to_string()
        } else {
            format!("{dest}/{leaf}")
        };
        let old_abs = self.config.vault_dir.join(src);
        let new_abs = self.config.vault_dir.join(&new_path);
        if !old_abs.is_dir() || new_abs.exists() {
            return;
        }
        if !self.ensure_flushed_or_toast() {
            return;
        }
        let src_prefix = format!("{src}/");
        let moved_files: Vec<(String, String, VaultFileKind)> =
            list_vault_files(&self.config.vault_dir)
                .into_iter()
                .filter_map(|f| {
                    f.rel_path
                        .strip_prefix(&src_prefix)
                        .map(|rest| (f.rel_path.clone(), format!("{new_path}/{rest}"), f.kind))
                })
                .collect();
        {
            let _wg = self.watcher.scoped_write();
            if let Err(e) = std::fs::rename(&old_abs, &new_abs) {
                self.push_toast(
                    format!("Не удалось переместить папку: {e}"),
                    ToastKind::Error,
                );
                return;
            }
        }
        let remap = |p: &str| -> String {
            if p == src {
                new_path.clone()
            } else if let Some(rest) = p.strip_prefix(&src_prefix) {
                format!("{new_path}/{rest}")
            } else {
                p.to_string()
            }
        };
        if let Some(sel) = self.note.selected_path.as_deref() {
            let next = remap(sel);
            if next != sel {
                self.note.selected_path = Some(next);
            }
        }
        if let Some(p) = self.active_collection.path.as_deref() {
            let next = remap(p);
            if next != p {
                self.active_collection.path = Some(next);
            }
        }
        if let Some(p) = self.active_canvas.path.as_deref() {
            let next = remap(p);
            if next != p {
                self.active_canvas.path = Some(next);
            }
        }
        if let Some(p) = self.active_storyboard.path.as_deref() {
            let next = remap(p);
            if next != p {
                self.active_storyboard.path = Some(next);
            }
        }
        if let Some(p) = self.active_english.vocab_path.as_deref() {
            let next = remap(p);
            if next != p {
                self.active_english.vocab_path = Some(next);
            }
        }
        if let Some(split_right) = &mut self.split.right {
            match split_right {
                SplitContent::Note(st) => {
                    let next = remap(&st.path);
                    if next != st.path {
                        st.path = next;
                    }
                }
                SplitContent::Collection(st) => {
                    if let Some(p) = st.path.as_deref() {
                        let next = remap(p);
                        if next != p {
                            st.path = Some(next);
                        }
                    }
                }
            }
        }
        for (old_rel, new_rel, _) in &moved_files {
            self.remap_nav_path(old_rel, new_rel);
        }
        {
            let _wg = self.watcher.scoped_write();
            for (old_rel, new_rel, kind) in &moved_files {
                match kind {
                    VaultFileKind::Markdown => {
                        let old_stem = old_rel.trim_end_matches(".md");
                        let new_stem = new_rel.trim_end_matches(".md");
                        let _ = rewrite_vault_wikilinks(
                            &self.config.vault_dir,
                            new_rel,
                            &[old_rel.as_str(), old_stem],
                            new_stem,
                        );
                    }
                    VaultFileKind::Board | VaultFileKind::Table => {
                        let _ = rewrite_vault_collection_links(
                            &self.config.vault_dir,
                            &[old_rel.as_str()],
                            new_rel,
                        );
                    }
                    VaultFileKind::Canvas => {
                        let _ = rewrite_vault_canvas_links(
                            &self.config.vault_dir,
                            old_rel,
                            new_rel,
                            &[old_rel.as_str()],
                            new_rel,
                        );
                    }
                    _ => {}
                }
            }
        }
        self.sidebar.expanded_folders = self
            .sidebar
            .expanded_folders
            .iter()
            .map(|p| remap(p))
            .collect();
        if !dest.is_empty() {
            self.sidebar.expanded_folders.insert(dest.to_string());
        }
        self.config.pinned_folders = self
            .config
            .pinned_folders
            .iter()
            .map(|p| remap(p))
            .collect();
        self.config.folder_order = self.config.folder_order.iter().map(|p| remap(p)).collect();
        let _ = self.config.save();
        let _ = self.index.sync_from_disk(&self.config.vault_dir);
        self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
        self.refresh_document_derivations();
        self.refresh_embedded_boards();
    }

    pub(super) fn persist_open_tabs_state(&mut self) {
        self.config.open_tab_keys = self
            .nav
            .recent_tabs
            .iter()
            .filter_map(nav_target_key)
            .collect();
        self.config.last_active_tab_key =
            self.primary_active_file_path()
                .and_then(|p| match VaultFileKind::from_path(p) {
                    Some(VaultFileKind::Canvas) => Some(format!("canvas:{p}")),
                    Some(VaultFileKind::Storyboard) => Some(format!("storyboard:{p}")),
                    Some(VaultFileKind::Board | VaultFileKind::Table) => Some(format!("col:{p}")),
                    Some(VaultFileKind::Markdown | VaultFileKind::EncryptedMarkdown) => {
                        Some(format!("note:{p}"))
                    }
                    _ => None,
                });
        let _ = self.config.save();
    }

    pub(super) fn enter_empty_state(&mut self) {
        self.note.selected_path = None;
        self.note.dirty = false;
        self.note.external_conflict = false;
        self.note.current_doc = NoteDocument::parse("", "");
        self.active_collection.path = None;
        self.active_collection.dirty = false;
        self.active_collection.reset_transient();
        self.active_canvas.path = None;
        self.active_canvas.dirty = false;
        self.active_canvas.reset_transient();
        self.active_storyboard.path = None;
        self.active_storyboard.dirty = false;
        self.active_storyboard.reset_transient();
        self.split.right = None;
        self.split.active_pane = SplitPane::Left;
        self.view_mode = ViewMode::Editor;
        self.refresh_document_derivations();
        self.refresh_embedded_boards();
    }

    pub(super) fn close_tab_and_update_view(&mut self, target: &NavTarget) {
        let matches_split =
            self.split
                .right
                .as_ref()
                .is_some_and(|split_right| match (target, split_right) {
                    (NavTarget::Note(p), SplitContent::Note(st)) => st.path == *p,
                    (NavTarget::Collection(p), SplitContent::Collection(st)) => {
                        st.path.as_deref() == Some(p.as_str())
                    }
                    _ => false,
                });
        if matches_split {
            self.close_split();
            if self.split.right.is_some() {
                return;
            }
        }

        let is_active = match target {
            NavTarget::Note(p) => {
                self.view_mode == ViewMode::Editor
                    && self.note.selected_path.as_deref() == Some(p.as_str())
            }
            NavTarget::Collection(p) => {
                self.view_mode == ViewMode::Collection
                    && self.active_collection.path.as_deref() == Some(p.as_str())
            }
            NavTarget::Canvas(p) => {
                self.view_mode == ViewMode::Canvas
                    && self.active_canvas.path.as_deref() == Some(p.as_str())
            }
            NavTarget::Storyboard(p) => {
                self.view_mode == ViewMode::Storyboard
                    && self.active_storyboard.path.as_deref() == Some(p.as_str())
            }
            NavTarget::View(_) => false,
        };
        let would_be_empty = self.nav.recent_tabs.iter().all(|t| t == target);
        if (is_active || would_be_empty) && !self.ensure_flushed_or_toast() {
            return;
        }

        self.nav.recent_tabs.retain(|t| t != target);
        self.nav.tab_mru.retain(|t| t != target);

        if self.nav.recent_tabs.is_empty() {
            self.enter_empty_state();
        } else if is_active {
            if let Some(next) = self.nav.recent_tabs.last().cloned() {
                self.navigate_to_target(next, false);
            }
        }
        self.persist_open_tabs_state();
    }

    pub(super) fn sync_and_save_vault_ui_state(&mut self) {
        let mut changed = false;

        let sb = &mut self.vault_ui_state.sidebar;
        if sb.pages_filter != self.sidebar.pages_filter {
            sb.pages_filter = self.sidebar.pages_filter;
            changed = true;
        }
        if sb.pages_sort != self.sidebar.pages_sort {
            sb.pages_sort = self.sidebar.pages_sort;
            changed = true;
        }
        if sb.tree_tab != self.sidebar.sidebar_tree_tab {
            sb.tree_tab = self.sidebar.sidebar_tree_tab;
            changed = true;
        }
        if sb.active_tags != self.sidebar.active_tag_filters {
            sb.active_tags = self.sidebar.active_tag_filters.clone();
            changed = true;
        }
        if sb.tag_mode != self.sidebar.tag_filter_mode {
            sb.tag_mode = self.sidebar.tag_filter_mode;
            changed = true;
        }

        let tbl = &mut self.vault_ui_state.table;
        if tbl.filter_query != self.table_ui.filter_query {
            tbl.filter_query = self.table_ui.filter_query.clone();
            changed = true;
        }
        let next_status = self.table_ui.status_filter.map(|st| st.as_yaml_str());
        if tbl.status_filter.as_deref() != next_status {
            tbl.status_filter = next_status.map(str::to_string);
            changed = true;
        }
        if tbl.sort != self.table_ui.sort {
            tbl.sort = self.table_ui.sort;
            changed = true;
        }

        if self.vault_ui_state.board_sort != self.board_sort_compat() {
            self.vault_ui_state.board_sort = self.board_ui.sort;
            changed = true;
        }

        if let Some(ref path) = self.active_collection.path {
            let next_col = self.active_collection.to_filter_state();
            if self.vault_ui_state.collections.get(path) != Some(&next_col) {
                self.vault_ui_state
                    .collections
                    .insert(path.clone(), next_col);
                changed = true;
            }
        }

        if changed {
            let _ = self.vault_ui_state.save(&self.config.vault_dir);
        }
    }

    fn board_sort_compat(&self) -> crate::ui::BoardSort {
        self.board_ui.sort
    }

    fn active_tab_index(&self) -> Option<usize> {
        self.nav.recent_tabs.iter().position(|t| match t {
            NavTarget::Note(p) => {
                self.view_mode == ViewMode::Editor
                    && self.note.selected_path.as_deref() == Some(p.as_str())
            }
            NavTarget::Collection(p) => {
                self.view_mode == ViewMode::Collection
                    && self.active_collection.path.as_deref() == Some(p.as_str())
            }
            NavTarget::Canvas(p) => {
                self.view_mode == ViewMode::Canvas
                    && self.active_canvas.path.as_deref() == Some(p.as_str())
            }
            NavTarget::Storyboard(p) => {
                self.view_mode == ViewMode::Storyboard
                    && self.active_storyboard.path.as_deref() == Some(p.as_str())
            }
            NavTarget::View(_) => false,
        })
    }

    pub(super) fn switch_tab_relative(&mut self, delta: isize) {
        let len = self.nav.recent_tabs.len();
        if len == 0 {
            return;
        }
        let cur = self.active_tab_index().unwrap_or(0) as isize;
        let next = (cur + delta).rem_euclid(len as isize) as usize;
        let target = self.nav.recent_tabs[next].clone();
        self.navigate_to_target(target, false);
    }

    pub(super) fn switch_tab_index(&mut self, idx: usize) {
        if let Some(target) = self.nav.recent_tabs.get(idx).cloned() {
            self.navigate_to_target(target, false);
        }
    }

    pub(super) fn active_nav_target(&self) -> Option<NavTarget> {
        match self.view_mode {
            ViewMode::Editor => self.note.selected_path.clone().map(NavTarget::Note),
            ViewMode::Collection => self
                .active_collection
                .path
                .clone()
                .map(NavTarget::Collection),
            ViewMode::Canvas => self.active_canvas.path.clone().map(NavTarget::Canvas),
            ViewMode::Storyboard => self
                .active_storyboard
                .path
                .clone()
                .map(NavTarget::Storyboard),
            _ => None,
        }
    }

    fn tab_switch_entries(&self) -> Vec<TabSwitchEntry> {
        let mut out = Vec::new();
        for target in self.nav.tab_mru.merged_with(&self.nav.recent_tabs) {
            match &target {
                NavTarget::Note(p) => {
                    let title = self
                        .vault
                        .notes
                        .iter()
                        .find(|n| &n.path == p)
                        .map(|n| n.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| vault_file_stem(p).to_string());
                    out.push(TabSwitchEntry {
                        target: target.clone(),
                        title,
                        kind: VaultFileKind::Markdown,
                    });
                }
                NavTarget::Collection(p) => {
                    let meta = self.vault.collections.iter().find(|c| &c.path == p);
                    let title = meta
                        .map(|c| c.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| vault_file_stem(p).to_string());
                    let kind = meta
                        .map(|c| c.kind)
                        .or_else(|| VaultFileKind::from_path(p))
                        .unwrap_or(VaultFileKind::Board);
                    out.push(TabSwitchEntry {
                        target: target.clone(),
                        title,
                        kind,
                    });
                }
                NavTarget::Canvas(p) => out.push(TabSwitchEntry {
                    target: target.clone(),
                    title: vault_file_stem(p).to_string(),
                    kind: VaultFileKind::Canvas,
                }),
                NavTarget::Storyboard(p) => out.push(TabSwitchEntry {
                    target: target.clone(),
                    title: self
                        .vault
                        .collections
                        .iter()
                        .find(|c| &c.path == p)
                        .map(|c| c.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| vault_file_stem(p).to_string()),
                    kind: VaultFileKind::Storyboard,
                }),
                NavTarget::View(_) => {}
            }
        }
        out
    }

    /// Rebuilds the MRU from the tab bar (startup, session restore, vault switch).
    pub(super) fn seed_tab_mru(&mut self, active: Option<&NavTarget>) {
        self.nav.tab_mru.seed(&self.nav.recent_tabs, active);
    }

    /// First `Ctrl+Tab`: switch right away (fast tap) and freeze the MRU list for cycling.
    pub(super) fn ctrl_tab_press(&mut self, ctx: &egui::Context, delta: isize) {
        if self.nav.ctrl_tab.is_some() {
            let mut target = None;
            if let Some(st) = self.nav.ctrl_tab.as_mut() {
                st.second_press = true;
                let len = st.entries.len();
                if len >= 2 {
                    st.selected = (st.selected as isize + delta).rem_euclid(len as isize) as usize;
                    target = Some(st.entries[st.selected].target.clone());
                }
            }
            if let Some(target) = target {
                self.navigate_to_target(target, false);
                ctx.request_repaint();
            }
            return;
        }
        let entries = self.tab_switch_entries();
        if entries.len() < 2 {
            self.switch_tab_relative(delta);
            return;
        }
        let current = self.active_nav_target();
        // From a non-tab view the first Tab lands on the most recent tab.
        let cur_idx = current
            .as_ref()
            .and_then(|c| entries.iter().position(|e| &e.target == c))
            .map(|i| i as isize)
            .unwrap_or(if delta > 0 { -1 } else { 0 });
        let selected = (cur_idx + delta).rem_euclid(entries.len() as isize) as usize;
        let target = entries[selected].target.clone();
        self.nav.ctrl_tab = Some(CtrlTabState {
            original: current,
            entries,
            selected,
            opened_at: Instant::now(),
            second_press: false,
        });
        self.navigate_to_target(target, false);
        ctx.request_repaint();
    }

    /// `Ctrl` released: the already-applied target becomes the most recent entry.
    pub(super) fn ctrl_tab_commit(&mut self) {
        self.nav.ctrl_tab = None;
        if let Some(current) = self.active_nav_target() {
            self.nav.tab_mru.touch(&current);
        }
    }

    /// Commits the chosen row (`Enter` or click) even while `Ctrl` is still held.
    pub(super) fn ctrl_tab_commit_selected(&mut self, ctx: &egui::Context, idx: Option<usize>) {
        let Some(st) = self.nav.ctrl_tab.as_mut() else {
            return;
        };
        let Some(entry) = st.entries.get(idx.unwrap_or(st.selected)).cloned() else {
            return;
        };
        self.nav.ctrl_tab = None;
        if self.active_nav_target().as_ref() != Some(&entry.target) {
            self.navigate_to_target(entry.target.clone(), false);
        }
        self.nav.tab_mru.touch(&entry.target);
        ctx.request_repaint();
    }

    pub(super) fn ctrl_tab_cancel(&mut self, ctx: &egui::Context) {
        let Some(st) = self.nav.ctrl_tab.take() else {
            return;
        };
        if let Some(original) = st.original {
            self.navigate_to_target(original, false);
            ctx.request_repaint();
        }
    }

    pub(super) fn close_active_tab(&mut self) {
        if let Some(idx) = self.active_tab_index() {
            let target = self.nav.recent_tabs[idx].clone();
            self.close_tab_and_update_view(&target);
        }
    }

    pub(crate) fn build_empty_recent_entries(&self) -> Vec<EmptyRecentEntry> {
        let mut out = Vec::new();
        let mut seen = std::collections::HashSet::new();

        for key in &self.config.recent_history {
            if out.len() >= 4 {
                break;
            }
            let Some(target) = nav_target_from_key(key) else {
                continue;
            };
            match &target {
                NavTarget::Note(path) => {
                    if let Some(meta) = self.vault.notes.iter().find(|n| n.path == *path) {
                        if seen.insert(path.clone()) {
                            let folder_hint = path
                                .rsplit_once('/')
                                .map(|(d, _)| d.to_string())
                                .unwrap_or_default();
                            out.push(EmptyRecentEntry {
                                title: meta.title.clone(),
                                folder_hint,
                                icon: if meta.is_encrypted() {
                                    Icon::Lock
                                } else {
                                    Icon::Document
                                },
                                target,
                            });
                        }
                    }
                }
                NavTarget::Collection(path)
                | NavTarget::Canvas(path)
                | NavTarget::Storyboard(path) => {
                    if let Some(col) = self.vault.collections.iter().find(|c| c.path == *path) {
                        if seen.insert(path.clone()) {
                            let folder_hint = path
                                .rsplit_once('/')
                                .map(|(d, _)| d.to_string())
                                .unwrap_or_default();
                            let icon = match col.kind {
                                VaultFileKind::Board => Icon::Board,
                                VaultFileKind::Table => Icon::Table,
                                VaultFileKind::Canvas => Icon::Canvas,
                                VaultFileKind::Storyboard => Icon::Clapperboard,
                                _ => Icon::Document,
                            };
                            out.push(EmptyRecentEntry {
                                title: col.title.clone(),
                                folder_hint,
                                icon,
                                target,
                            });
                        }
                    }
                }
                NavTarget::View(_) => {}
            }
        }

        for note in &self.vault.notes {
            if out.len() >= 4 {
                break;
            }
            if seen.insert(note.path.clone()) {
                let folder_hint = note
                    .path
                    .rsplit_once('/')
                    .map(|(d, _)| d.to_string())
                    .unwrap_or_default();
                out.push(EmptyRecentEntry {
                    title: note.title.clone(),
                    folder_hint,
                    icon: if note.is_encrypted() {
                        Icon::Lock
                    } else {
                        Icon::Document
                    },
                    target: NavTarget::Note(note.path.clone()),
                });
            }
        }
        out
    }

    pub(super) fn record_nav(&mut self, target: NavTarget) {
        // Every successful open goes through here, so the MRU cannot drift from the tab bar.
        // Cycling with the Ctrl+Tab overlay must not reorder its frozen snapshot.
        if self.nav.ctrl_tab.is_none() {
            self.nav.tab_mru.touch(&target);
        }
        if matches!(
            target,
            NavTarget::Note(_)
                | NavTarget::Collection(_)
                | NavTarget::Canvas(_)
                | NavTarget::Storyboard(_)
        ) {
            if let Some(key) = nav_target_key(&target) {
                self.config.recent_history.retain(|k| k != &key);
                self.config.recent_history.insert(0, key.clone());
                self.config.recent_history.truncate(12);
                self.config.last_active_tab_key = Some(key);
            }
            if !self.nav.recent_tabs.contains(&target) {
                self.nav.recent_tabs.push(target.clone());
                self.sync_pinned_tabs_into_recent();
                let unpinned_count = self
                    .nav
                    .recent_tabs
                    .iter()
                    .filter(|t| !self.is_tab_pinned(t))
                    .count();
                if unpinned_count > 10 {
                    if let Some(idx) = self
                        .nav
                        .recent_tabs
                        .iter()
                        .position(|t| !self.is_tab_pinned(t))
                    {
                        self.nav.recent_tabs.remove(idx);
                    }
                }
            }
            self.config.open_tab_keys = self
                .nav
                .recent_tabs
                .iter()
                .filter_map(nav_target_key)
                .collect();
            let _ = self.config.save();
        }
        if self.nav.suppress_push {
            return;
        }
        if self.nav.history.get(self.nav.cursor) == Some(&target) {
            return;
        }
        if self.nav.cursor + 1 < self.nav.history.len() {
            self.nav.history.truncate(self.nav.cursor + 1);
        }
        self.nav.history.push(target);
        if self.nav.history.len() > 64 {
            let drop_n = self.nav.history.len() - 64;
            self.nav.history.drain(0..drop_n);
        }
        self.nav.cursor = self.nav.history.len().saturating_sub(1);
    }

    pub(super) fn can_nav_back(&self) -> bool {
        self.nav.cursor > 0 && self.nav.cursor < self.nav.history.len()
    }

    pub(super) fn can_nav_forward(&self) -> bool {
        self.nav.cursor + 1 < self.nav.history.len()
    }

    pub(super) fn navigate_to_target(&mut self, target: NavTarget, push_history: bool) {
        if !push_history {
            self.nav.suppress_push = true;
        }
        match target {
            NavTarget::Note(p) => {
                self.open_note(&p);
                if self.view_mode != ViewMode::Editor {
                    self.input.view_anim_at = Some(Instant::now());
                }
                self.view_mode = ViewMode::Editor;
                self.previous_view_mode = ViewMode::Editor;
                self.responsive.last_notes_tab_mode = ViewMode::Editor;
            }
            NavTarget::Collection(p) => self.open_collection(&p),
            NavTarget::Canvas(p) => self.open_canvas(&p),
            NavTarget::Storyboard(p) => self.open_storyboard(&p),
            NavTarget::View(mode) => {
                if self.view_mode != mode {
                    self.input.view_anim_at = Some(Instant::now());
                }
                self.view_mode = mode;
                if mode != ViewMode::Settings {
                    self.previous_view_mode = mode;
                }
                self.record_nav(NavTarget::View(mode));
            }
        }
        self.nav.suppress_push = false;
        self.responsive.mobile_showing_list = false;
        self.responsive.drawer_sidebar_open = false;
        self.responsive.drawer_inspector_open = false;
    }

    pub(super) fn build_recent_tab_items(&self) -> Vec<RecentTabItem> {
        let mut out = Vec::with_capacity(self.nav.recent_tabs.len());
        for t in &self.nav.recent_tabs {
            match t {
                NavTarget::Note(p) => {
                    let title = self
                        .vault
                        .notes
                        .iter()
                        .find(|n| &n.path == p)
                        .map(|n| n.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| vault_file_stem(p).to_string());
                    let is_cur = self.note.selected_path.as_deref() == Some(p.as_str());
                    out.push(RecentTabItem {
                        target: t.clone(),
                        title,
                        kind: VaultFileKind::Markdown,
                        active: self.view_mode == ViewMode::Editor && is_cur,
                        pinned: self.is_tab_pinned(t),
                    });
                }
                NavTarget::Collection(p) => {
                    let meta = self.vault.collections.iter().find(|c| &c.path == p);
                    let title = meta
                        .map(|c| c.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| vault_file_stem(p).to_string());
                    let kind = meta
                        .map(|c| c.kind)
                        .or_else(|| VaultFileKind::from_path(p))
                        .unwrap_or(VaultFileKind::Board);
                    let is_cur = self.active_collection.path.as_deref() == Some(p.as_str());
                    out.push(RecentTabItem {
                        target: t.clone(),
                        title,
                        kind,
                        active: self.view_mode == ViewMode::Collection && is_cur,
                        pinned: self.is_tab_pinned(t),
                    });
                }
                NavTarget::Canvas(p) => {
                    let title = self
                        .vault
                        .collections
                        .iter()
                        .find(|c| &c.path == p)
                        .map(|c| c.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| vault_file_stem(p).to_string());
                    let is_cur = self.active_canvas.path.as_deref() == Some(p.as_str());
                    out.push(RecentTabItem {
                        target: t.clone(),
                        title,
                        kind: VaultFileKind::Canvas,
                        active: self.view_mode == ViewMode::Canvas && is_cur,
                        pinned: self.is_tab_pinned(t),
                    });
                }
                NavTarget::Storyboard(p) => {
                    let title = self
                        .vault
                        .collections
                        .iter()
                        .find(|c| &c.path == p)
                        .map(|c| c.title.clone())
                        .filter(|s| !s.trim().is_empty())
                        .unwrap_or_else(|| vault_file_stem(p).to_string());
                    let is_cur = self.active_storyboard.path.as_deref() == Some(p.as_str());
                    out.push(RecentTabItem {
                        target: t.clone(),
                        title,
                        kind: VaultFileKind::Storyboard,
                        active: self.view_mode == ViewMode::Storyboard && is_cur,
                        pinned: self.is_tab_pinned(t),
                    });
                }
                NavTarget::View(_) => {}
            }
        }
        out
    }

    pub(super) fn refresh_asset_audit(&mut self) {
        self.asset_audit = audit_vault_assets(&self.config.vault_dir);
    }

    pub(super) fn delete_single_asset(&mut self, rel_path: &str) {
        let _write_guard = self.watcher.scoped_write();
        match delete_note(&self.config.vault_dir, rel_path) {
            Ok(()) => {
                let _ = self.index.remove_asset(rel_path);
                self.refresh_asset_audit();
                self.on_local_commit(LocalCommit::caches(DirtyCaches::SYNC));
                let s = strings(self.config.language);
                self.push_toast(s.toast_moved_to_trash, ToastKind::Info);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn delete_unused_assets(&mut self) {
        let unused: Vec<String> = self
            .asset_audit
            .iter()
            .filter(|a| a.ref_count == 0)
            .map(|a| a.rel_path.clone())
            .collect();
        if unused.is_empty() {
            return;
        }
        let _write_guard = self.watcher.scoped_write();
        let mut deleted = false;
        for rel in unused {
            if delete_note(&self.config.vault_dir, &rel).is_ok() {
                deleted = true;
                let _ = self.index.remove_asset(&rel);
            }
        }
        if !deleted {
            return;
        }
        self.refresh_asset_audit();
        self.on_local_commit(LocalCommit::caches(DirtyCaches::SYNC));
        let s = strings(self.config.language);
        self.push_toast(s.toast_moved_to_trash, ToastKind::Success);
    }

    pub(super) fn perform_rename(&mut self, old_path: &str, new_title: &str) {
        self.perform_rename_with_prev_title(old_path, new_title, None);
    }

    pub(super) fn perform_rename_with_prev_title(
        &mut self,
        old_path: &str,
        new_title: &str,
        extra_prev_title: Option<&str>,
    ) {
        if !self.ensure_flushed_or_toast() {
            return;
        }
        if VaultFileKind::from_path(old_path) == Some(VaultFileKind::Canvas) {
            if self.active_canvas.dirty && self.active_canvas.path.as_deref() == Some(old_path) {
                self.save_current_canvas();
            }
            let existing = self.existing_paths_set();
            let _write_guard = self.watcher.scoped_write();
            match rename_canvas(&self.config.vault_dir, old_path, new_title, &existing) {
                Ok((new_path, doc, modified, size)) => {
                    let new_sha =
                        compute_text_blob_sha(&doc.serialize_pretty().unwrap_or_default());
                    if new_path != old_path {
                        let _ = self.index.remove_collection(old_path);
                    }
                    let _ = self.index.upsert_canvas(&new_path, &doc, modified, size);
                    if self.active_canvas.path.as_deref() == Some(old_path) {
                        self.active_canvas.path = Some(new_path.clone());
                        self.active_canvas.doc = doc;
                        self.active_canvas.modified = modified;
                        self.active_canvas.dirty = false;
                    }
                    self.remap_nav_path(old_path, &new_path);
                    self.on_local_commit(LocalCommit::with_baseline(
                        &new_path,
                        new_sha,
                        DirtyCaches::ALL,
                    ));
                    self.expand_parents(&new_path);
                    self.refresh_document_derivations();
                    self.refresh_embedded_boards();
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
            return;
        }
        if matches!(
            VaultFileKind::from_path(old_path),
            Some(VaultFileKind::Board | VaultFileKind::Table)
        ) {
            if self.active_collection.dirty
                && self.active_collection.path.as_deref() == Some(old_path)
            {
                self.save_current_collection();
            }
            let existing = self.existing_paths_set();
            let _write_guard = self.watcher.scoped_write();
            match rename_collection(&self.config.vault_dir, old_path, new_title, &existing) {
                Ok((new_path, doc, modified, size, kind)) => {
                    let new_sha =
                        compute_text_blob_sha(&doc.serialize_pretty().unwrap_or_default());
                    if new_path != old_path {
                        let _ = self.index.remove_collection(old_path);
                    }
                    let _ = self
                        .index
                        .upsert_collection(&new_path, kind, &doc, modified, size);
                    if self.active_collection.path.as_deref() == Some(old_path) {
                        self.active_collection.path = Some(new_path.clone());
                        self.active_collection.doc = doc;
                        self.active_collection.modified = modified;
                        self.active_collection.dirty = false;
                    }
                    self.remap_nav_path(old_path, &new_path);
                    self.on_local_commit(LocalCommit::with_baseline(
                        &new_path,
                        new_sha,
                        DirtyCaches::ALL,
                    ));
                    self.expand_parents(&new_path);
                    self.refresh_document_derivations();
                    self.refresh_embedded_boards();
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
            return;
        }

        if matches!(
            VaultFileKind::from_path(old_path),
            Some(VaultFileKind::Storyboard)
        ) {
            if self.active_storyboard.dirty
                && self.active_storyboard.path.as_deref() == Some(old_path)
            {
                self.save_current_storyboard();
            }
            let clean_title = new_title.trim();
            if clean_title.is_empty() {
                return;
            }
            let existing = self.existing_paths_set();
            let _write_guard = self.watcher.scoped_write();
            match read_storyboard(&self.config.vault_dir, old_path) {
                Ok((mut doc, _, _)) => {
                    let folder = old_path.rsplit_once('/').map(|(d, _)| d);
                    let mut filtered_existing = existing;
                    filtered_existing.remove(old_path);
                    let new_path = unique_vault_path(
                        folder,
                        clean_title,
                        VaultFileKind::Storyboard.extension(),
                        &filtered_existing,
                    );
                    doc.title = clean_title.to_string();
                    match save_storyboard(&self.config.vault_dir, &new_path, &doc) {
                        Ok((modified, size)) => {
                            if new_path != old_path {
                                if let Ok(old_full) =
                                    full_vault_path(&self.config.vault_dir, old_path)
                                {
                                    let _ = std::fs::remove_file(old_full);
                                }
                                if let Err(e) = self.index.remove_collection(old_path) {
                                    eprintln!("index remove_collection({old_path}) error: {e}");
                                    self.push_toast(e, ToastKind::Error);
                                }
                            }
                            if let Err(e) = self
                                .index
                                .upsert_storyboard(&new_path, &doc, modified, size)
                            {
                                eprintln!("index upsert_storyboard({new_path}) error: {e}");
                                self.push_toast(e, ToastKind::Error);
                            }
                            let new_sha =
                                compute_text_blob_sha(&doc.serialize_pretty().unwrap_or_default());
                            if self.active_storyboard.path.as_deref() == Some(old_path) {
                                self.active_storyboard.path = Some(new_path.clone());
                                self.active_storyboard.doc = doc;
                                self.active_storyboard.modified = modified;
                                self.active_storyboard.dirty = false;
                            }
                            self.remap_nav_path(old_path, &new_path);
                            self.on_local_commit(LocalCommit::with_baseline(
                                &new_path,
                                new_sha,
                                DirtyCaches::ALL,
                            ));
                            self.expand_parents(&new_path);
                        }
                        Err(e) => self.push_toast(e, ToastKind::Error),
                    }
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
            return;
        }
        if matches!(
            VaultFileKind::from_path(old_path),
            Some(VaultFileKind::EncryptedMarkdown)
        ) {
            if self.note.dirty && self.note.selected_path.as_deref() == Some(old_path) {
                self.save_current_note();
            }
            let clean_title = new_title.trim();
            if clean_title.is_empty() {
                return;
            }
            let folder = old_path.rsplit_once('/').map(|(d, _)| d);
            let mut filtered_existing = self.existing_paths_set();
            filtered_existing.remove(old_path);
            let new_path = unique_vault_path(folder, clean_title, "md.enc", &filtered_existing);
            if new_path == old_path {
                return;
            }
            let _write_guard = self.watcher.scoped_write();
            let (Ok(old_full), Ok(new_full)) = (
                full_vault_path(&self.config.vault_dir, old_path),
                full_vault_path(&self.config.vault_dir, &new_path),
            ) else {
                return;
            };
            if let Some(parent) = new_full.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            if let Err(e) = std::fs::rename(&old_full, &new_full) {
                self.push_toast(format!("rename encrypted note: {e}"), ToastKind::Error);
                return;
            }
            let bytes = std::fs::read(&new_full).unwrap_or_default();
            let meta = std::fs::metadata(&new_full).ok();
            let modified = meta
                .as_ref()
                .and_then(|m| m.modified().ok())
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_millis() as i64)
                .unwrap_or(0);
            let size = meta.map(|m| m.len()).unwrap_or(bytes.len() as u64);
            let blob_sha = krono_core::hash::git_blob_sha1(&bytes);
            if let Err(e) = self.index.remove_note(old_path) {
                eprintln!("index remove_note({old_path}) error: {e}");
                self.push_toast(e, ToastKind::Error);
            }
            if let Err(e) = self.index.upsert_encrypted_note(
                &new_path,
                vault_file_stem(&new_path),
                modified,
                size,
                &blob_sha,
            ) {
                eprintln!("index upsert_encrypted_note({new_path}) error: {e}");
                self.push_toast(e, ToastKind::Error);
            }
            if self.note.selected_path.as_deref() == Some(old_path) {
                self.note.selected_path = Some(new_path.clone());
            }
            self.remap_nav_path(old_path, &new_path);
            self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
            self.expand_parents(&new_path);

            return;
        }

        if self.note.dirty && self.note.selected_path.as_deref() == Some(old_path) {
            self.save_current_note();
        }
        let old_meta = self
            .vault
            .notes
            .iter()
            .find(|n| n.path == old_path)
            .cloned();
        let existing = self.existing_paths_set();
        let _write_guard = self.watcher.scoped_write();
        match rename_note(&self.config.vault_dir, old_path, new_title, &existing) {
            Ok((new_path, doc, modified, size)) => {
                if new_path != old_path {
                    let _ = self.index.remove_note(old_path);
                }
                let _ = self.index.upsert_note(&new_path, &doc, modified, size);

                // Collect all aliases that previously resolved to the renamed note.
                let mut old_targets_owned = Vec::new();
                if let Some(prev) = extra_prev_title {
                    old_targets_owned.push(prev.to_string());
                }
                if let Some(meta) = old_meta {
                    old_targets_owned.push(meta.title);
                }
                if let Some(no_ext) = old_path.strip_suffix(".md") {
                    old_targets_owned.push(no_ext.to_string());
                }
                if let Some(stem) = std::path::Path::new(old_path)
                    .file_stem()
                    .and_then(|s| s.to_str())
                {
                    old_targets_owned.push(stem.to_string());
                }
                let target_refs: Vec<&str> = old_targets_owned
                    .iter()
                    .map(String::as_str)
                    .filter(|s| !s.trim().is_empty())
                    .collect();
                let new_target = doc.frontmatter.title.trim().to_string();
                let mut rewritten_links = 0usize;
                if !target_refs.is_empty() && !new_target.is_empty() {
                    if let Ok((updated, count)) = rewrite_vault_wikilinks(
                        &self.config.vault_dir,
                        &new_path,
                        &target_refs,
                        &new_target,
                    ) {
                        rewritten_links += count;
                        for (rel, udoc, umod, usize_bytes) in &updated {
                            let _ = self.index.upsert_note(rel, udoc, *umod, *usize_bytes);
                            if self.note.selected_path.as_deref() == Some(rel.as_str()) {
                                self.note.current_doc = udoc.clone();
                                self.note.current_modified = *umod;
                                self.update_doc_baseline(
                                    rel,
                                    compute_text_blob_sha(&udoc.serialize()),
                                );
                            }
                        }
                    }
                    if let Ok((updated_cols, col_count)) = rewrite_vault_collection_links(
                        &self.config.vault_dir,
                        &target_refs,
                        &new_target,
                    ) {
                        rewritten_links += col_count;
                        for (rel, ckind, cdoc, cmod, csize) in &updated_cols {
                            let _ = self
                                .index
                                .upsert_collection(rel, *ckind, cdoc, *cmod, *csize);
                            if self.active_collection.path.as_deref() == Some(rel.as_str()) {
                                self.active_collection.doc = cdoc.clone();
                                self.active_collection.modified = *cmod;
                                self.update_doc_baseline(
                                    rel,
                                    compute_text_blob_sha(
                                        &cdoc.serialize_pretty().unwrap_or_default(),
                                    ),
                                );
                            }
                        }
                    }
                    if let Ok((updated_canvases, canvas_count)) = rewrite_vault_canvas_links(
                        &self.config.vault_dir,
                        old_path,
                        &new_path,
                        &target_refs,
                        &new_target,
                    ) {
                        rewritten_links += canvas_count;
                        for (rel, cdoc, cmod, csize) in &updated_canvases {
                            let _ = self.index.upsert_canvas(rel, cdoc, *cmod, *csize);
                            if self.active_canvas.path.as_deref() == Some(rel.as_str()) {
                                self.active_canvas.doc = cdoc.clone();
                                self.active_canvas.modified = *cmod;
                                self.update_doc_baseline(
                                    rel,
                                    compute_text_blob_sha(
                                        &cdoc.serialize_pretty().unwrap_or_default(),
                                    ),
                                );
                            }
                        }
                    }
                }

                let new_sha = compute_text_blob_sha(&doc.serialize());
                if self.note.selected_path.as_deref() == Some(old_path) {
                    self.note.selected_path = Some(new_path.clone());
                    self.note.current_doc = doc;
                    self.note.current_modified = modified;
                    self.note.dirty = false;
                }
                self.remap_nav_path(old_path, &new_path);
                self.on_local_commit(LocalCommit::with_baseline(
                    &new_path,
                    new_sha,
                    DirtyCaches::ALL,
                ));
                self.expand_parents(&new_path);
                self.refresh_document_derivations();
                self.refresh_embedded_boards();

                if rewritten_links > 0 {
                    let s = strings(self.config.language);
                    self.push_toast(
                        format!("{}: {rewritten_links}", s.toast_links_updated),
                        ToastKind::Info,
                    );
                }
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn toggle_pin(&mut self, rel_path: &str) {
        if matches!(
            VaultFileKind::from_path(rel_path),
            Some(
                VaultFileKind::Storyboard
                    | VaultFileKind::EncryptedMarkdown
                    | VaultFileKind::EnglishVocab
            )
        ) {
            return;
        }
        if VaultFileKind::from_path(rel_path) == Some(VaultFileKind::Canvas) {
            if self.active_canvas.path.as_deref() == Some(rel_path) {
                self.active_canvas.doc.pinned = !self.active_canvas.doc.pinned;
                self.save_current_canvas();
                return;
            }
            let _write_guard = self.watcher.scoped_write();
            match read_canvas(&self.config.vault_dir, rel_path) {
                Ok((mut doc, _, _)) => {
                    doc.pinned = !doc.pinned;
                    if let Ok((modified, size)) =
                        save_canvas(&self.config.vault_dir, rel_path, &doc)
                    {
                        let _ = self.index.upsert_canvas(rel_path, &doc, modified, size);
                        self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                    }
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
            return;
        }
        if matches!(
            VaultFileKind::from_path(rel_path),
            Some(VaultFileKind::Board | VaultFileKind::Table)
        ) {
            if self.active_collection.path.as_deref() == Some(rel_path) {
                self.active_collection.doc.pinned = !self.active_collection.doc.pinned;
                self.save_current_collection();
                return;
            }
            let _write_guard = self.watcher.scoped_write();
            match read_collection(&self.config.vault_dir, rel_path) {
                Ok((mut doc, _, _, kind)) => {
                    doc.pinned = !doc.pinned;
                    if let Ok((modified, size)) =
                        save_collection(&self.config.vault_dir, rel_path, &doc)
                    {
                        let _ = self
                            .index
                            .upsert_collection(rel_path, kind, &doc, modified, size);
                        self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                    }
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
            return;
        }

        if self.note.selected_path.as_deref() == Some(rel_path) {
            self.note.current_doc.frontmatter.pinned = !self.note.current_doc.frontmatter.pinned;
            self.save_current_note();
            return;
        }
        let _write_guard = self.watcher.scoped_write();
        match read_note(&self.config.vault_dir, rel_path) {
            Ok((mut doc, _, _)) => {
                doc.frontmatter.pinned = !doc.frontmatter.pinned;
                if let Ok((modified, size)) = save_note(&self.config.vault_dir, rel_path, &doc) {
                    let _ = self.index.upsert_note(rel_path, &doc, modified, size);
                    self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                    self.refresh_document_derivations();
                    self.refresh_embedded_boards();
                }
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn perform_duplicate(&mut self, rel_path: &str) {
        if VaultFileKind::from_path(rel_path) == Some(VaultFileKind::Storyboard) {
            self.duplicate_storyboard(rel_path);
            return;
        }
        if VaultFileKind::from_path(rel_path) == Some(VaultFileKind::EncryptedMarkdown) {
            let existing = self.existing_paths_set();
            let folder = rel_path.rsplit_once('/').map(|(d, _)| d);
            let copy_title = format!("{} (Copy)", vault_file_stem(rel_path));
            let new_path = unique_vault_path(folder, &copy_title, "md.enc", &existing);
            let _write_guard = self.watcher.scoped_write();
            let Ok(src_full) = full_vault_path(&self.config.vault_dir, rel_path) else {
                return;
            };
            match std::fs::read(&src_full) {
                Ok(bytes) => {
                    match write_note_bytes_atomic(&self.config.vault_dir, &new_path, &bytes) {
                        Ok((modified, size)) => {
                            let blob_sha = krono_core::hash::git_blob_sha1(&bytes);
                            if let Err(e) = self.index.upsert_encrypted_note(
                                &new_path,
                                vault_file_stem(&new_path),
                                modified,
                                size,
                                &blob_sha,
                            ) {
                                eprintln!("index upsert_encrypted_note({new_path}) error: {e}");
                                self.push_toast(e, ToastKind::Error);
                            }
                            self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                        }
                        Err(e) => self.push_toast(e, ToastKind::Error),
                    }
                }
                Err(e) => self.push_toast(format!("read encrypted note: {e}"), ToastKind::Error),
            }
            return;
        }
        let existing = self.existing_paths_set();
        if VaultFileKind::from_path(rel_path) == Some(VaultFileKind::Canvas) {
            if self.active_canvas.dirty && self.active_canvas.path.as_deref() == Some(rel_path) {
                self.save_current_canvas();
            }
            let _write_guard = self.watcher.scoped_write();
            match duplicate_canvas(&self.config.vault_dir, rel_path, &existing) {
                Ok((new_path, doc, modified, size)) => {
                    let _ = self.index.upsert_canvas(&new_path, &doc, modified, size);
                    self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                    self.open_canvas(&new_path);
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
            return;
        }
        if matches!(
            VaultFileKind::from_path(rel_path),
            Some(VaultFileKind::Board | VaultFileKind::Table)
        ) {
            if self.active_collection.dirty
                && self.active_collection.path.as_deref() == Some(rel_path)
            {
                self.save_current_collection();
            }
            let _write_guard = self.watcher.scoped_write();
            match duplicate_collection(&self.config.vault_dir, rel_path, &existing) {
                Ok((new_path, doc, modified, size, kind)) => {
                    let _ = self
                        .index
                        .upsert_collection(&new_path, kind, &doc, modified, size);
                    self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                    self.open_collection(&new_path);
                }
                Err(e) => self.push_toast(e, ToastKind::Error),
            }
            return;
        }

        if self.note.dirty && self.note.selected_path.as_deref() == Some(rel_path) {
            self.save_current_note();
        }
        let _write_guard = self.watcher.scoped_write();
        match duplicate_note(&self.config.vault_dir, rel_path, &existing) {
            Ok((new_path, doc, modified, size)) => {
                let _ = self.index.upsert_note(&new_path, &doc, modified, size);
                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                self.open_note(&new_path);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn perform_delete(&mut self, rel_path: &str) {
        let kind = VaultFileKind::from_path(rel_path);
        let is_collection = matches!(kind, Some(VaultFileKind::Board | VaultFileKind::Table));
        let is_canvas = kind == Some(VaultFileKind::Canvas);
        let is_storyboard = kind == Some(VaultFileKind::Storyboard);
        let _write_guard = self.watcher.scoped_write();
        match delete_note(&self.config.vault_dir, rel_path) {
            Ok(()) => {
                let target = if is_storyboard {
                    if let Err(e) = self.index.remove_collection(rel_path) {
                        eprintln!("index remove_collection({rel_path}) error: {e}");
                        self.push_toast(e, ToastKind::Error);
                    }
                    self.active_storyboard.library_cache.remove(rel_path);
                    NavTarget::Storyboard(rel_path.to_string())
                } else if is_canvas {
                    let _ = self.index.remove_collection(rel_path);
                    NavTarget::Canvas(rel_path.to_string())
                } else if is_collection {
                    let _ = self.index.remove_collection(rel_path);
                    NavTarget::Collection(rel_path.to_string())
                } else {
                    let _ = self.index.remove_note(rel_path);
                    NavTarget::Note(rel_path.to_string())
                };
                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                self.close_tab_and_update_view(&target);
                if let Some(key) = nav_target_key(&target) {
                    let before_pins = self.config.pinned_tabs.len();
                    let before_hist = self.config.recent_history.len();
                    self.config.pinned_tabs.retain(|k| k != &key);
                    self.config.recent_history.retain(|k| k != &key);
                    if self.config.pinned_tabs.len() != before_pins
                        || self.config.recent_history.len() != before_hist
                    {
                        let _ = self.config.save();
                    }
                }
                self.nav.history.retain(|t| match t {
                    NavTarget::Note(p)
                    | NavTarget::Collection(p)
                    | NavTarget::Canvas(p)
                    | NavTarget::Storyboard(p) => p != rel_path,
                    NavTarget::View(_) => true,
                });
                if self.nav.cursor >= self.nav.history.len() {
                    self.nav.cursor = self.nav.history.len().saturating_sub(1);
                }

                let s = strings(self.config.language);
                self.push_toast(s.toast_moved_to_trash, ToastKind::Info);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn delete_folder(&mut self, folder: &str) {
        let _ = self.flush_unsaved_documents();
        let _write_guard = self.watcher.scoped_write();
        match delete_vault_folder(&self.config.vault_dir, folder) {
            Ok(removed) => {
                let prefix = format!("{folder}/");
                let mut active_removed = false;
                for (path, kind) in &removed {
                    match kind {
                        VaultFileKind::Markdown | VaultFileKind::EncryptedMarkdown => {
                            let _ = self.index.remove_note(path);
                            self.nav
                                .recent_tabs
                                .retain(|t| !matches!(t, NavTarget::Note(p) if p == path));
                            if self.note.selected_path.as_deref() == Some(path.as_str()) {
                                active_removed = true;
                            }
                        }
                        VaultFileKind::Board
                        | VaultFileKind::Table
                        | VaultFileKind::Canvas
                        | VaultFileKind::Storyboard
                        | VaultFileKind::EnglishVocab => {
                            let _ = self.index.remove_collection(path);
                            self.nav.recent_tabs.retain(|t| {
                                !matches!(
                                    t,
                                    NavTarget::Collection(p)
                                        | NavTarget::Canvas(p)
                                        | NavTarget::Storyboard(p)
                                        if p == path
                                )
                            });
                            if self.active_collection.path.as_deref() == Some(path.as_str())
                                || self.active_canvas.path.as_deref() == Some(path.as_str())
                                || self.active_storyboard.path.as_deref() == Some(path.as_str())
                            {
                                active_removed = true;
                            }
                        }
                        VaultFileKind::Asset => {
                            let _ = self.index.remove_asset(path);
                        }
                    }
                    self.config.recent_history.retain(|k| {
                        nav_target_from_key(k)
                            .and_then(|t| match t {
                                NavTarget::Note(p)
                                | NavTarget::Collection(p)
                                | NavTarget::Canvas(p)
                                | NavTarget::Storyboard(p) => Some(p),
                                NavTarget::View(_) => None,
                            })
                            .is_none_or(|p| p != *path)
                    });
                    self.config.pinned_tabs.retain(|k| {
                        nav_target_from_key(k)
                            .and_then(|t| match t {
                                NavTarget::Note(p)
                                | NavTarget::Collection(p)
                                | NavTarget::Canvas(p)
                                | NavTarget::Storyboard(p) => Some(p),
                                NavTarget::View(_) => None,
                            })
                            .is_none_or(|p| p != *path)
                    });
                }

                self.sidebar
                    .expanded_folders
                    .retain(|f| f != folder && !f.starts_with(&prefix));
                self.config
                    .pinned_folders
                    .retain(|f| f != folder && !f.starts_with(&prefix));
                self.config
                    .folder_order
                    .retain(|f| f != folder && !f.starts_with(&prefix));

                self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
                if self.nav.recent_tabs.is_empty() || active_removed {
                    if let Some(next) = self.nav.recent_tabs.last().cloned() {
                        self.navigate_to_target(next, false);
                    } else {
                        self.enter_empty_state();
                    }
                }
                self.persist_open_tabs_state();

                let s = strings(self.config.language);
                self.push_toast(s.toast_folder_deleted, ToastKind::Info);
            }
            Err(e) => self.push_toast(e, ToastKind::Error),
        }
    }

    pub(super) fn switch_vault(&mut self, new_dir_str: &str) {
        if new_dir_str.is_empty() {
            return;
        }
        if self.sync_worker.is_busy() {
            self.push_toast_with_key(
                strings(self.config.language).toast_vault_switch_sync_busy,
                ToastKind::Error,
                "vault_switch_sync_busy",
                None,
            );
            return;
        }
        if !self.flush_unsaved_documents().is_ok() {
            self.push_toast_with_key(
                strings(self.config.language).toast_action_blocked_unsaved,
                ToastKind::Error,
                "action_blocked_unsaved",
                None,
            );
            return;
        }
        let new_dir = PathBuf::from(new_dir_str);
        if let Err(e) = ensure_starter_vault(&new_dir, self.config.language) {
            self.push_toast(e, ToastKind::Error);
            return;
        }
        let _ = migrate_diary_hierarchy(&new_dir, self.config.language);
        let (mut new_idx, recovered) = match VaultIndex::open_or_recover(&new_dir) {
            Ok(v) => v,
            Err(e) => {
                self.push_toast(e, ToastKind::Error);
                return;
            }
        };
        if let Err(e) = new_idx.sync_from_disk(&new_dir) {
            eprintln!("index sync_from_disk error: {e}");
            self.push_toast(e, ToastKind::Error);
        }
        self.index = new_idx;
        self.config.vault_dir = new_dir.clone();
        let _ = self.config.save();
        self.settings_ui.vault_draft = new_dir.to_string_lossy().to_string();
        self.cover_cache.set_vault_dir(new_dir.clone());
        self.spellchecker.reload_user_dict(&new_dir);
        self.vault.embedded_notes_cache.clear();
        self.vault.cached_custom_templates = None;
        self.watcher.set_vault_dir(new_dir);
        self.vault_crypto.master_password = None;
        self.vault_crypto.clear_cached_keys();
        self.vault_crypto.locked_note_path = None;
        self.vault_crypto.clear_modal();
        self.close_split();
        self.nav.history.clear();
        self.nav.cursor = 0;
        self.nav.recent_tabs.clear();
        self.history = super::history::HistoryState::default();
        self.active_english = crate::ui::english::state::EnglishHubState::default();
        self.floating_note.close();
        self.sidebar.expanded_folders.clear();
        self.note.selected_path = None;
        self.note.dirty = false;
        self.note.external_conflict = false;
        self.active_collection.path = None;
        self.active_collection.dirty = false;
        self.active_collection.reset_transient();
        self.active_canvas.path = None;
        self.active_canvas.dirty = false;
        self.active_canvas.reset_transient();
        self.active_storyboard.path = None;
        self.active_storyboard.dirty = false;
        self.active_storyboard.reset_transient();
        self.refresh_sync_vault_epoch();
        self.sync_ui.pending_local_sync_reconcile = false;
        self.refresh_last_sync_metadata(None, None);
        if self
            .config
            .is_github_configured(self.settings_ui.has_saved_github_token)
        {
            self.try_reconcile_pending_local_sync();
        }
        self.reload_index_caches();
        if let Some(first) = self.vault.notes.first().map(|n| n.path.clone()) {
            self.open_note(&first);
        }
        let active = self.active_nav_target();
        self.seed_tab_mru(active.as_ref());
        if recovered {
            let s = strings(self.config.language);
            self.push_toast(s.toast_index_recovered, ToastKind::Info);
        } else {
            self.push_toast(
                if self.config.language == Lang::Ru {
                    "Хранилище обновлено"
                } else {
                    "Vault switched"
                },
                ToastKind::Success,
            );
        }
    }

    pub(super) fn move_item_to_folder(&mut self, old_path: &str, target_folder: &str) {
        if !self.ensure_flushed_or_toast() {
            return;
        }
        let existing = self.existing_paths_set();
        let _write_guard = self.watcher.scoped_write();

        let (new_path, kind, modified, size) = match move_vault_file_to_folder(
            &self.config.vault_dir,
            old_path,
            target_folder,
            &existing,
        ) {
            Ok(res) => res,
            Err(e) => {
                self.push_toast(e, ToastKind::Error);
                return;
            }
        };

        if new_path == old_path {
            return;
        }

        match kind {
            VaultFileKind::Markdown => {
                if let Err(e) = self.index.remove_note(old_path) {
                    eprintln!("index remove_note({old_path}) error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
                if let Ok((doc, _, _)) = read_note(&self.config.vault_dir, &new_path) {
                    if let Err(e) = self.index.upsert_note(&new_path, &doc, modified, size) {
                        eprintln!("index upsert_note({new_path}) error: {e}");
                        self.push_toast(e, ToastKind::Error);
                    }
                }
            }
            VaultFileKind::EncryptedMarkdown => {
                if let Err(e) = self.index.remove_note(old_path) {
                    eprintln!("index remove_note({old_path}) error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
                let title = vault_file_stem(&new_path);
                let blob_sha = full_vault_path(&self.config.vault_dir, &new_path)
                    .ok()
                    .and_then(|p| std::fs::read(p).ok())
                    .map(|b| krono_core::hash::git_blob_sha1(&b))
                    .unwrap_or_default();
                if let Err(e) = self
                    .index
                    .upsert_encrypted_note(&new_path, title, modified, size, &blob_sha)
                {
                    eprintln!("index upsert_encrypted_note({new_path}) error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
            }
            VaultFileKind::Board | VaultFileKind::Table => {
                if let Err(e) = self.index.remove_collection(old_path) {
                    eprintln!("index remove_collection({old_path}) error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
                if let Ok((doc, _, _, col_kind)) =
                    read_collection(&self.config.vault_dir, &new_path)
                {
                    if let Err(e) = self
                        .index
                        .upsert_collection(&new_path, col_kind, &doc, modified, size)
                    {
                        eprintln!("index upsert_collection({new_path}) error: {e}");
                        self.push_toast(e, ToastKind::Error);
                    }
                }
                if let Err(e) =
                    rewrite_vault_collection_links(&self.config.vault_dir, &[old_path], &new_path)
                {
                    eprintln!("rewrite_vault_collection_links error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
            }
            VaultFileKind::Canvas => {
                if let Err(e) = self.index.remove_collection(old_path) {
                    eprintln!("index remove_collection({old_path}) error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
                if let Ok((doc, _, _)) = read_canvas(&self.config.vault_dir, &new_path) {
                    if let Err(e) = self.index.upsert_canvas(&new_path, &doc, modified, size) {
                        eprintln!("index upsert_canvas({new_path}) error: {e}");
                        self.push_toast(e, ToastKind::Error);
                    }
                }
                if let Err(e) = rewrite_vault_canvas_links(
                    &self.config.vault_dir,
                    old_path,
                    &new_path,
                    &[old_path],
                    &new_path,
                ) {
                    eprintln!("rewrite_vault_canvas_links error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
            }
            VaultFileKind::Storyboard => {
                if let Err(e) = self.index.remove_collection(old_path) {
                    eprintln!("index remove_collection({old_path}) error: {e}");
                    self.push_toast(e, ToastKind::Error);
                }
                if let Ok((doc, _, _)) = read_storyboard(&self.config.vault_dir, &new_path) {
                    if let Err(e) = self
                        .index
                        .upsert_storyboard(&new_path, &doc, modified, size)
                    {
                        eprintln!("index upsert_storyboard({new_path}) error: {e}");
                        self.push_toast(e, ToastKind::Error);
                    }
                }
                if self.active_storyboard.path.as_deref() == Some(old_path) {
                    self.active_storyboard.path = Some(new_path.clone());
                }
            }
            VaultFileKind::EnglishVocab | VaultFileKind::Asset => return,
        }

        if self.note.selected_path.as_deref() == Some(old_path) {
            self.note.selected_path = Some(new_path.clone());
        }
        if self.active_collection.path.as_deref() == Some(old_path) {
            self.active_collection.path = Some(new_path.clone());
        }
        if self.active_canvas.path.as_deref() == Some(old_path) {
            self.active_canvas.path = Some(new_path.clone());
        }
        self.remap_nav_path(old_path, &new_path);
        if let Some(split_right) = &mut self.split.right {
            match split_right {
                SplitContent::Note(st) if st.path == old_path => st.path = new_path.clone(),
                SplitContent::Collection(st) if st.path.as_deref() == Some(old_path) => {
                    st.path = Some(new_path.clone());
                }
                _ => {}
            }
        }

        self.on_local_commit(LocalCommit::caches(DirtyCaches::ALL));
        self.expand_parents(&new_path);
        self.refresh_document_derivations();
        self.refresh_embedded_boards();

        self.push_toast(format!("→ {new_path}"), ToastKind::Success);
    }
}

impl KronoApp {
    pub(super) fn handle_vault_action(&mut self, ctx: &egui::Context, action: VaultAction) {
        match action {
            VaultAction::MoveItemToFolder {
                path,
                target_folder,
            } => {
                self.move_item_to_folder(&path, &target_folder);
            }
            VaultAction::DeleteFolder(folder) => {
                let clean = folder.trim_end_matches('/');
                if !clean.is_empty() {
                    self.modals.delete_target = Some(format!("{clean}/"));
                }
            }
            VaultAction::OpenCreateModalInFolder(folder) => {
                self.modals.create_modal.open_with(CreateItemKind::Note);
                self.modals.create_modal.folder = folder;
                self.responsive.drawer_sidebar_open = false;
                self.responsive.drawer_inspector_open = false;
            }
            VaultAction::CreateInFolder { folder, kind } => {
                if !folder.is_empty() {
                    self.expand_parents(&format!("{folder}/_"));
                }
                self.modals.create_modal.open_with(kind);
                self.modals.create_modal.folder = folder;
                self.responsive.drawer_sidebar_open = false;
                self.responsive.drawer_inspector_open = false;
            }
            VaultAction::StartCreateSubfolder(parent) => {
                self.modals.create_subfolder_parent = Some(parent);
                self.modals.create_subfolder_draft.clear();
                self.responsive.drawer_sidebar_open = false;
                self.responsive.drawer_inspector_open = false;
            }
            VaultAction::RefreshAssetAudit => {
                self.refresh_asset_audit();
            }
            VaultAction::DeleteUnusedAssets => {
                self.delete_unused_assets();
            }
            VaultAction::DeleteSingleAsset(rel) => {
                self.delete_single_asset(&rel);
            }
            VaultAction::StartRename(path) => {
                let current_title = self
                    .vault
                    .notes
                    .iter()
                    .find(|n| n.path == path)
                    .map(|n| n.title.clone())
                    .or_else(|| {
                        self.vault
                            .collections
                            .iter()
                            .find(|c| c.path == path)
                            .map(|c| c.title.clone())
                    })
                    .unwrap_or_else(|| path.clone());
                self.modals.rename_draft = current_title;
                self.modals.rename_target = Some(path);
            }
            VaultAction::DuplicateNote(path) => self.perform_duplicate(&path),
            VaultAction::RequestDelete(path) => self.modals.delete_target = Some(path),
            VaultAction::ToggleFolder(folder) => {
                if !self.sidebar.expanded_folders.remove(&folder) {
                    self.sidebar.expanded_folders.insert(folder);
                }
            }
            VaultAction::ApplyVaultDir(dir) => self.switch_vault(&dir),
            VaultAction::OpenVaultFolder => {
                if let Err(e) = open_in_file_manager(&self.config.vault_dir) {
                    self.push_toast(e, ToastKind::Error);
                }
            }
            VaultAction::RebuildIndex => {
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
            VaultAction::TogglePin(path) => {
                self.toggle_pin(&path);
            }
            VaultAction::ExternalReloadFromDisk => {
                if let Some(path) = self.note.selected_path.clone() {
                    self.force_reload_current_note(&path);
                }
            }
            VaultAction::ExternalKeepMine => {
                let _ = self.save_current_note_guarded(false, true);
            }
            VaultAction::ExternalSaveConflictCopy => {
                self.save_external_conflict_copy();
            }
            VaultAction::OpenGlobalReplace => {
                self.open_global_replace_modal();
            }
            VaultAction::OpenTagRename(tag_opt) => {
                self.open_tag_rename_modal(tag_opt);
            }
            VaultAction::TogglePinFolder(folder_path) => {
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
            VaultAction::CollapseAllFolders => {
                self.sidebar.expanded_folders.clear();
            }
            VaultAction::ReorderFolderRelative {
                parent_prefix,
                folder_path,
                target_folder,
                place_after,
            } => {
                self.reorder_folder_relative(
                    &parent_prefix,
                    &folder_path,
                    &target_folder,
                    place_after,
                );
            }
            VaultAction::MoveFolderToFolder {
                src_folder,
                dest_parent,
            } => {
                self.move_folder_to_folder(&src_folder, &dest_parent);
            }
            VaultAction::ExportNoteHtml => {
                self.export_current_note_html(ctx);
            }
            VaultAction::ExportNotePdf => {
                self.export_current_note_pdf(ctx);
            }
            VaultAction::ExportNoteAsPdf(path) => self.export_note_pdf(ctx, &path),
            VaultAction::ExportNoteAsMarkdown(path) => self.export_note_markdown(ctx, &path),
            VaultAction::SaveVaultMapLayout => {
                let _guard = self.watcher.scoped_write();
                if let Err(e) = crate::storage::vault::save_vault_map_layout(
                    &self.config.vault_dir,
                    &self.vault_map.folder_offsets,
                ) {
                    self.push_toast(e, ToastKind::Error);
                } else {
                    self.on_local_commit(LocalCommit::caches(DirtyCaches::SYNC));
                }
            }
        }
    }
}
