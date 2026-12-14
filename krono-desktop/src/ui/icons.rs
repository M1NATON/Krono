use crate::ui::theme::font_lucide;
use eframe::egui::{self, pos2, vec2, Align2, Color32, CornerRadius, Painter, Pos2, Rect, Stroke};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Logo,
    Document,
    Folder,
    FolderOpen,
    ChevronDown,
    Search,
    Plus,
    Table,
    Board,
    Notes,
    Sync,
    Settings,
    SidebarToggle,
    InspectorToggle,
    Sun,
    Moon,
    Edit,
    Split,
    Eye,
    Link,
    OutLink,
    Trash,
    Copy,
    Check,
    Close,
    Alert,
    GitHub,
    Globe,
    ArrowLeft,
    Palette,
    Type,
    HardDrive,
    Keyboard,
    ExternalLink,
    RotateCcw,
    EyeOff,
    Heading1,
    Heading2,
    Heading3,
    Bold,
    Italic,
    Code,
    FileCode,
    Task,
    List,
    ListOrdered,
    Quote,
    Minus,
    CalendarDays,
    Pin,
    PinOff,
    ChevronLeft,
    ChevronRight,
    CircleHelp,
    Flame,
    Sparkles,
    Graph,
    Canvas,
    StickyNote,
    FilePlus,
    Group,
    FileOutput,
    ZoomIn,
    ZoomOut,
    Maximize,
    Magnet,
    Filter,
    Undo,
    Redo,
    Sort,
    Map,
    Image,
    Star,
    SwapArrows,
    LayoutGrid,
    SelectBox,
    Hand,
    Lock,
    Unlock,
    Clapperboard,
}

