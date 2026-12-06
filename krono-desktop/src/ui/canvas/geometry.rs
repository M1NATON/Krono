use crate::ui::theme::ThemePalette;
use eframe::egui::{self, pos2, vec2, Color32, FontId, Pos2, Rect, Stroke, Vec2};
use krono_core::{
    canvas::{CanvasDoc, CanvasEdgeStyle, CanvasNode, CanvasSide},
    collection::ColorToken,
};

pub(super) const PALETTE_SWATCHES: [(&str, ColorToken); 6] = [
    ("1", ColorToken::Rose),
    ("2", ColorToken::Coral),
    ("3", ColorToken::Amber),
    ("4", ColorToken::Green),
    ("5", ColorToken::Teal),
    ("6", ColorToken::Violet),
];

/// Body text base size at zoom 1.0.
pub(super) const TEXT_BASE_PX: f32 = 15.0;
/// Below this zoom (or when scaled size drops below `TEXT_MIN_SCALED_PX`), cards use compact readable LOD.
pub(super) const TEXT_LOD_ZOOM: f32 = 0.50;
pub(super) const TEXT_MIN_SCALED_PX: f32 = 8.5;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum TextLod {
    /// Proportional multi-line body, still readable.
    Full { px: f32 },
    /// Fixed readable screen-space text, wrapped over the card height.
    Compact { px: f32 },
}

pub(super) fn text_lod(zoom: f32) -> TextLod {
    let scaled = TEXT_BASE_PX * zoom;
    if zoom >= TEXT_LOD_ZOOM && scaled >= TEXT_MIN_SCALED_PX {
        TextLod::Full {
            px: scaled.clamp(TEXT_MIN_SCALED_PX, 24.0),
        }
    } else {
        TextLod::Compact {
            px: (11.5 + zoom * 2.0).clamp(11.5, 12.5),
        }
    }
}

