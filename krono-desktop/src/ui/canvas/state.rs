use crate::ui::markdown_preview::EmbeddedNoteData;
use crate::ui::viewport_2d::Viewport2D;
use eframe::egui::{pos2, Pos2, Vec2};
use krono_core::{
    canvas::{CanvasDoc, CanvasNode, CanvasNodeKind, CanvasSide},
    collection::CollectionDoc,
    daily::SimpleDate,
};
use std::{
    collections::{HashMap, HashSet},
    time::Instant,
};

use super::geometry::{node_world_rect, snap};

pub struct CanvasMarkdownCtx<'a> {
    pub today: SimpleDate,
    pub heading_serif: bool,
    pub resolved_titles: &'a HashSet<String>,
    pub copied_code_hash: Option<u64>,
    pub embedded_boards: &'a HashMap<String, CollectionDoc>,
    pub available_boards: &'a [(String, String)],
    pub embedded_notes: &'a HashMap<String, EmbeddedNoteData>,
}

#[derive(Clone, Debug)]
pub struct DraggingNode {
    pub start_world: Pos2,
    pub orig_positions: Vec<(String, Pos2)>,
}

#[derive(Clone, Debug)]
pub struct ResizingNode {
    pub node_id: String,
    pub start_world: Pos2,
    pub orig_size: Vec2,
}

pub struct CanvasEditorState {
    pub path: Option<String>,
    pub doc: CanvasDoc,
    pub modified: i64,
    pub dirty: bool,
    pub last_edit_at: Option<Instant>,
    pub external_conflict: bool,
    pub viewport: Viewport2D,
    pub needs_fit: bool,
    pub snap_to_grid: bool,
    pub selected_node_id: Option<String>,
    pub selected_node_ids: HashSet<String>,
    pub selected_edge_id: Option<String>,
    pub editing_node_id: Option<String>,
    pub dragging_node: Option<DraggingNode>,
    pub resizing_node: Option<ResizingNode>,
    pub connecting_from: Option<(String, CanvasSide)>,
    pub marquee_mode: bool,
    /// Background drag pans instead of drawing a marquee.
    pub hand_mode: bool,
    pub marquee_start_world: Option<Pos2>,
    pub marquee_current_world: Option<Pos2>,
    pub smart_guides_x: Vec<f32>,
    pub smart_guides_y: Vec<f32>,
    pub pressed_on_empty_bg: bool,
    pub drag_undo_pushed: bool,
    pub undo_stack: Vec<CanvasDoc>,
    pub redo_stack: Vec<CanvasDoc>,
    pub show_minimap: bool,
    pub context_menu_pos: Option<Pos2>,
    pub context_menu_world: Pos2,
    pub context_menu_node: Option<String>,
    pub context_menu_edge: Option<String>,
    pub file_picker_open: bool,
    pub file_picker_world: Option<Pos2>,
    pub file_picker_query: String,
    pub convert_card_modal: Option<(String, String)>,
    pub edge_label_draft: String,
    pub search_open: bool,
    pub search_query: String,
    pub focus_edge_label_next: bool,
    /// Note ids whose saved `scroll_y` must be applied on the next frame only.
    pub pending_scroll_restore: HashSet<String>,
}

impl Default for CanvasEditorState {
    fn default() -> Self {
        Self {
            path: None,
            doc: CanvasDoc::default(),
            modified: 0,
            dirty: false,
            last_edit_at: None,
            external_conflict: false,
            viewport: Viewport2D::default(),
            needs_fit: true,
            snap_to_grid: true,
            selected_node_id: None,
            selected_node_ids: HashSet::new(),
            selected_edge_id: None,
            editing_node_id: None,
            dragging_node: None,
            resizing_node: None,
            connecting_from: None,
            marquee_mode: false,
            hand_mode: false,
            marquee_start_world: None,
            marquee_current_world: None,
            smart_guides_x: Vec::new(),
            smart_guides_y: Vec::new(),
            pressed_on_empty_bg: false,
            drag_undo_pushed: false,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            show_minimap: true,
            context_menu_pos: None,
            context_menu_world: Pos2::ZERO,
            context_menu_node: None,
            context_menu_edge: None,
            file_picker_open: false,
            file_picker_world: None,
            file_picker_query: String::new(),
            convert_card_modal: None,
            edge_label_draft: String::new(),
            search_open: false,
            search_query: String::new(),
            focus_edge_label_next: false,
            pending_scroll_restore: HashSet::new(),
        }
    }
}