fn lucide_char(icon: Icon) -> Option<char> {
    match icon {
        Icon::Logo => None,
        Icon::Document => Some('\u{e0cc}'),        // file-text
        Icon::Folder => Some('\u{e0d7}'),          // folder
        Icon::FolderOpen => Some('\u{e247}'),      // folder-open
        Icon::ChevronDown => Some('\u{e06d}'),     // chevron-down
        Icon::ChevronLeft => Some('\u{e06e}'),     // chevron-left
        Icon::ChevronRight => Some('\u{e06f}'),    // chevron-right
        Icon::Search => Some('\u{e151}'),          // search
        Icon::Plus => Some('\u{e13d}'),            // plus
        Icon::Table => Some('\u{e2f9}'),           // table-2
        Icon::Board => Some('\u{e4dc}'),           // kanban
        Icon::Notes => Some('\u{e05f}'),           // book-open
        Icon::Sync => Some('\u{e145}'),            // refresh-cw
        Icon::Settings => Some('\u{e154}'),        // settings
        Icon::SidebarToggle => Some('\u{e12a}'),   // panel-left
        Icon::InspectorToggle => Some('\u{e431}'), // panel-right
        Icon::Sun => Some('\u{e178}'),             // sun
        Icon::Moon => Some('\u{e11e}'),            // moon
        Icon::Edit => Some('\u{e1f9}'),            // pencil
        Icon::Split => Some('\u{e098}'),           // columns-2
        Icon::Eye => Some('\u{e0ba}'),             // eye
        Icon::Link => Some('\u{e103}'),            // link-2
        Icon::OutLink => Some('\u{e04d}'),         // arrow-up-right
        Icon::Trash => Some('\u{e18e}'),           // trash-2
        Icon::Copy => Some('\u{e09e}'),            // copy
        Icon::Check => Some('\u{e06c}'),           // check
        Icon::Close => Some('\u{e1b2}'),           // x
        Icon::Alert => Some('\u{e193}'),           // triangle-alert
        Icon::GitHub => Some('\u{e0e2}'),          // git-branch
        Icon::Globe => Some('\u{e0e8}'),           // globe
        Icon::ArrowLeft => Some('\u{e048}'),       // arrow-left
        Icon::Palette => Some('\u{e1dd}'),         // palette
        Icon::Type => Some('\u{e198}'),            // type
        Icon::HardDrive => Some('\u{e0ed}'),       // hard-drive
        Icon::Keyboard => Some('\u{e284}'),        // keyboard
        Icon::ExternalLink => Some('\u{e0b9}'),    // external-link
        Icon::RotateCcw => Some('\u{e148}'),       // rotate-ccw
        Icon::EyeOff => Some('\u{e0bb}'),          // eye-off
        Icon::Heading1 => Some('\u{e385}'),        // heading-1
        Icon::Heading2 => Some('\u{e386}'),        // heading-2
        Icon::Heading3 => Some('\u{e387}'),        // heading-3
        Icon::Bold => Some('\u{e05d}'),            // bold
        Icon::Italic => Some('\u{e0fb}'),          // italic
        Icon::Code => Some('\u{e093}'),            // code
        Icon::FileCode => Some('\u{e0c3}'),        // file-code
        Icon::Task => Some('\u{e559}'),            // square-check
        Icon::List => Some('\u{e106}'),            // list
        Icon::ListOrdered => Some('\u{e1d1}'),     // list-ordered
        Icon::Quote => Some('\u{e239}'),           // quote
        Icon::Minus => Some('\u{e11c}'),           // minus
        Icon::CalendarDays => Some('\u{e2b9}'),    // calendar-days
        Icon::Pin => Some('\u{e259}'),             // pin
        Icon::PinOff => Some('\u{e2b6}'),          // pin-off
        Icon::CircleHelp => Some('\u{e082}'),      // circle-help
        Icon::Flame => Some('\u{e0d2}'),           // flame
        Icon::Sparkles => Some('\u{e412}'),        // sparkles
        Icon::Graph => Some('\u{e542}'),           // waypoints
        Icon::Canvas => Some('\u{e425}'),          // workflow
        Icon::Clapperboard => Some('\u{e29b}'),    // clapperboard
        Icon::StickyNote => Some('\u{e303}'),      // sticky-note
        Icon::FilePlus => Some('\u{e0c9}'),        // file-plus
        Icon::Group => Some('\u{e464}'),           // group
        Icon::FileOutput => Some('\u{e0c8}'),      // file-output
        Icon::ZoomIn => Some('\u{e1b6}'),          // zoom-in
        Icon::ZoomOut => Some('\u{e1b7}'),         // zoom-out
        Icon::Maximize => Some('\u{e112}'),        // maximize
        Icon::Magnet => Some('\u{e2b5}'),          // magnet
        Icon::Filter => Some('\u{e0dc}'),          // filter
        Icon::Undo
        | Icon::Redo
        | Icon::Sort
        | Icon::Map
        | Icon::Image
        | Icon::Star
        | Icon::SwapArrows
        | Icon::LayoutGrid
        | Icon::SelectBox
        | Icon::Hand
        | Icon::Lock
        | Icon::Unlock => None,
    }
}