/// One-line layout with an ellipsis, bounded by `max_width`.
pub(super) fn truncated_line_job(
    text: String,
    font: FontId,
    color: Color32,
    max_width: f32,
) -> egui::text::LayoutJob {
    let mut job = egui::text::LayoutJob::single_section(
        text,
        egui::TextFormat {
            font_id: font,
            color,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_width.max(16.0),
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    job
}

pub(super) fn parse_hex_color(raw: &str) -> Option<Color32> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(Color32::from_rgb(r, g, b))
}

pub(super) fn canvas_accent_color(p: &ThemePalette, color: Option<&str>) -> Option<Color32> {
    let raw = color?.trim();
    if let Some((_, tok)) = PALETTE_SWATCHES.iter().find(|(k, _)| *k == raw) {
        return Some(p.token_colors(*tok).1);
    }
    parse_hex_color(raw)
}

pub(super) fn snap(v: f32, enabled: bool) -> f32 {
    if enabled {
        (v / 20.0).round() * 20.0
    } else {
        v
    }
}

pub(super) fn node_world_rect(n: &CanvasNode) -> Rect {
    Rect::from_min_size(pos2(n.x, n.y), vec2(n.width.max(120.0), n.height.max(64.0)))
}

pub(super) fn port_world_pos(n: &CanvasNode, side: CanvasSide) -> Pos2 {
    let r = node_world_rect(n);
    match side {
        CanvasSide::Top => pos2(r.center().x, r.top()),
        CanvasSide::Right => pos2(r.right(), r.center().y),
        CanvasSide::Bottom => pos2(r.center().x, r.bottom()),
        CanvasSide::Left => pos2(r.left(), r.center().y),
    }
}

pub(super) fn side_tangent(side: CanvasSide) -> Vec2 {
    match side {
        CanvasSide::Top => vec2(0.0, -1.0),
        CanvasSide::Right => vec2(1.0, 0.0),
        CanvasSide::Bottom => vec2(0.0, 1.0),
        CanvasSide::Left => vec2(-1.0, 0.0),
    }
}

pub(super) fn opposite_side(side: CanvasSide) -> CanvasSide {
    match side {
        CanvasSide::Top => CanvasSide::Bottom,
        CanvasSide::Right => CanvasSide::Left,
        CanvasSide::Bottom => CanvasSide::Top,
        CanvasSide::Left => CanvasSide::Right,
    }
}

pub(super) fn choose_best_sides(a: &CanvasNode, b: &CanvasNode) -> (CanvasSide, CanvasSide) {
    let ca = node_world_rect(a).center();
    let cb = node_world_rect(b).center();
    let dx = cb.x - ca.x;
    let dy = cb.y - ca.y;
    if dx.abs() >= dy.abs() {
        if dx >= 0.0 {
            (CanvasSide::Right, CanvasSide::Left)
        } else {
            (CanvasSide::Left, CanvasSide::Right)
        }
    } else if dy >= 0.0 {
        (CanvasSide::Bottom, CanvasSide::Top)
    } else {
        (CanvasSide::Top, CanvasSide::Bottom)
    }
}

/// Screen-space rectangle for a card created by a `+` handle on `side`.
pub(super) fn plus_target_rect(rect: Rect, side: CanvasSide, gap: f32, size: Vec2) -> Rect {
    let c = rect.center();
    let center = match side {
        CanvasSide::Top => pos2(c.x, rect.top() - gap - size.y * 0.5),
        CanvasSide::Bottom => pos2(c.x, rect.bottom() + gap + size.y * 0.5),
        CanvasSide::Left => pos2(rect.left() - gap - size.x * 0.5, c.y),
        CanvasSide::Right => pos2(rect.right() + gap + size.x * 0.5, c.y),
    };
    Rect::from_center_size(center, size)
}

pub(super) fn sample_cubic_bezier(
    p0: Pos2,
    c1: Pos2,
    c2: Pos2,
    p3: Pos2,
    steps: usize,
) -> Vec<Pos2> {
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = (i as f32) / (steps as f32);
        let u = 1.0 - t;
        let uu = u * u;
        let tt = t * t;
        let x = uu * u * p0.x + 3.0 * uu * t * c1.x + 3.0 * u * tt * c2.x + tt * t * p3.x;
        let y = uu * u * p0.y + 3.0 * uu * t * c1.y + 3.0 * u * tt * c2.y + tt * t * p3.y;
        pts.push(pos2(x, y));
    }
    pts
}

fn push_unique(pts: &mut Vec<Pos2>, p: Pos2) {
    if pts.last().is_none_or(|last| last.distance(p) > 0.01) {
        pts.push(p);
    }
}

/// Screen-space connector path for an edge. `zoom` only scales the orthogonal stub.
pub(super) fn edge_points_screen(
    from: Pos2,
    from_side: CanvasSide,
    to: Pos2,
    to_side: CanvasSide,
    style: CanvasEdgeStyle,
    zoom: f32,
) -> Vec<Pos2> {
    match style {
        CanvasEdgeStyle::Straight => vec![from, to],
        CanvasEdgeStyle::Curved => {
            let d = (from.distance(to) * 0.42).clamp(36.0, 180.0);
            sample_cubic_bezier(
                from,
                from + side_tangent(from_side) * d,
                to + side_tangent(to_side) * d,
                to,
                24,
            )
        }
        CanvasEdgeStyle::Orthogonal => {
            let stub = (20.0 * zoom).clamp(8.0, 28.0);
            let a = from + side_tangent(from_side) * stub;
            let b = to + side_tangent(to_side) * stub;
            let from_horizontal = matches!(from_side, CanvasSide::Left | CanvasSide::Right);
            let to_horizontal = matches!(to_side, CanvasSide::Left | CanvasSide::Right);
            let mut pts = vec![from];
            push_unique(&mut pts, a);
            match (from_horizontal, to_horizontal) {
                (true, true) => {
                    let mid_x = (a.x + b.x) * 0.5;
                    push_unique(&mut pts, pos2(mid_x, a.y));
                    push_unique(&mut pts, pos2(mid_x, b.y));
                }
                (false, false) => {
                    let mid_y = (a.y + b.y) * 0.5;
                    push_unique(&mut pts, pos2(a.x, mid_y));
                    push_unique(&mut pts, pos2(b.x, mid_y));
                }
                (true, false) => {
                    push_unique(&mut pts, pos2(b.x, a.y));
                }
                (false, true) => {
                    push_unique(&mut pts, pos2(a.x, b.y));
                }
            }
            push_unique(&mut pts, b);
            push_unique(&mut pts, to);
            pts
        }
    }
}

