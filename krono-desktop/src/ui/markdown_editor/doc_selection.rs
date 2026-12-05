//! Selection that spans the chunked editor: text chunks, images and live tables are separate
//! egui widgets, so a doc-wide range is tracked here and painted per chunk.
//!
//! All offsets in this module are **char** offsets into the note body (never bytes): the body is
//! full of Cyrillic, and chunk offsets come from `chunk_char_offset`.

use crate::ui::markdown_assist::char_to_byte;
use eframe::egui;
use eframe::egui::{Pos2, Rect};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DocSelection {
    pub anchor: usize,
    pub head: usize,
}

impl DocSelection {
    pub fn new(anchor: usize, head: usize) -> Self {
        Self { anchor, head }
    }

    pub fn range(&self) -> (usize, usize) {
        if self.anchor <= self.head {
            (self.anchor, self.head)
        } else {
            (self.head, self.anchor)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.anchor == self.head
    }

    pub fn clamped(self, total_chars: usize) -> Self {
        Self {
            anchor: self.anchor.min(total_chars),
            head: self.head.min(total_chars),
        }
    }

    /// True when this selection intersects `[start, end)`.
    pub fn covers(&self, start: usize, end: usize) -> bool {
        let (a, b) = self.range();
        a < end && start < b
    }
}

pub fn doc_selection_id(doc_editor_id: egui::Id) -> egui::Id {
    doc_editor_id.with("doc_selection")
}

pub fn doc_selection(ctx: &egui::Context, doc_editor_id: egui::Id) -> Option<DocSelection> {
    ctx.data(|d| d.get_temp::<DocSelection>(doc_selection_id(doc_editor_id)))
}

pub fn set_doc_selection(ctx: &egui::Context, doc_editor_id: egui::Id, sel: DocSelection) {
    ctx.data_mut(|d| d.insert_temp(doc_selection_id(doc_editor_id), sel));
}

pub fn clear_doc_selection(ctx: &egui::Context, doc_editor_id: egui::Id) {
    ctx.data_mut(|d| d.remove::<DocSelection>(doc_selection_id(doc_editor_id)));
}

/// Byte range for a char range, or `None` when the range is outside the body.
pub fn char_span_bytes(body: &str, a: usize, b: usize) -> Option<(usize, usize)> {
    if a > b {
        return None;
    }
    let total = body.chars().count();
    if b > total {
        return None;
    }
    Some((char_to_byte(body, a), char_to_byte(body, b)))
}

pub fn selection_text(body: &str, a: usize, b: usize) -> String {
    char_span_bytes(body, a, b)
        .and_then(|(bs, be)| body.get(bs..be))
        .unwrap_or("")
        .to_string()
}

/// Replaces `[a, b)` with `replacement`, returning the caret char offset after the edit.
pub fn replace_char_span(
    body: &mut String,
    a: usize,
    b: usize,
    replacement: &str,
) -> Option<usize> {
    let (bs, be) = char_span_bytes(body, a, b)?;
    body.replace_range(bs..be, replacement);
    Some(a + replacement.chars().count())
}

/// One rendered body block, used for pointer hit-testing across chunks and live blocks.
#[derive(Clone)]
pub enum SegHit {
    Text {
        char_start: usize,
        char_end: usize,
        rect: Rect,
        editor_id: egui::Id,
        galley: Arc<egui::Galley>,
        galley_pos: Pos2,
    },
    Block {
        char_start: usize,
        char_end: usize,
        rect: Rect,
    },
}

impl SegHit {
    pub fn char_span(&self) -> (usize, usize) {
        match self {
            SegHit::Text {
                char_start,
                char_end,
                ..
            }
            | SegHit::Block {
                char_start,
                char_end,
                ..
            } => (*char_start, *char_end),
        }
    }