pub fn draw_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    if let Some(ch) = lucide_char(icon) {
        let size = rect.width().min(rect.height()).max(10.0);
        let mut buf = [0u8; 4];
        let s = ch.encode_utf8(&mut buf);
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            s,
            font_lucide(size),
            color,
        );
        return;
    }

    let side = rect.width().min(rect.height());
    let sw = (side * 0.11).clamp(1.25, 1.8);
    let c = rect.center();

    match icon {
        Icon::Lock | Icon::Unlock => {
            let body = Rect::from_min_max(
                pos2(c.x - side * 0.28, c.y - side * 0.05),
                pos2(c.x + side * 0.28, c.y + side * 0.34),
            );
            painter.rect_stroke(
                body,
                CornerRadius::same((side * 0.08).round().clamp(0.0, 255.0) as u8),
                Stroke::new(sw, color),
                egui::StrokeKind::Inside,
            );
            let r = side * 0.16;
            let shackle_cy = c.y - side * 0.12;
            let shift_x = if icon == Icon::Unlock {
                -side * 0.08
            } else {
                0.0
            };
            let mut arc = Vec::with_capacity(9);
            for i in 0..=8 {
                let a = std::f32::consts::PI * (1.0 - (i as f32 / 8.0));
                arc.push(pos2(c.x + shift_x + a.cos() * r, shackle_cy - a.sin() * r));
            }
            painter.add(egui::Shape::line(arc, Stroke::new(sw, color)));
            painter.line_segment(
                [
                    pos2(c.x + shift_x - r, shackle_cy),
                    pos2(c.x + shift_x - r, body.top()),
                ],
                Stroke::new(sw, color),
            );
            if icon == Icon::Lock {
                painter.line_segment(
                    [pos2(c.x + r, shackle_cy), pos2(c.x + r, body.top())],
                    Stroke::new(sw, color),
                );
            }
            return;
        }
        Icon::Undo | Icon::Redo => {
            // Sharp U-turn arrow: points left for Undo (dir = -1.0), right for Redo (dir = 1.0)
            let dir = if icon == Icon::Undo {
                -1.0_f32
            } else {
                1.0_f32
            };
            let r = side * 0.22;
            let top_y = c.y - r * 0.65;
            let bot_y = c.y + r * 1.15;
            let tip = pos2(c.x + dir * side * 0.34, top_y);
            let turn_x = c.x - dir * side * 0.08;
            let arc_cy = (top_y + bot_y) * 0.5;
            let arc_r = (bot_y - top_y) * 0.5;
            let mut pts = Vec::with_capacity(11);
            pts.push(tip);
            pts.push(pos2(turn_x, top_y));
            for i in 1..=7 {
                let t = i as f32 / 8.0;
                // Sweep from top (-PI/2) around opposite side (-dir) to bottom (+PI/2)
                let a = -std::f32::consts::FRAC_PI_2 + t * std::f32::consts::PI * (-dir);
                pts.push(pos2(turn_x + a.cos() * arc_r, arc_cy + a.sin() * arc_r));
            }
            pts.push(pos2(turn_x, bot_y));
            pts.push(pos2(c.x + dir * side * 0.22, bot_y));
            painter.add(egui::Shape::line(pts, Stroke::new(sw, color)));
            let wing = side * 0.17;
            painter.line_segment(
                [tip, pos2(tip.x - dir * wing, tip.y - wing)],
                Stroke::new(sw, color),
            );
            painter.line_segment(
                [tip, pos2(tip.x - dir * wing, tip.y + wing)],
                Stroke::new(sw, color),
            );
            return;
        }
        Icon::Sort => {
            let x1 = c.x - side * 0.28;
            let y1 = c.y - side * 0.24;
            let y2 = c.y;
            let y3 = c.y + side * 0.24;
            painter.line_segment(
                [pos2(x1, y1), pos2(c.x + side * 0.30, y1)],
                Stroke::new(sw, color),
            );
            painter.line_segment(
                [pos2(x1, y2), pos2(c.x + side * 0.12, y2)],
                Stroke::new(sw, color),
            );
            painter.line_segment(
                [pos2(x1, y3), pos2(c.x - side * 0.06, y3)],
                Stroke::new(sw, color),
            );
            return;
        }
        Icon::Map => {
            let w = side * 0.78;
            let h = side * 0.62;
            let box_r = Rect::from_center_size(c, vec2(w, h));
            painter.rect_stroke(
                box_r,
                CornerRadius::same(2),
                Stroke::new(sw * 0.9, color),
                egui::StrokeKind::Inside,
            );
            let mini_r = Rect::from_min_size(
                pos2(box_r.right() - w * 0.42, box_r.bottom() - h * 0.48),
                vec2(w * 0.32, h * 0.34),
            );
            painter.rect_filled(mini_r, CornerRadius::same(1), color);
            return;
        }
        Icon::Image => {
            let w = side * 0.78;
            let h = side * 0.64;
            let frame_r = Rect::from_center_size(c, vec2(w, h));
            painter.rect_stroke(
                frame_r,
                CornerRadius::same(2),
                Stroke::new(sw * 0.9, color),
                egui::StrokeKind::Inside,
            );
            painter.circle_filled(
                pos2(frame_r.left() + w * 0.27, frame_r.top() + h * 0.31),
                (side * 0.08).max(1.3),
                color,
            );
            let pts = vec![
                pos2(frame_r.left() + w * 0.14, frame_r.bottom() - h * 0.16),
                pos2(frame_r.left() + w * 0.42, frame_r.top() + h * 0.48),
                pos2(frame_r.left() + w * 0.60, frame_r.bottom() - h * 0.30),
                pos2(frame_r.left() + w * 0.75, frame_r.top() + h * 0.42),
                pos2(frame_r.right() - w * 0.12, frame_r.bottom() - h * 0.16),
            ];
            painter.add(egui::Shape::line(pts, Stroke::new(sw * 0.85, color)));
            return;
        }
        Icon::Star => {
            paint_star(painter, c, side * 0.44, color, None);
            return;
        }
        Icon::SwapArrows => {
            let dx = side * 0.30;
            let dy = side * 0.18;
            let wing = side * 0.13;
            let top_l = pos2(c.x - dx, c.y - dy);
            let top_r = pos2(c.x + dx, c.y - dy);
            painter.line_segment([top_l, top_r], Stroke::new(sw * 0.9, color));
            painter.line_segment(
                [top_r, pos2(top_r.x - wing, top_r.y - wing)],
                Stroke::new(sw * 0.9, color),
            );
            painter.line_segment(
                [top_r, pos2(top_r.x - wing, top_r.y + wing)],
                Stroke::new(sw * 0.9, color),
            );
            let bot_l = pos2(c.x - dx, c.y + dy);
            let bot_r = pos2(c.x + dx, c.y + dy);
            painter.line_segment([bot_l, bot_r], Stroke::new(sw * 0.9, color));
            painter.line_segment(
                [bot_l, pos2(bot_l.x + wing, bot_l.y - wing)],
                Stroke::new(sw * 0.9, color),
            );
            painter.line_segment(
                [bot_l, pos2(bot_l.x + wing, bot_l.y + wing)],
                Stroke::new(sw * 0.9, color),
            );
            return;
        }
        Icon::LayoutGrid => {
            let gap = side * 0.12;
            let cell = side * 0.30;
            let x0 = c.x - gap * 0.5 - cell;
            let x1 = c.x + gap * 0.5;
            let y0 = c.y - gap * 0.5 - cell;
            let y1 = c.y + gap * 0.5;
            let stroke = Stroke::new(sw * 0.9, color);
            for (rx, ry) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                painter.rect_stroke(
                    Rect::from_min_size(pos2(rx, ry), vec2(cell, cell)),
                    CornerRadius::same(((side * 0.08).max(1.5)).round().clamp(0.0, 255.0) as u8),
                    stroke,
                    egui::StrokeKind::Inside,
                );
            }
            return;
        }
        Icon::Hand => {
            let pen = Stroke::new(sw, color);
            let palm = Rect::from_center_size(c, vec2(side * 0.46, side * 0.40));
            painter.line_segment([palm.left_top(), palm.right_top()], pen);
            painter.line_segment([palm.left_top(), palm.left_bottom()], pen);
            painter.line_segment([palm.right_top(), palm.right_bottom()], pen);
            painter.line_segment([palm.left_bottom(), palm.right_bottom()], pen);
            for i in 0..4 {
                let x = palm.left() + palm.width() * (i as f32 / 3.0);
                painter.line_segment(
                    [pos2(x, palm.top()), pos2(x, palm.top() - side * 0.20)],
                    pen,
                );
            }
            painter.line_segment([palm.left_bottom(), pos2(c.x, c.y + side * 0.34)], pen);
        }
        Icon::SelectBox => {
            let b = Rect::from_center_size(c, vec2(side * 0.68, side * 0.62));
            let dash = Stroke::new(sw * 0.9, color);
            let seg = side * 0.17;
            // Corner brackets representing marquee selection
            painter.line_segment([b.left_top(), pos2(b.left() + seg, b.top())], dash);
            painter.line_segment([b.left_top(), pos2(b.left(), b.top() + seg)], dash);
            painter.line_segment([b.right_top(), pos2(b.right() - seg, b.top())], dash);
            painter.line_segment([b.right_top(), pos2(b.right(), b.top() + seg)], dash);
            painter.line_segment([b.left_bottom(), pos2(b.left() + seg, b.bottom())], dash);
            painter.line_segment([b.left_bottom(), pos2(b.left(), b.bottom() - seg)], dash);
            painter.line_segment([b.right_bottom(), pos2(b.right() - seg, b.bottom())], dash);
            painter.line_segment([b.right_bottom(), pos2(b.right(), b.bottom() - seg)], dash);
            return;
        }
        _ => {}
    }

    let side = rect.width().min(rect.height());
    let origin = rect.center() - vec2(side, side) * 0.5;
    for polygon in LOGO {
        let points = polygon.map(|(x, y)| origin + vec2(x, y) * side);
        painter.add(egui::Shape::convex_polygon(
            points.to_vec(),
            color,
            Stroke::NONE,
        ));
    }
}