impl CanvasEditorState {
    pub fn reset_transient(&mut self) {
        self.external_conflict = false;
        self.needs_fit = true;
        self.selected_node_id = None;
        self.selected_node_ids.clear();
        self.selected_edge_id = None;
        self.editing_node_id = None;
        self.dragging_node = None;
        self.resizing_node = None;
        self.connecting_from = None;
        self.marquee_mode = false;
        self.marquee_start_world = None;
        self.marquee_current_world = None;
        self.smart_guides_x.clear();
        self.smart_guides_y.clear();
        self.pressed_on_empty_bg = false;
        self.drag_undo_pushed = false;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.context_menu_pos = None;
        self.context_menu_node = None;
        self.context_menu_edge = None;
        self.file_picker_open = false;
        self.file_picker_world = None;
        self.file_picker_query.clear();
        self.convert_card_modal = None;
        self.edge_label_draft.clear();
        self.search_open = false;
        self.search_query.clear();
        self.focus_edge_label_next = false;
        self.pending_scroll_restore.clear();
    }

    /// Queues a one-shot scroll restore for note cards that were scrolled before.
    pub fn queue_scroll_restore(&mut self) {
        self.pending_scroll_restore = self
            .doc
            .nodes
            .iter()
            .filter(|n| n.scroll_y.abs() > 0.5)
            .map(|n| n.id.clone())
            .collect();
    }

    pub fn push_undo(&mut self) {
        if self.undo_stack.last().is_some_and(|top| *top == self.doc) {
            return;
        }
        if self.undo_stack.len() >= 50 {
            self.undo_stack.remove(0);
        }
        self.undo_stack.push(self.doc.clone());
        self.redo_stack.clear();
    }