    pub fn rect(&self) -> Rect {
        match self {
            SegHit::Text { rect, .. } | SegHit::Block { rect, .. } => *rect,
        }
    }
}

pub fn caret_in_hit(hit: &SegHit, pos: Pos2) -> usize {
    match hit {
        SegHit::Text {
            char_start,
            char_end,
            galley,
            galley_pos,
            ..
        } => {
            let cc = galley.cursor_from_pos(pos - *galley_pos);
            (char_start + cc.index.0).min(*char_end)
        }
        SegHit::Block {
            char_start,
            char_end,
            rect,
        } => {
            if pos.y < rect.center().y {
                *char_start
            } else {
                *char_end
            }
        }
    }
}

/// Char offset nearest to `pos`: exact rect hit first, then the vertically closest block.
pub fn hit_char_at(hits: &[SegHit], pos: Pos2) -> Option<usize> {
    if hits.is_empty() {
        return None;
    }
    if let Some(hit) = hits.iter().find(|h| h.rect().contains(pos)) {
        return Some(caret_in_hit(hit, pos));
    }
    let nearest = hits.iter().min_by(|a, b| {
        (a.rect().center().y - pos.y)
            .abs()
            .total_cmp(&(b.rect().center().y - pos.y).abs())
    })?;
    let r = nearest.rect();
    let clamped = Pos2::new(
        pos.x.clamp(r.left(), r.right()),
        pos.y.clamp(r.top(), r.bottom()),
    );
    Some(caret_in_hit(nearest, clamped))
}

pub fn segment_index_at(hits: &[SegHit], char_pos: usize) -> Option<usize> {
    hits.iter().position(|h| {
        let (s, e) = h.char_span();
        char_pos >= s && char_pos < e
    })
}

/// True when `a..b` cannot be handled by a single `TextEdit` widget.
pub fn spans_segments(hits: &[SegHit], a: usize, b: usize) -> bool {
    match (segment_index_at(hits, a), segment_index_at(hits, b)) {
        (Some(x), Some(y)) => x != y,
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn range_normalizes_direction() {
        assert_eq!(DocSelection::new(9, 3).range(), (3, 9));
        assert_eq!(DocSelection::new(3, 9).range(), (3, 9));
        assert!(DocSelection::new(4, 4).is_empty());
    }

    #[test]
    fn covers_is_half_open() {
        let sel = DocSelection::new(5, 12);
        assert!(sel.covers(5, 6));
        assert!(sel.covers(11, 12));
        assert!(!sel.covers(0, 5));
        assert!(!sel.covers(12, 20));
        assert!(sel.covers(2, 30));
    }

    #[test]
    fn cyrillic_char_offsets_are_not_bytes() {
        let body = "Привет, мир";
        assert_eq!(selection_text(body, 0, 6), "Привет");
        assert_eq!(char_span_bytes(body, 0, 6), Some((0, 12)));
    }

    #[test]
    fn replace_span_cuts_text_and_image_markdown() {
        let mut body = "До ![кот](cat.png) после".to_string();
        // The whole image markdown spans chars 3..18 (2 + 3 + 10).
        let caret = replace_char_span(&mut body, 0, 18, "").unwrap();
        assert_eq!(body, " после");
        assert_eq!(caret, 0);
    }

    #[test]
    fn replace_span_rejects_out_of_bounds() {
        let mut body = "abc".to_string();
        assert_eq!(replace_char_span(&mut body, 0, 4, "x"), None);
        assert_eq!(replace_char_span(&mut body, 3, 1, "x"), None);
        assert_eq!(body, "abc");
    }

    #[test]
    fn spans_segments_detects_crossing_blocks() {
        let hits = vec![
            SegHit::Block {
                char_start: 0,
                char_end: 5,
                rect: Rect::from_min_max(Pos2::new(0.0, 0.0), Pos2::new(10.0, 10.0)),
            },
            SegHit::Block {
                char_start: 5,
                char_end: 10,
                rect: Rect::from_min_max(Pos2::new(0.0, 20.0), Pos2::new(10.0, 30.0)),
            },
        ];
        assert!(!spans_segments(&hits, 0, 4));
        assert!(spans_segments(&hits, 4, 6));
        assert!(spans_segments(&hits, 0, 99));
    }

    #[test]
    fn block_hit_picks_nearest_edge() {
        let hit = SegHit::Block {
            char_start: 3,
            char_end: 8,
            rect: Rect::from_min_max(Pos2::new(0.0, 10.0), Pos2::new(10.0, 30.0)),
        };
        assert_eq!(caret_in_hit(&hit, Pos2::new(5.0, 12.0)), 3);
        assert_eq!(caret_in_hit(&hit, Pos2::new(5.0, 28.0)), 8);
    }

    #[test]
    fn selection_span_includes_image_markdown() {
        let body = "до\n\n![кот](cat.png)\n\nпосле";
        let total = body.chars().count();
        let text = selection_text(body, 0, total);
        assert!(text.contains("![кот](cat.png)"));
        let mut cut = body.to_string();
        assert_eq!(replace_char_span(&mut cut, 0, total, "").unwrap(), 0);
        assert_eq!(cut, "");
    }

    #[test]
    fn clamped_limits_both_ends() {
        let sel = DocSelection::new(40, 2).clamped(10);
        assert_eq!(sel, DocSelection::new(10, 2));
    }
}