const LOGO: [[(f32, f32); 4]; 3] = [
    [(0.25, 0.22), (0.375, 0.22), (0.375, 0.78), (0.25, 0.78)],
    [(0.43, 0.40), (0.60, 0.22), (0.75, 0.22), (0.43, 0.56)],
    [(0.45, 0.61), (0.53, 0.53), (0.75, 0.78), (0.60, 0.78)],
];
const OBSIDIAN: Color32 = Color32::from_rgb(18, 20, 23);
const IVORY: Color32 = Color32::from_rgb(239, 236, 226);

pub fn draw_logo_badge(painter: &Painter, rect: Rect, is_dark: bool, border_color: Color32) {
    let radius = CornerRadius::same((rect.width() * 0.24).round() as u8);
    painter.rect_filled(
        rect,
        radius,
        if is_dark {
            OBSIDIAN
        } else {
            Color32::from_rgb(25, 27, 31)
        },
    );
    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, border_color),
        egui::StrokeKind::Inside,
    );
    draw_icon(painter, rect, Icon::Logo, IVORY);
}

/// Draws a crisp 5-pointed star using 10 triangles around `center` (concave polygon safe).
pub fn paint_star(
    painter: &Painter,
    center: Pos2,
    radius: f32,
    fill: Color32,
    stroke: Option<Stroke>,
) {
    use std::f32::consts::{FRAC_PI_2, TAU};
    let inner_r = radius * 0.42;
    let mut outer = [Pos2::ZERO; 5];
    let mut inner = [Pos2::ZERO; 5];
    let mut ring = Vec::with_capacity(10);

    for i in 0..5 {
        let a_out = -FRAC_PI_2 + (i as f32) * (TAU / 5.0);
        let a_in = a_out + TAU / 10.0;
        let po = pos2(
            center.x + radius * a_out.cos(),
            center.y + radius * a_out.sin(),
        );
        let pi = pos2(
            center.x + inner_r * a_in.cos(),
            center.y + inner_r * a_in.sin(),
        );
        outer[i] = po;
        inner[i] = pi;
        ring.push(po);
        ring.push(pi);
    }

    if fill != Color32::TRANSPARENT {
        for i in 0..5 {
            painter.add(egui::Shape::convex_polygon(
                vec![center, outer[i], inner[i]],
                fill,
                Stroke::NONE,
            ));
            painter.add(egui::Shape::convex_polygon(
                vec![center, inner[i], outer[(i + 1) % 5]],
                fill,
                Stroke::NONE,
            ));
        }
    }
    if let Some(st) = stroke {
        painter.add(egui::Shape::closed_line(ring, st));
    }
}