pub(super) fn point_to_seg_dist(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    if len2 < 0.0001 {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / len2).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

pub(super) fn dist_to_polyline(pts: &[Pos2], p: Pos2) -> f32 {
    pts.windows(2)
        .map(|w| point_to_seg_dist(p, w[0], w[1]))
        .fold(f32::INFINITY, f32::min)
}

pub(super) fn draw_arrow_head(
    painter: &egui::Painter,
    tip: Pos2,
    dir: Vec2,
    color: Color32,
    size: f32,
) {
    let n = dir.normalized();
    if n.length_sq() < 0.5 {
        return;
    }
    let perp = vec2(-n.y, n.x);
    let back = tip - n * size;
    let left = back + perp * (size * 0.48);
    let right = back - perp * (size * 0.48);
    painter.add(egui::Shape::convex_polygon(
        vec![tip, left, right],
        color,
        Stroke::NONE,
    ));
}

pub(super) fn canvas_world_bounds(doc: &CanvasDoc) -> Option<Rect> {
    if doc.nodes.is_empty() {
        return None;
    }
    let mut r = node_world_rect(&doc.nodes[0]);
    for n in &doc.nodes[1..] {
        r = r.union(node_world_rect(n));
    }
    Some(r)
}

#[cfg(test)]
mod tests {
    use super::*;
    use eframe::egui::{vec2, Rect};

    fn node(x: f32, y: f32, w: f32, h: f32) -> CanvasNode {
        CanvasNode {
            x,
            y,
            width: w,
            height: h,
            ..Default::default()
        }
    }

    #[test]
    fn lod_keeps_multi_line_body_until_min_readable_then_uses_compact_floor() {
        match text_lod(1.0) {
            TextLod::Full { px } => assert!((px - 15.0).abs() < 0.01),
            other => panic!("expected full body at 1.0, got {other:?}"),
        }
        match text_lod(1.35) {
            TextLod::Full { px } => assert!((px - 20.25).abs() < 0.01),
            other => panic!("expected scaled full body at 1.35, got {other:?}"),
        }
        match text_lod(2.0) {
            TextLod::Full { px } => assert!((px - 24.0).abs() < 0.01),
            other => panic!("expected clamped 24px at 2.0, got {other:?}"),
        }
        match text_lod(0.57) {
            TextLod::Full { px } => assert!(px >= 8.5),
            other => panic!("expected full body at 0.57, got {other:?}"),
        }
        match text_lod(0.50) {
            TextLod::Compact { px } => assert!((11.5..=12.5).contains(&px)),
            other => panic!("expected compact LOD when scaled < 8.5px, got {other:?}"),
        }
        match text_lod(0.49) {
            TextLod::Compact { px } => assert!((11.5..=12.5).contains(&px)),
            other => panic!("expected compact LOD at 0.49, got {other:?}"),
        }
        match text_lod(0.1) {
            TextLod::Compact { px } => assert!((11.5..=12.5).contains(&px)),
            other => panic!("expected compact floor at 0.1, got {other:?}"),
        }
    }

    #[test]
    fn plus_target_rect_places_cards_on_each_side_with_gap() {
        let src = Rect::from_min_size(pos2(100.0, 100.0), vec2(240.0, 120.0));
        let size = vec2(240.0, 120.0);
        let gap = 44.0;

        let top = plus_target_rect(src, CanvasSide::Top, gap, size);
        assert!((top.center().x - src.center().x).abs() < 0.01);
        assert!((src.top() - top.bottom() - gap).abs() < 0.01);
        assert!(!top.intersects(src));

        let bottom = plus_target_rect(src, CanvasSide::Bottom, gap, size);
        assert!((bottom.top() - src.bottom() - gap).abs() < 0.01);
        assert!((bottom.center().x - src.center().x).abs() < 0.01);

        let left = plus_target_rect(src, CanvasSide::Left, gap, size);
        assert!((src.left() - left.right() - gap).abs() < 0.01);
        assert!((left.center().y - src.center().y).abs() < 0.01);

        let right = plus_target_rect(src, CanvasSide::Right, gap, size);
        assert!((right.left() - src.right() - gap).abs() < 0.01);
        assert!((right.center().y - src.center().y).abs() < 0.01);
        assert!(!right.intersects(src));
    }

    #[test]
    fn orthogonal_edge_path_is_axis_aligned_and_hits_ports() {
        let from = pos2(240.0, 160.0);
        let to = pos2(600.0, 420.0);
        for (fs, ts) in [
            (CanvasSide::Right, CanvasSide::Left),
            (CanvasSide::Bottom, CanvasSide::Top),
            (CanvasSide::Right, CanvasSide::Top),
            (CanvasSide::Left, CanvasSide::Bottom),
        ] {
            let pts = edge_points_screen(from, fs, to, ts, CanvasEdgeStyle::Orthogonal, 1.0);
            assert!(
                pts.len() >= 4,
                "expected routed polyline for {fs:?}->{ts:?}"
            );
            assert_eq!(pts.first().copied(), Some(from));
            assert_eq!(pts.last().copied(), Some(to));
            for w in pts.windows(2) {
                let d = w[1] - w[0];
                assert!(
                    d.x.abs() < 0.01 || d.y.abs() < 0.01,
                    "segment {:?}->{:?} is not orthogonal",
                    w[0],
                    w[1]
                );
            }
        }
    }

    #[test]
    fn orthogonal_stub_shrinks_with_zoom() {
        let from = pos2(0.0, 0.0);
        let to = pos2(400.0, 0.0);
        let far = edge_points_screen(
            from,
            CanvasSide::Right,
            to,
            CanvasSide::Left,
            CanvasEdgeStyle::Orthogonal,
            1.0,
        );
        let near = edge_points_screen(
            from,
            CanvasSide::Right,
            to,
            CanvasSide::Left,
            CanvasEdgeStyle::Orthogonal,
            0.25,
        );
        assert!(near[1].x - from.x < far[1].x - from.x);
        assert!(near[1].x - from.x >= 8.0 - 0.01);
    }

    #[test]
    fn straight_edge_is_a_single_segment() {
        let pts = edge_points_screen(
            pos2(0.0, 0.0),
            CanvasSide::Right,
            pos2(100.0, 50.0),
            CanvasSide::Left,
            CanvasEdgeStyle::Straight,
            1.0,
        );
        assert_eq!(pts, vec![pos2(0.0, 0.0), pos2(100.0, 50.0)]);
    }

    #[test]
    fn best_sides_prefers_dominant_axis() {
        let a = node(0.0, 0.0, 200.0, 100.0);
        let b = node(400.0, 60.0, 200.0, 100.0);
        assert_eq!(
            choose_best_sides(&a, &b),
            (CanvasSide::Right, CanvasSide::Left)
        );
        let c = node(40.0, 400.0, 200.0, 100.0);
        assert_eq!(
            choose_best_sides(&a, &c),
            (CanvasSide::Bottom, CanvasSide::Top)
        );
    }

    #[test]
    fn parse_hex_color_rejects_non_ascii_without_panic() {
        assert_eq!(parse_hex_color("#€€"), None);
        assert_eq!(
            parse_hex_color("#ff8800"),
            Some(Color32::from_rgb(255, 136, 0))
        );
    }
}