    pub fn undo(&mut self) -> bool {
        let Some(prev) = self.undo_stack.pop() else {
            return false;
        };
        self.redo_stack.push(self.doc.clone());
        self.doc = prev;
        self.reconcile_selection_after_doc_replace();
        true
    }

    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop() else {
            return false;
        };
        self.undo_stack.push(self.doc.clone());
        self.doc = next;
        self.reconcile_selection_after_doc_replace();
        true
    }

    pub fn select_single_node(&mut self, id: String) {
        self.selected_node_ids.clear();
        self.selected_node_ids.insert(id.clone());
        self.selected_node_id = Some(id);
        self.selected_edge_id = None;
    }

    pub fn toggle_node_selection(&mut self, id: String) {
        if self.selected_node_ids.contains(&id) {
            self.selected_node_ids.remove(&id);
            if self.selected_node_id.as_deref() == Some(id.as_str()) {
                self.selected_node_id = self.selected_node_ids.iter().next().cloned();
            }
        } else {
            self.selected_node_ids.insert(id.clone());
            self.selected_node_id = Some(id);
        }
        self.selected_edge_id = None;
    }

    pub fn clear_selection(&mut self) {
        self.selected_node_id = None;
        self.selected_node_ids.clear();
        self.selected_edge_id = None;
    }

    pub fn select_single_edge(&mut self, id: String) {
        self.selected_node_ids.clear();
        self.selected_node_id = None;
        self.selected_edge_id = Some(id);
    }

    pub fn is_node_selected(&self, id: &str) -> bool {
        self.selected_node_id.as_deref() == Some(id) || self.selected_node_ids.contains(id)
    }

    pub fn selected_node_ids_vec(&self) -> Vec<String> {
        let mut out = Vec::new();
        for n in &self.doc.nodes {
            if self.is_node_selected(&n.id) {
                out.push(n.id.clone());
            }
        }
        out
    }

    pub fn align_selected_left(&mut self) -> bool {
        let ids: HashSet<String> = self.selected_node_ids_vec().into_iter().collect();
        if ids.len() < 2 {
            return false;
        }
        let min_x = self
            .doc
            .nodes
            .iter()
            .filter(|n| ids.contains(&n.id))
            .map(|n| n.x)
            .fold(f32::INFINITY, f32::min);
        if !min_x.is_finite() {
            return false;
        }
        let any_diff = self
            .doc
            .nodes
            .iter()
            .filter(|n| ids.contains(&n.id))
            .any(|n| (n.x - min_x).abs() > 0.5);
        if !any_diff {
            return false;
        }
        self.push_undo();
        for n in &mut self.doc.nodes {
            if ids.contains(&n.id) {
                n.x = min_x;
            }
        }
        true
    }

    pub fn align_selected_top(&mut self) -> bool {
        let ids: HashSet<String> = self.selected_node_ids_vec().into_iter().collect();
        if ids.len() < 2 {
            return false;
        }
        let min_y = self
            .doc
            .nodes
            .iter()
            .filter(|n| ids.contains(&n.id))
            .map(|n| n.y)
            .fold(f32::INFINITY, f32::min);
        if !min_y.is_finite() {
            return false;
        }
        let any_diff = self
            .doc
            .nodes
            .iter()
            .filter(|n| ids.contains(&n.id))
            .any(|n| (n.y - min_y).abs() > 0.5);
        if !any_diff {
            return false;
        }
        self.push_undo();
        for n in &mut self.doc.nodes {
            if ids.contains(&n.id) {
                n.y = min_y;
            }
        }
        true
    }

    pub fn distribute_selected_horizontal(&mut self) -> bool {
        self.distribute_selected(true)
    }

    pub fn distribute_selected_vertical(&mut self) -> bool {
        self.distribute_selected(false)
    }

    fn distribute_selected(&mut self, horizontal: bool) -> bool {
        let ids: HashSet<String> = self.selected_node_ids_vec().into_iter().collect();
        if ids.len() < 3 {
            return false;
        }
        let mut idxs: Vec<usize> = self
            .doc
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| ids.contains(&n.id))
            .map(|(i, _)| i)
            .collect();
        if idxs.len() < 3 {
            return false;
        }

        idxs.sort_by(|&a, &b| {
            let na = &self.doc.nodes[a];
            let nb = &self.doc.nodes[b];
            let (pa, sa) = if horizontal {
                (na.x, na.y)
            } else {
                (na.y, na.x)
            };
            let (pb, sb) = if horizontal {
                (nb.x, nb.y)
            } else {
                (nb.y, nb.x)
            };
            pa.total_cmp(&pb)
                .then_with(|| sa.total_cmp(&sb))
                .then_with(|| na.id.cmp(&nb.id))
        });

        let pos_of = |n: &CanvasNode| if horizontal { n.x } else { n.y };
        let size_of = |n: &CanvasNode| if horizontal { n.width } else { n.height };

        let first = &self.doc.nodes[idxs[0]];
        let last = &self.doc.nodes[idxs[idxs.len() - 1]];
        let first_start = pos_of(first);
        let last_start = pos_of(last);
        let last_end = last_start + size_of(last);
        let total_sizes: f32 = idxs.iter().map(|&i| size_of(&self.doc.nodes[i])).sum();
        let gaps = (idxs.len() - 1) as f32;
        let free_space = last_end - first_start - total_sizes;

        let mut targets: Vec<(usize, f32)> = Vec::with_capacity(idxs.len() - 2);
        if free_space >= 0.0 {
            let gap = free_space / gaps;
            let mut cursor = first_start + size_of(first) + gap;
            for &ni in &idxs[1..idxs.len() - 1] {
                let target = snap(cursor, self.snap_to_grid);
                targets.push((ni, target));
                cursor += size_of(&self.doc.nodes[ni]) + gap;
            }
        } else {
            let step = (last_start - first_start) / gaps;
            for (rank, &ni) in idxs[1..idxs.len() - 1].iter().enumerate() {
                let target = snap(first_start + step * (rank + 1) as f32, self.snap_to_grid);
                targets.push((ni, target));
            }
        }

        let any_diff = targets
            .iter()
            .any(|&(ni, target)| (pos_of(&self.doc.nodes[ni]) - target).abs() > 0.5);
        if !any_diff {
            return false;
        }

        self.push_undo();
        for (ni, target) in targets {
            if horizontal {
                self.doc.nodes[ni].x = target;
            } else {
                self.doc.nodes[ni].y = target;
            }
        }
        true
    }

    fn reconcile_selection_after_doc_replace(&mut self) {
        self.selected_node_ids
            .retain(|nid| self.doc.nodes.iter().any(|n| &n.id == nid));
        if let Some(nid) = &self.selected_node_id {
            if !self.doc.nodes.iter().any(|n| &n.id == nid) {
                self.selected_node_id = self.selected_node_ids.iter().next().cloned();
            }
        }
        if let Some(eid) = &self.selected_edge_id {
            if !self.doc.edges.iter().any(|e| &e.id == eid) {
                self.selected_edge_id = None;
            }
        }
        self.editing_node_id = None;
        self.dragging_node = None;
        self.resizing_node = None;
        self.marquee_start_world = None;
        self.marquee_current_world = None;
    }

    pub fn duplicate_selected(&mut self) -> bool {
        let ids = self.selected_node_ids_vec();
        if ids.is_empty() {
            return false;
        }
        self.push_undo();
        let mut used: HashSet<String> = self.doc.nodes.iter().map(|n| n.id.clone()).collect();
        let mut idx = 1usize;
        let mut new_ids = Vec::new();
        for nid in ids {
            let Some(mut copy) = self.doc.nodes.iter().find(|n| n.id == nid).cloned() else {
                continue;
            };
            let new_id = loop {
                let cand = format!("node_{idx}");
                idx += 1;
                if !used.contains(&cand) {
                    used.insert(cand.clone());
                    break cand;
                }
            };
            copy.id = new_id.clone();
            copy.x += 28.0;
            copy.y += 28.0;
            self.doc.nodes.push(copy);
            new_ids.push(new_id);
        }
        if new_ids.is_empty() {
            return false;
        }
        self.selected_node_ids = new_ids.iter().cloned().collect();
        self.selected_node_id = new_ids.first().cloned();
        self.selected_edge_id = None;
        self.editing_node_id = None;
        true
    }

    pub fn auto_layout(&mut self) -> bool {
        if self.doc.nodes.is_empty() {
            return false;
        }
        self.push_undo();

        let groups: Vec<CanvasNode> = self
            .doc
            .nodes
            .iter()
            .filter(|n| n.kind == CanvasNodeKind::Group)
            .cloned()
            .collect();
        let mut children_by_group: Vec<Vec<usize>> = vec![Vec::new(); groups.len()];
        let mut loose: Vec<usize> = Vec::new();

        for (i, n) in self.doc.nodes.iter().enumerate() {
            if n.kind == CanvasNodeKind::Group {
                continue;
            }
            let nc = pos2(n.x + n.width * 0.5, n.y + n.height * 0.5);
            if let Some((gi, _)) = groups
                .iter()
                .enumerate()
                .find(|(_, g)| node_world_rect(g).contains(nc))
            {
                children_by_group[gi].push(i);
            } else {
                loose.push(i);
            }
        }

        // Layout groups along a clean horizontal shelf, moving each group's cards with it
        let mut gx = 0.0_f32;
        let mut max_grp_bottom = 0.0_f32;
        let group_idxs: Vec<usize> = self
            .doc
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, n)| n.kind == CanvasNodeKind::Group)
            .map(|(i, _)| i)
            .collect();
        for (slot, gi) in group_idxs.into_iter().enumerate() {
            let old_x = self.doc.nodes[gi].x;
            let old_y = self.doc.nodes[gi].y;
            let dx = gx - old_x;
            let dy = 0.0 - old_y;
            self.doc.nodes[gi].x += dx;
            self.doc.nodes[gi].y += dy;
            if let Some(ch) = children_by_group.get(slot) {
                for &ci in ch {
                    self.doc.nodes[ci].x += dx;
                    self.doc.nodes[ci].y += dy;
                }
            }
            gx += self.doc.nodes[gi].width + 44.0;
            max_grp_bottom = max_grp_bottom.max(self.doc.nodes[gi].height + 48.0);
        }

        // Layout loose nodes in balanced 3-column grid below groups (or from y=0 if no groups)
        let cols = 3usize.min(loose.len().max(1));
        let mut col_x = 0.0_f32;
        let mut row_y = max_grp_bottom;
        let mut row_max_h = 0.0_f32;
        for (k, &ni) in loose.iter().enumerate() {
            if k > 0 && k % cols == 0 {
                col_x = 0.0;
                row_y += row_max_h + 36.0;
                row_max_h = 0.0;
            }
            self.doc.nodes[ni].x = snap(col_x, self.snap_to_grid);
            self.doc.nodes[ni].y = snap(row_y, self.snap_to_grid);
            col_x += self.doc.nodes[ni].width + 40.0;
            row_max_h = row_max_h.max(self.doc.nodes[ni].height);
        }

        self.needs_fit = true;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_node(id: &str, x: f32, y: f32, width: f32, height: f32) -> CanvasNode {
        CanvasNode {
            id: id.into(),
            kind: CanvasNodeKind::Text,
            x,
            y,
            width,
            height,
            scroll_y: 0.0,
            color: None,
            text: Some(id.into()),
            file: None,
            subpath: None,
            url: None,
            label: None,
        }
    }

    #[test]
    fn distribute_selected_evenly_spaces_three_or_more_nodes_and_ignores_two() {
        let mut state = CanvasEditorState {
            snap_to_grid: false,
            ..Default::default()
        };
        state.doc.nodes = vec![
            test_node("a", 0.0, 0.0, 100.0, 80.0),
            test_node("b", 110.0, 300.0, 100.0, 80.0),
            test_node("c", 500.0, 400.0, 100.0, 80.0),
        ];

        // 2 selected nodes -> ignored
        state.selected_node_ids = ["a".into(), "b".into()].into_iter().collect();
        assert!(!state.distribute_selected_horizontal());
        assert!(!state.distribute_selected_vertical());

        // 3 selected nodes -> horizontal distribution (0..600 total, 300 widths -> gap=150 -> b.x=250)
        state.selected_node_ids = ["a".into(), "b".into(), "c".into()].into_iter().collect();
        assert!(state.distribute_selected_horizontal());
        assert!((state.doc.nodes[1].x - 250.0).abs() < 0.01);
        assert_eq!(state.undo_stack.len(), 1);

        // Vertical distribution (0..480 total, 240 heights -> gap=120 -> b.y=200)
        assert!(state.distribute_selected_vertical());
        assert!((state.doc.nodes[1].y - 200.0).abs() < 0.01);
        assert_eq!(state.undo_stack.len(), 2);

        // Idempotent when already distributed
        assert!(!state.distribute_selected_horizontal());
        assert!(!state.distribute_selected_vertical());
    }

    #[test]
    fn select_single_node_and_edge_clear_multi_selection() {
        let mut state = CanvasEditorState {
            selected_node_ids: ["a".into(), "b".into()].into_iter().collect(),
            ..Default::default()
        };

        state.select_single_node("c".into());
        assert_eq!(state.selected_node_ids.len(), 1);
        assert!(state.selected_node_ids.contains("c"));
        assert_eq!(state.selected_node_id.as_deref(), Some("c"));
        assert!(state.selected_edge_id.is_none());

        state.selected_node_ids = ["a".into(), "b".into()].into_iter().collect();
        state.select_single_edge("e1".into());
        assert!(state.selected_node_ids.is_empty());
        assert!(state.selected_node_id.is_none());
        assert_eq!(state.selected_edge_id.as_deref(), Some("e1"));
    }
}