pub fn draw_sync_icon(painter: &Painter, rect: Rect, color: Color32, angle_rad: f32) {
    if angle_rad.abs() < 0.001 {
        draw_icon(painter, rect, Icon::Sync, color);
        return;
    }

    // Smooth active spinner during background GitHub sync
    let c = rect.center();
    let rad = rect.width().min(rect.height()) * 0.36;
    let w = (rect.width().min(rect.height()) / 10.5).clamp(1.4, 2.0);
    let stroke = Stroke::new(w, color);

    let rot = |a: f32, r: f32| -> Pos2 {
        let th = a + angle_rad;
        c + vec2(th.cos() * r, th.sin() * r)
    };

    let mut arc1 = Vec::with_capacity(9);
    let mut arc2 = Vec::with_capacity(9);
    for i in 0..=8 {
        let t = i as f32 / 8.0;
        arc1.push(rot(-0.3 + t * 2.2, rad));
        arc2.push(rot(std::f32::consts::PI - 0.3 + t * 2.2, rad));
    }
    painter.add(eframe::egui::Shape::line(arc1, stroke));
    painter.add(eframe::egui::Shape::line(arc2, stroke));
}

/// Generates a crisp 32x32 RGBA window icon for Windows / macOS dock & titlebar.
pub fn build_window_icon() -> egui::IconData {
    let size = 32usize;
    let mut rgba = vec![0u8; size * size * 4];

    let side = size as f32;
    let radius = side * 0.24;
    for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        let mut rgb = [0u16; 3];
        let mut covered = 0u16;
        for (ox, oy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
            let x = (index % size) as f32 + ox;
            let y = (index / size) as f32 + oy;
            let dx = (x - side * 0.5).abs() - side * 0.5 + radius;
            let dy = (y - side * 0.5).abs() - side * 0.5 + radius;
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius;
            if dist > 0.0 {
                continue;
            }
            // The three convex polygons share clockwise winding in screen coordinates.
            let inside = LOGO.iter().any(|poly| {
                poly.iter().enumerate().all(|(i, &(ax, ay))| {
                    let (bx, by) = poly[(i + 1) % 4];
                    (bx - ax) * (y / side - ay) >= (by - ay) * (x / side - ax)
                })
            });
            let color = if inside {
                IVORY
            } else if dist > -1.0 {
                Color32::from_rgb(47, 50, 56)
            } else {
                OBSIDIAN
            };
            for (sum, channel) in rgb.iter_mut().zip(color.to_array()) {
                *sum += u16::from(channel);
            }
            covered += 1;
        }
        if covered > 0 {
            pixel[..3].copy_from_slice(&rgb.map(|n| ((n + covered / 2) / covered) as u8));
            pixel[3] = ((255 * covered + 2) / 4) as u8;
        }
    }

    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}

#[test]
fn window_icon_has_separated_ivory_strokes() {
    let icon = build_window_icon();
    assert_eq!((icon.width, icon.height, icon.rgba.len()), (32, 32, 4096));
    let pixel = |x: usize, y: usize| &icon.rgba[4 * (y * 32 + x)..4 * (y * 32 + x + 1)];
    for (x, y) in [(9, 14), (18, 10), (19, 21)] {
        assert_eq!(pixel(x, y), [239, 236, 226, 255]);
    }
    for (x, y) in [(4, 14), (12, 14), (16, 16)] {
        assert_eq!(pixel(x, y), [18, 20, 23, 255]);
    }
    assert_eq!(pixel(0, 0)[3], 0);
}
