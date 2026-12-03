use crate::ui::theme::ThemePalette;
use eframe::egui::{self, pos2, vec2, Color32, Pos2, Rect, Stroke, Vec2};
use krono_core::{
    canvas::{CanvasDoc, CanvasNode, CanvasSide},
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

pub(super) fn parse_hex_color(raw: &str) -> Option<Color32> {
    let hex = raw.trim().strip_prefix('#')?;
    if hex.len() != 6 {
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
