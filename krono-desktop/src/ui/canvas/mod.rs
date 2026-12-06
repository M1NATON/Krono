use crate::i18n::{strings, Lang};
use crate::storage::index::CollectionMeta;
use crate::ui::components::{focus_once, reset_focus_gate};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::markdown_preview::{render_markdown_preview, resolve_embedded_note, PreviewAction};
use crate::ui::motion::{lerp_color, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::viewport_2d::{draw_dot_grid, Viewport2D};
use crate::ui::{CanvasAction, CollectionAction, LayoutClass, NoteAction, ShellAction, UiAction};
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Layout, Pos2, Rect, Sense, Stroke, Ui, Vec2,
};
use krono_core::{
    canvas::{CanvasEdgeStyle, CanvasEnd, CanvasNode, CanvasNodeKind, CanvasSide},
    note::NoteMeta,
    path::{vault_file_stem, VaultFileKind},
};
use std::{collections::HashSet, path::Path};

use geometry::canvas_accent_color;
use geometry::canvas_world_bounds;
use geometry::choose_best_sides;
use geometry::dist_to_polyline;
use geometry::draw_arrow_head;
use geometry::edge_points_screen;
use geometry::node_world_rect;
use geometry::opposite_side;
use geometry::plus_target_rect;
use geometry::port_world_pos;
use geometry::side_tangent;
use geometry::snap;
use geometry::text_lod;
use geometry::truncated_line_job;
use geometry::TextLod;
use overlays::render_canvas_context_menu;
use overlays::render_canvas_minimap;
use overlays::render_file_picker_modal;
use overlays::render_text_card_body;

pub use state::CanvasEditorState;
pub use state::CanvasMarkdownCtx;
pub use state::DraggingNode;
pub use state::ResizingNode;
mod geometry;
mod overlays;
mod panels;
mod state;

struct PortPaint<'a> {
    painter: &'a egui::Painter,
    p: &'a ThemePalette,
    viewport: &'a Viewport2D,
    canvas_rect: Rect,
    zoom: f32,
    pointer_pos: Option<Pos2>,
    pressed: bool,
    released: bool,
    show: bool,
    allow_hit: bool,
}

#[derive(Default)]
struct PortHit {
    drag: Option<(String, CanvasSide)>,
    complete: Option<(String, CanvasSide)>,
}

fn paint_ports(ctx: PortPaint<'_>, node: &CanvasNode, connecting_from: Option<&str>) -> PortHit {
    let mut hit = PortHit::default();
    if !ctx.show {
        return hit;
    }
    for side in [
        CanvasSide::Top,
        CanvasSide::Right,
        CanvasSide::Bottom,
        CanvasSide::Left,
    ] {
        let wp = geometry::port_world_pos(node, side);
        let sp = ctx.viewport.world_to_screen(ctx.canvas_rect, wp);
        let pr = (5.0 * ctx.zoom.sqrt()).clamp(4.0, 6.5);
        let port_hit = Rect::from_center_size(sp, vec2(18.0, 18.0));
        let hov = ctx.pointer_pos.is_some_and(|mp| port_hit.contains(mp));
        ctx.painter
            .circle_filled(sp, pr, if hov { ctx.p.accent } else { ctx.p.bg_elevated });
        ctx.painter
            .circle_stroke(sp, pr, Stroke::new(1.6_f32, ctx.p.accent));
        if !ctx.allow_hit || !hov {
            continue;
        }
        if ctx.pressed && connecting_from.is_none() && hit.drag.is_none() {
            hit.drag = Some((node.id.clone(), side));
        }
        if ctx.released
            && connecting_from.is_some_and(|fid| fid != node.id)
            && hit.complete.is_none()
        {
            hit.complete = Some((node.id.clone(), side));
        }
    }
    hit
}

/// Distance from an object's center to a `+` handle: 24px outside the border.
fn plus_offset(rect: Rect, side: CanvasSide) -> f32 {
    let half = match side {
        CanvasSide::Top | CanvasSide::Bottom => rect.height() * 0.5,
        CanvasSide::Left | CanvasSide::Right => rect.width() * 0.5,
    };
    half + 24.0
}

#[allow(clippy::too_many_arguments)]
pub fn render_canvas_view(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    state: &mut CanvasEditorState,
    notes: &[NoteMeta],
    collections: &[CollectionMeta],
    vault_dir: &Path,
    image_cache: &mut ImageTextureCache,
    md_ctx: &CanvasMarkdownCtx<'_>,
) -> Vec<UiAction> {
    let s = strings(lang);
    let mut actions = Vec::new();
    let canvas_rect = ui.available_rect_before_wrap();
    if canvas_rect.width() < 20.0 || canvas_rect.height() < 20.0 {
        return actions;
    }

    let bounds = canvas_world_bounds(&state.doc);
    if state.needs_fit {
        if let Some(b) = bounds {
            state.viewport.fit_bounds(canvas_rect, b, 68.0, true);
        } else {
            state.viewport = Viewport2D::default();
        }
        state.needs_fit = false;
    }
    state.viewport.step_animation(ctx);

    let zoom = state.viewport.zoom;

    // 1. Background interactive area + dot grid
    let bg_resp = ui.interact(
        canvas_rect,
        ui.make_persistent_id("krono_canvas_bg"),
        Sense::click_and_drag(),
    );
    let painter = ui.painter_at(canvas_rect);
    painter.rect_filled(canvas_rect, CornerRadius::ZERO, p.bg_canvas);
    crate::ui::empty_state::paint_ambient_bg_if_everywhere(ui, p, canvas_rect, 0.48);
    draw_dot_grid(
        &painter,
        canvas_rect,
        &state.viewport,
        24.0,
        with_alpha(p.border_hairline, 0.85),
    );

    let mut dirty = false;

    // Ctrl+F toggles Canvas search even while editing a card or focused in the search box
    if !state.file_picker_open && state.convert_card_modal.is_none() {
        let toggle_search = ctx.input_mut(|i| {
            i.modifiers.command
                && !i.modifiers.shift
                && !i.modifiers.alt
                && i.consume_key(egui::Modifiers::COMMAND, egui::Key::F)
        });
        if toggle_search {
            state.search_open = !state.search_open;
            if state.search_open {
                state.editing_node_id = None;
            }
        }
    }

    // Keyboard shortcuts: Delete/Backspace, Ctrl+Z/Y, Ctrl+D Duplicate, Arrow Nudging
    if state.editing_node_id.is_none()
        && !state.file_picker_open
        && state.convert_card_modal.is_none()
        && !ctx.egui_wants_keyboard_input()
    {
        let mut undo_hit = false;
        let mut redo_hit = false;
        let mut dup_hit = false;
        let mut del_hit = false;
        let mut marquee_hit = false;
        let mut nudge = Vec2::ZERO;

        ctx.input(|i| {
            let cmd = i.modifiers.command;
            let shift = i.modifiers.shift;
            if cmd && !shift && i.key_pressed(egui::Key::Z) {
                undo_hit = true;
            } else if (cmd && shift && i.key_pressed(egui::Key::Z))
                || (cmd && i.key_pressed(egui::Key::Y))
            {
                redo_hit = true;
            } else if cmd && i.key_pressed(egui::Key::D) {
                dup_hit = true;
            } else if !cmd && !shift && !i.modifiers.alt && i.key_pressed(egui::Key::V) {
                marquee_hit = true;
            } else if i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace) {
                del_hit = true;
            } else {
                let step = if shift {
                    40.0
                } else if state.snap_to_grid {
                    20.0
                } else {
                    4.0
                };
                if i.key_pressed(egui::Key::ArrowLeft) {
                    nudge.x -= step;
                }
                if i.key_pressed(egui::Key::ArrowRight) {
                    nudge.x += step;
                }
                if i.key_pressed(egui::Key::ArrowUp) {
                    nudge.y -= step;
                }
                if i.key_pressed(egui::Key::ArrowDown) {
                    nudge.y += step;
                }
            }
        });

        if marquee_hit {
            state.marquee_mode = !state.marquee_mode;
        } else if (undo_hit && state.undo())
            || (redo_hit && state.redo())
            || (dup_hit && state.duplicate_selected())
        {
            dirty = true;
        } else if del_hit {
            let sel_ids = state.selected_node_ids_vec();
            if !sel_ids.is_empty() {
                state.push_undo();
                state.clear_selection();
                for nid in sel_ids {
                    state.doc.remove_node(&nid);
                }
                dirty = true;
            } else if let Some(eid) = state.selected_edge_id.clone() {
                state.push_undo();
                state.selected_edge_id = None;
                state.doc.remove_edge(&eid);
                dirty = true;
            }
        } else if nudge != Vec2::ZERO {
            let sel_ids: HashSet<String> = state.selected_node_ids_vec().into_iter().collect();
            if !sel_ids.is_empty() {
                state.push_undo();
                for n in &mut state.doc.nodes {
                    if sel_ids.contains(&n.id) {
                        n.x += nudge.x;
                        n.y += nudge.y;
                    }
                }
                dirty = true;
            }
        }
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.editing_node_id = None;
        state.connecting_from = None;
        state.context_menu_pos = None;
        state.file_picker_open = false;
        state.search_open = false;
        state.marquee_start_world = None;
        state.marquee_current_world = None;
        state.marquee_mode = false;
    }

    // Separate Group nodes (background) from Content nodes (foreground)
    let mut group_indices: Vec<usize> = state
        .doc
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind == CanvasNodeKind::Group)
        .map(|(i, _)| i)
        .collect();
    // Draw larger groups behind smaller ones
    group_indices.sort_by(|&a, &b| {
        let area_a = state.doc.nodes[a].width * state.doc.nodes[a].height;
        let area_b = state.doc.nodes[b].width * state.doc.nodes[b].height;
        area_b
            .partial_cmp(&area_a)
            .unwrap_or(std::cmp::Ordering::Equal)
    });

    let content_indices: Vec<usize> = state
        .doc
        .nodes
        .iter()
        .enumerate()
        .filter(|(_, n)| n.kind != CanvasNodeKind::Group)
        .map(|(i, _)| i)
        .collect();

    let zoom_hud_block = Rect::from_min_max(
        pos2(canvas_rect.right() - 210.0, canvas_rect.bottom() - 54.0),
        canvas_rect.max,
    );
    let edge_pill_block = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("c_hud_block_edge")));
    let minimap_block = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("c_hud_block_minimap")));
    let ctx_menu_block = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("c_hud_block_ctx")));
    let prev_tb_block = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("c_hud_block_tb")));
    let capsule_block = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("c_hud_block_capsule")));
    let search_block = ctx.data(|d| d.get_temp::<Rect>(egui::Id::unique("c_hud_block_search")));
    let pointer_blocked_by_hud = |mp: Pos2| -> bool {
        state.file_picker_open
            || state.convert_card_modal.is_some()
            || zoom_hud_block.contains(mp)
            || edge_pill_block.is_some_and(|r| r.contains(mp))
            || minimap_block.is_some_and(|r| r.contains(mp))
            || ctx_menu_block.is_some_and(|r| r.contains(mp))
            || prev_tb_block.is_some_and(|r| r.contains(mp))
            || capsule_block.is_some_and(|r| r.contains(mp))
            || search_block.is_some_and(|r| r.contains(mp))
    };

    let raw_pointer_pos = ctx.pointer_hover_pos();
    let pointer_pos =
        raw_pointer_pos.filter(|mp| canvas_rect.contains(*mp) && !pointer_blocked_by_hud(*mp));
    let pointer_world = raw_pointer_pos.map(|mp| state.viewport.screen_to_world(canvas_rect, mp));
    let primary_pressed = pointer_pos.is_some() && ctx.input(|i| i.pointer.primary_pressed());
    let primary_down = ctx.input(|i| i.pointer.primary_down());
    let primary_released = ctx.input(|i| i.pointer.primary_released());
    let double_clicked = pointer_pos.is_some() && bg_resp.double_clicked();
    let clicked = pointer_pos.is_some() && bg_resp.clicked();
    let secondary_clicked = pointer_pos.is_some() && ctx.input(|i| i.pointer.secondary_clicked());

    if primary_pressed && state.context_menu_pos.is_some() && pointer_pos.is_some() {
        state.context_menu_pos = None;
    }

    // Update ongoing drag / resize before rendering
    state.smart_guides_x.clear();
    state.smart_guides_y.clear();
    if !primary_down {
        state.dragging_node = None;
        state.resizing_node = None;
        state.drag_undo_pushed = false;
    }
    if let (Some(drag), Some(wp)) = (state.dragging_node.clone(), pointer_world) {
        let raw_delta = wp - drag.start_world;
        if raw_delta.length_sq() > 4.0 && !state.drag_undo_pushed {
            state.push_undo();
            state.drag_undo_pushed = true;
        }
        if state.drag_undo_pushed {
            let mut dx = raw_delta.x;
            let mut dy = raw_delta.y;
            let dragged_ids: HashSet<&str> = drag
                .orig_positions
                .iter()
                .map(|(id, _)| id.as_str())
                .collect();

            // Compute raw bounding box of dragged items for smart alignment guides
            let mut min_x = f32::INFINITY;
            let mut max_x = f32::NEG_INFINITY;
            let mut min_y = f32::INFINITY;
            let mut max_y = f32::NEG_INFINITY;
            for (nid, orig) in &drag.orig_positions {
                if let Some(n) = state.doc.nodes.iter().find(|n| n.id == *nid) {
                    min_x = min_x.min(orig.x + raw_delta.x);
                    max_x = max_x.max(orig.x + raw_delta.x + n.width);
                    min_y = min_y.min(orig.y + raw_delta.y);
                    max_y = max_y.max(orig.y + raw_delta.y + n.height);
                }
            }

            let snap_eps = (7.0 / zoom.max(0.25)).clamp(4.0, 14.0);
            let mut best_sx: Option<(f32, f32)> = None; // (abs_err, shift)
            let mut best_sy: Option<(f32, f32)> = None;

            if min_x.is_finite() {
                let d_xs = [min_x, (min_x + max_x) * 0.5, max_x];
                let d_ys = [min_y, (min_y + max_y) * 0.5, max_y];
                for other in &state.doc.nodes {
                    if dragged_ids.contains(other.id.as_str()) {
                        continue;
                    }
                    let o_xs = [other.x, other.x + other.width * 0.5, other.x + other.width];
                    let o_ys = [
                        other.y,
                        other.y + other.height * 0.5,
                        other.y + other.height,
                    ];
                    for &ox in &o_xs {
                        for &dx_cand in &d_xs {
                            let shift = ox - dx_cand;
                            let err = shift.abs();
                            if err <= snap_eps && best_sx.is_none_or(|(be, _)| err < be) {
                                best_sx = Some((err, shift));
                            }
                        }
                    }
                    for &oy in &o_ys {
                        for &dy_cand in &d_ys {
                            let shift = oy - dy_cand;
                            let err = shift.abs();
                            if err <= snap_eps && best_sy.is_none_or(|(be, _)| err < be) {
                                best_sy = Some((err, shift));
                            }
                        }
                    }
                }

                if let Some((_, shift_x)) = best_sx {
                    dx += shift_x;
                    let snapped_xs = [
                        min_x + shift_x,
                        (min_x + max_x) * 0.5 + shift_x,
                        max_x + shift_x,
                    ];
                    for other in &state.doc.nodes {
                        if dragged_ids.contains(other.id.as_str()) {
                            continue;
                        }
                        for ox in [other.x, other.x + other.width * 0.5, other.x + other.width] {
                            if snapped_xs.iter().any(|sx| (sx - ox).abs() < 0.8) {
                                state.smart_guides_x.push(ox);
                            }
                        }
                    }
                } else if state.snap_to_grid {
                    if let Some((_, orig0)) = drag.orig_positions.first() {
                        dx = snap(orig0.x + raw_delta.x, true) - orig0.x;
                    }
                }

                if let Some((_, shift_y)) = best_sy {
                    dy += shift_y;
                    let snapped_ys = [
                        min_y + shift_y,
                        (min_y + max_y) * 0.5 + shift_y,
                        max_y + shift_y,
                    ];
                    for other in &state.doc.nodes {
                        if dragged_ids.contains(other.id.as_str()) {
                            continue;
                        }
                        for oy in [
                            other.y,
                            other.y + other.height * 0.5,
                            other.y + other.height,
                        ] {
                            if snapped_ys.iter().any(|sy| (sy - oy).abs() < 0.8) {
                                state.smart_guides_y.push(oy);
                            }
                        }
                    }
                } else if state.snap_to_grid {
                    if let Some((_, orig0)) = drag.orig_positions.first() {
                        dy = snap(orig0.y + raw_delta.y, true) - orig0.y;
                    }
                }
            }

            for (nid, orig) in &drag.orig_positions {
                if let Some(node) = state.doc.nodes.iter_mut().find(|n| n.id == *nid) {
                    node.x = orig.x + dx;
                    node.y = orig.y + dy;
                }
            }
            dirty = true;
        }
        ctx.set_cursor_icon(CursorIcon::Grabbing);
    }
    if let (Some(resz), Some(wp)) = (state.resizing_node.clone(), pointer_world) {
        let delta = wp - resz.start_world;
        if delta.length_sq() > 4.0 && !state.drag_undo_pushed {
            state.push_undo();
            state.drag_undo_pushed = true;
        }
        if state.drag_undo_pushed {
            if let Some(node) = state.doc.nodes.iter_mut().find(|n| n.id == resz.node_id) {
                node.width = snap((resz.orig_size.x + delta.x).max(160.0), state.snap_to_grid);
                node.height = snap((resz.orig_size.y + delta.y).max(80.0), state.snap_to_grid);
                dirty = true;
            }
        }
        ctx.set_cursor_icon(CursorIcon::ResizeNwSe);
    }

    // 2. Render Group nodes
    let mut complete_connection_to: Option<(String, CanvasSide)> = None;
    let mut port_drag_started: Option<(String, CanvasSide)> = None;
    let active_edit_id = state.editing_node_id.clone();
    for &gi in &group_indices {
        let node = &state.doc.nodes[gi];
        let srect = state
            .viewport
            .world_rect_to_screen(canvas_rect, node_world_rect(node));
        if !canvas_rect.expand(40.0).intersects(srect) {
            continue;
        }
        let accent = canvas_accent_color(p, node.color.as_deref()).unwrap_or(p.border_subtle);
        let selected = state.is_node_selected(&node.id);
        let fill = with_alpha(accent, if p.is_dark { 0.08 } else { 0.07 });
        let border = if selected {
            p.accent
        } else {
            with_alpha(accent, 0.52)
        };
        painter.rect_filled(
            srect,
            CornerRadius::same(((10.0 * zoom).clamp(4.0, 14.0)).round().clamp(0.0, 255.0) as u8),
            fill,
        );
        painter.rect_stroke(
            srect,
            CornerRadius::same(((10.0 * zoom).clamp(4.0, 14.0)).round().clamp(0.0, 255.0) as u8),
            Stroke::new(if selected { 1.8_f32 } else { 1.2_f32 }, border),
            egui::StrokeKind::Inside,
        );

        let header_h = (28.0 * zoom).clamp(18.0, 32.0);
        let grp_foc_gate = egui::Id::unique(("canvas_grp_foc", &state.doc.nodes[gi].id));

        if active_edit_id.as_deref() == Some(&state.doc.nodes[gi].id) {
            let edit_r = Rect::from_min_size(
                pos2(srect.left() + 8.0, srect.top() + 3.0),
                vec2((srect.width() - 16.0).max(80.0), (header_h - 4.0).max(22.0)),
            );
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(edit_r));
            child.set_clip_rect(canvas_rect.intersect(srect));
            let label_buf = state.doc.nodes[gi].label.get_or_insert_with(String::new);
            let resp = child.add(
                egui::TextEdit::singleline(label_buf)
                    .frame(egui::Frame::NONE)
                    .font(font_semibold(12.5))
                    .text_color(p.text_primary)
                    .desired_width(edit_r.width()),
            );
            focus_once(child.ctx(), grp_foc_gate, true, resp.id);
            if resp.changed() {
                dirty = true;
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Enter)) {
                state.editing_node_id = None;
            }
        } else {
            reset_focus_gate(ui.ctx(), grp_foc_gate);
            let pill_fill = lerp_color(p.bg_elevated, accent, if p.is_dark { 0.22 } else { 0.16 });
            let max_pill_w = (srect.width() - 8.0).max(48.0);
            let g = painter.layout_job(truncated_line_job(
                node.display_title(),
                font_semibold((12.0 * zoom).clamp(8.0, 15.0)),
                p.text_primary,
                (max_pill_w - 14.0).max(24.0),
            ));
            let pill_r = Rect::from_min_size(
                pos2(srect.left() + 8.0 * zoom, srect.top() - 11.0 * zoom),
                vec2((g.size().x + 14.0).min(max_pill_w), g.size().y + 6.0),
            );
            let pill_painter = painter.with_clip_rect(canvas_rect.intersect(Rect::from_min_max(
                pos2(srect.left(), pill_r.top()),
                pos2(srect.right(), srect.bottom()),
            )));
            pill_painter.rect_filled(pill_r, CornerRadius::same(6), pill_fill);
            pill_painter.rect_stroke(
                pill_r,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, border),
                egui::StrokeKind::Inside,
            );
            pill_painter.galley(
                pos2(pill_r.left() + 7.0, pill_r.center().y - g.size().y * 0.5),
                g,
                p.text_primary,
            );

            let resize_r = Rect::from_min_size(
                pos2(srect.right() - 16.0, srect.bottom() - 16.0),
                vec2(16.0, 16.0),
            );
            if selected {
                painter.circle_filled(resize_r.center(), 3.5, p.accent);
            }
        }

        // Groups expose the same four ports as cards; a card inside the group wins
        // the hit test so nested nodes stay easy to select and drag.
        let gnode_id = state.doc.nodes[gi].id.clone();
        let gnode = state.doc.nodes[gi].clone();
        let g_hovered = pointer_pos.is_some_and(|mp| srect.expand(8.0).contains(mp));
        let child_blocked = pointer_pos.is_some_and(|mp| {
            content_indices.iter().any(|&ci| {
                state
                    .viewport
                    .world_rect_to_screen(canvas_rect, node_world_rect(&state.doc.nodes[ci]))
                    .contains(mp)
            })
        });
        let connecting_from = state.connecting_from.as_ref().map(|(f, _)| f.as_str());
        let ports = paint_ports(
            PortPaint {
                painter: &painter,
                p,
                viewport: &state.viewport,
                canvas_rect,
                zoom,
                pointer_pos,
                pressed: primary_pressed,
                released: primary_released && state.connecting_from.is_some(),
                show: g_hovered || selected || state.connecting_from.is_some(),
                allow_hit: !child_blocked,
            },
            &gnode,
            connecting_from,
        );
        if ports.drag.is_some() {
            port_drag_started = ports.drag;
        }
        if ports.complete.is_some() {
            complete_connection_to = ports.complete;
        }
        if let Some((ref from_node_id, _)) = state.connecting_from {
            if primary_released
                && from_node_id != &gnode_id
                && !child_blocked
                && complete_connection_to.is_none()
                && pointer_pos.is_some_and(|mp| srect.contains(mp))
            {
                if let Some(from_n) = state.doc.nodes.iter().find(|n| &n.id == from_node_id) {
                    complete_connection_to =
                        Some((gnode_id.clone(), choose_best_sides(from_n, &gnode).1));
                }
            }
        }
    }

    // 3. Render Edges + hit test + live connection preview
    struct EdgeDraw {
        id: String,
        pts: Vec<Pos2>,
        draw_from_arrow: bool,
        draw_arrow: bool,
        label: Option<String>,
        color: Option<String>,
        label_rect: Option<Rect>,
    }
    let mut edge_draws = Vec::new();
    for e in &state.doc.edges {
        let Some(from_n) = state.doc.nodes.iter().find(|n| n.id == e.from_node) else {
            continue;
        };
        let Some(to_n) = state.doc.nodes.iter().find(|n| n.id == e.to_node) else {
            continue;
        };
        let (auto_from, auto_to) = choose_best_sides(from_n, to_n);
        let fs = e.from_side.unwrap_or(auto_from);
        let ts = e.to_side.unwrap_or(auto_to);
        let w0 = port_world_pos(from_n, fs);
        let w3 = port_world_pos(to_n, ts);
        let sp0 = state.viewport.world_to_screen(canvas_rect, w0);
        let sp3 = state.viewport.world_to_screen(canvas_rect, w3);
        let pts = edge_points_screen(sp0, fs, sp3, ts, e.style, zoom);
        let mut label_rect = None;
        if zoom >= 0.48 {
            if let Some(lbl) = e.label.as_deref().filter(|l| !l.trim().is_empty()) {
                let mid = pts[pts.len() / 2];
                let g = painter.layout_no_wrap(
                    lbl.trim().to_string(),
                    font_medium((11.0 * zoom).clamp(9.5, 13.0)),
                    p.text_secondary,
                );
                label_rect = Some(Rect::from_center_size(
                    mid,
                    vec2(g.size().x + 12.0, g.size().y + 6.0),
                ));
            }
        }
        edge_draws.push(EdgeDraw {
            id: e.id.clone(),
            pts,
            draw_from_arrow: e.from_end.unwrap_or(CanvasEnd::None) == CanvasEnd::Arrow,
            draw_arrow: e.to_end.unwrap_or(CanvasEnd::Arrow) == CanvasEnd::Arrow,
            label: e.label.clone(),
            color: e.color.clone(),
            label_rect,
        });
    }

    let mut hovered_edge_id: Option<String> = None;
    if let Some(mp) = pointer_pos {
        if canvas_rect.contains(mp) {
            let mut best = 10.5_f32;
            for ed in &edge_draws {
                if ed.label_rect.is_some_and(|lr| lr.expand(3.0).contains(mp)) {
                    hovered_edge_id = Some(ed.id.clone());
                    break;
                }
                let d = dist_to_polyline(&ed.pts, mp);
                if d < best {
                    best = d;
                    hovered_edge_id = Some(ed.id.clone());
                }
            }
        }
    }

    for ed in &edge_draws {
        let is_sel = state.selected_edge_id.as_deref() == Some(&ed.id);
        let is_hov = hovered_edge_id.as_deref() == Some(&ed.id);
        let custom_col = canvas_accent_color(p, ed.color.as_deref());
        let stroke_col = if is_sel {
            p.accent
        } else if is_hov {
            p.accent_hover
        } else {
            custom_col.unwrap_or(p.text_muted)
        };
        let sw = if is_sel || is_hov { 2.4_f32 } else { 1.6_f32 };
        painter.add(egui::Shape::line(
            ed.pts.clone(),
            Stroke::new(sw, stroke_col),
        ));
        let arrow_sz = (9.5 * zoom).clamp(6.5, 13.0);
        if ed.draw_arrow && ed.pts.len() >= 2 {
            let p_prev = ed.pts[ed.pts.len() - 2];
            let p_tip = ed.pts[ed.pts.len() - 1];
            draw_arrow_head(&painter, p_tip, p_tip - p_prev, stroke_col, arrow_sz);
        }
        if ed.draw_from_arrow && ed.pts.len() >= 2 {
            let p_tip = ed.pts[0];
            let p_next = ed.pts[1];
            draw_arrow_head(&painter, p_tip, p_tip - p_next, stroke_col, arrow_sz);
        }
        if zoom >= 0.48 {
            if let (Some(lbl), Some(lr)) = (
                ed.label.as_deref().filter(|l| !l.trim().is_empty()),
                ed.label_rect,
            ) {
                let g = painter.layout_no_wrap(
                    lbl.trim().to_string(),
                    font_medium((11.0 * zoom).clamp(9.5, 13.0)),
                    p.text_secondary,
                );
                painter.rect_filled(lr, CornerRadius::same(6), p.bg_elevated);
                painter.rect_stroke(
                    lr,
                    CornerRadius::same(6),
                    Stroke::new(1.0_f32, stroke_col),
                    egui::StrokeKind::Inside,
                );
                painter.galley(
                    pos2(
                        lr.center().x - g.size().x * 0.5,
                        lr.center().y - g.size().y * 0.5,
                    ),
                    g,
                    p.text_secondary,
                );
            }
        }
    }

    if let (Some((from_id, from_side)), Some(mp)) = (&state.connecting_from, pointer_pos) {
        if let Some(from_n) = state.doc.nodes.iter().find(|n| n.id == *from_id) {
            let w0 = port_world_pos(from_n, *from_side);
            let sp0 = state.viewport.world_to_screen(canvas_rect, w0);
            let dx = mp.x - sp0.x;
            let dy = mp.y - sp0.y;
            let hover_side = if dx.abs() >= dy.abs() {
                if dx >= 0.0 {
                    CanvasSide::Left
                } else {
                    CanvasSide::Right
                }
            } else if dy >= 0.0 {
                CanvasSide::Top
            } else {
                CanvasSide::Bottom
            };
            let pts = edge_points_screen(
                sp0,
                *from_side,
                mp,
                hover_side,
                CanvasEdgeStyle::Curved,
                zoom,
            );
            painter.add(egui::Shape::line(
                pts.clone(),
                Stroke::new(2.0_f32, p.accent),
            ));
            if pts.len() >= 2 {
                draw_arrow_head(&painter, mp, mp - pts[pts.len() - 2], p.accent, 9.0);
            }
        }
    }

    // 4. Content nodes (TextNode, FileNode, LinkNode)
    let mut open_external_target: Option<String> = None;
    let mut open_floating_target: Option<String> = None;
    let mut pointer_over_selected_card = false;
    let mut external_label_rects: Vec<(Rect, String)> = Vec::new();

    for &ci in &content_indices {
        let node = state.doc.nodes[ci].clone();
        let wrect = node_world_rect(&node);
        let srect = state.viewport.world_rect_to_screen(canvas_rect, wrect);
        if !canvas_rect.expand(40.0).intersects(srect) {
            continue;
        }

        let accent = canvas_accent_color(p, node.color.as_deref());
        let selected = state.is_node_selected(&node.id);
        let is_hovered = pointer_pos.is_some_and(|mp| srect.expand(8.0).contains(mp));
        let is_editing = state.editing_node_id.as_deref() == Some(&node.id);

        let card_fill = match accent {
            Some(c) => lerp_color(p.bg_elevated, c, if p.is_dark { 0.14 } else { 0.10 }),
            None => p.bg_elevated,
        };
        let border_col = if selected {
            p.accent
        } else {
            accent.unwrap_or(p.border_subtle)
        };
        let rad = (9.0 * zoom).clamp(4.0, 13.0);
        painter.rect_filled(
            srect,
            CornerRadius::same((rad).round().clamp(0.0, 255.0) as u8),
            card_fill,
        );
        painter.rect_stroke(
            srect,
            CornerRadius::same((rad).round().clamp(0.0, 255.0) as u8),
            Stroke::new(if selected { 2.0_f32 } else { 1.1_f32 }, border_col),
            egui::StrokeKind::Inside,
        );

        let pad = (11.0 * zoom).clamp(6.0, 15.0);
        let inner = srect.shrink(pad);
        let compact_lod = matches!(text_lod(zoom), TextLod::Compact { .. })
            || srect.height() < 48.0
            || srect.width() < 84.0;

        let card_painter = painter.with_clip_rect(canvas_rect.intersect(srect.shrink(2.5)));
        let card_foc_gate = egui::Id::unique(("canvas_card_foc", &node.id));

        if node.kind == CanvasNodeKind::File && !compact_lod {
            if let Some(fp) = node.file.as_deref() {
                if VaultFileKind::from_path(fp) == Some(VaultFileKind::Markdown) {
                    let lbl_text = notes
                        .iter()
                        .find(|n| n.path.eq_ignore_ascii_case(fp))
                        .map(|n| n.title.clone())
                        .unwrap_or_else(|| vault_file_stem(fp).to_string());
                    let lbl_font = font_medium((11.0 * zoom).clamp(9.5, 13.0));
                    let lbl_g = painter.layout_no_wrap(lbl_text, lbl_font, p.text_secondary);
                    let max_lbl_w = (srect.width() - 8.0).max(60.0);
                    let pill_w = (lbl_g.size().x + 34.0).min(max_lbl_w);
                    let pill_h = (lbl_g.size().y + 6.0).max(18.0);
                    let pill_r = Rect::from_min_size(
                        pos2(srect.left() + 2.0, srect.top() - pill_h - 4.0),
                        vec2(pill_w, pill_h),
                    );
                    if canvas_rect.intersects(pill_r) {
                        let lbl_hov = pointer_pos.is_some_and(|mp| pill_r.contains(mp));
                        painter.rect_filled(
                            pill_r,
                            CornerRadius::same(5),
                            if lbl_hov { p.bg_hover } else { p.bg_elevated },
                        );
                        painter.rect_stroke(
                            pill_r,
                            CornerRadius::same(5),
                            Stroke::new(
                                1.0_f32,
                                if selected || lbl_hov {
                                    p.accent
                                } else {
                                    p.border_hairline
                                },
                            ),
                            egui::StrokeKind::Inside,
                        );
                        let ic_r = Rect::from_center_size(
                            pos2(pill_r.left() + 10.0, pill_r.center().y),
                            vec2(11.0, 11.0),
                        );
                        draw_icon(&painter, ic_r, Icon::Document, p.accent_text);
                        let text_clip =
                            painter.with_clip_rect(canvas_rect.intersect(Rect::from_min_max(
                                pos2(pill_r.left() + 18.0, pill_r.top()),
                                pos2(pill_r.right() - 16.0, pill_r.bottom()),
                            )));
                        text_clip.galley(
                            pos2(
                                pill_r.left() + 18.0,
                                pill_r.center().y - lbl_g.size().y * 0.5,
                            ),
                            lbl_g,
                            if lbl_hov {
                                p.text_primary
                            } else {
                                p.text_secondary
                            },
                        );
                        let ext_r = Rect::from_center_size(
                            pos2(pill_r.right() - 9.0, pill_r.center().y),
                            vec2(10.0, 10.0),
                        );
                        draw_icon(&painter, ext_r, Icon::OutLink, p.accent_text);
                        external_label_rects.push((pill_r, fp.to_string()));
                    }
                }
            }
        }

        if compact_lod {
            reset_focus_gate(ui.ctx(), card_foc_gate);
            let px = match text_lod(zoom) {
                TextLod::Compact { px } => px,
                TextLod::Full { px } => px.min(11.0),
            };
            let row_h = (px * 1.35).max(1.0);
            let max_rows = ((inner.height() / row_h).floor() as usize).max(1);
            let mut job = egui::text::LayoutJob::single_section(
                node.display_title(),
                egui::TextFormat {
                    font_id: font_semibold(px),
                    color: p.text_primary,
                    ..Default::default()
                },
            );
            job.wrap = egui::text::TextWrapping {
                max_width: inner.width().max(16.0),
                max_rows,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            let g = card_painter.layout_job(job);
            card_painter.galley(inner.min, g, p.text_primary);
        } else if is_editing && node.kind == CanvasNodeKind::Text {
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(Layout::top_down(Align::LEFT)),
            );
            child.set_clip_rect(canvas_rect.intersect(srect));
            let ed_id = egui::Id::unique(("canvas_text_edit", node.id.clone()));
            let text_buf = state.doc.nodes[ci].text.get_or_insert_with(String::new);
            let (sc_changed, did_undo) =
                crate::ui::markdown_editor::handle_unicode_text_shortcuts(ui, ed_id, text_buf);
            let r = child.add(
                egui::TextEdit::multiline(text_buf)
                    .id(ed_id)
                    .frame(egui::Frame::NONE)
                    .font(font_body((12.5 * zoom).clamp(11.0, 16.0)))
                    .text_color(p.text_primary)
                    .desired_width(inner.width().max(40.0)),
            );
            crate::ui::markdown_editor::finish_unicode_text_shortcuts(
                ui,
                ed_id,
                text_buf,
                r.changed(),
                did_undo,
            );
            focus_once(child.ctx(), card_foc_gate, true, r.id);
            if sc_changed || r.changed() {
                dirty = true;
            }
        } else {
            reset_focus_gate(ui.ctx(), card_foc_gate);
            match node.kind {
                CanvasNodeKind::Text => {
                    let body = node.text.as_deref().unwrap_or("");
                    render_text_card_body(&card_painter, inner, zoom, p, body);
                }
                CanvasNodeKind::File => {
                    let file_path = node.file.as_deref().unwrap_or("");
                    let kind =
                        VaultFileKind::from_path(file_path).unwrap_or(VaultFileKind::Markdown);
                    if kind == VaultFileKind::Asset {
                        let img_area = srect.shrink((6.0 * zoom).clamp(4.0, 10.0));
                        if let Some((tex_id, img_sz)) = image_cache.get_or_load_with_profile(
                            ctx,
                            vault_dir,
                            file_path,
                            crate::ui::image_cache::ImageProfile::Thumb,
                        ) {
                            let scale = (img_area.width() / img_sz.x.max(1.0))
                                .min(img_area.height() / img_sz.y.max(1.0));
                            let disp = img_sz * scale;
                            let disp_r = Rect::from_center_size(img_area.center(), disp);
                            card_painter.image(
                                tex_id,
                                disp_r,
                                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                eframe::egui::Color32::WHITE,
                            );
                            if (is_hovered || selected) && zoom >= 0.48 {
                                let name = vault_file_stem(file_path).to_string();
                                let ng = card_painter.layout_no_wrap(
                                    name,
                                    font_mono((10.0 * zoom).clamp(8.5, 11.5)),
                                    p.text_primary,
                                );
                                let cap_r = Rect::from_min_size(
                                    pos2(inner.left(), inner.bottom() - ng.size().y - 6.0),
                                    vec2(
                                        (ng.size().x + 10.0).min(inner.width()),
                                        ng.size().y + 4.0,
                                    ),
                                );
                                card_painter.rect_filled(
                                    cap_r,
                                    CornerRadius::same(4),
                                    with_alpha(p.bg_elevated, 0.85),
                                );
                                card_painter.galley(
                                    pos2(cap_r.left() + 5.0, cap_r.top() + 2.0),
                                    ng,
                                    p.text_primary,
                                );
                            }
                        } else {
                            let ic_r = Rect::from_center_size(
                                img_area.center(),
                                vec2(26.0 * zoom, 26.0 * zoom),
                            );
                            draw_icon(&card_painter, ic_r, Icon::Image, p.text_muted);
                        }
                        if (is_hovered || selected) && zoom >= 0.48 {
                            let open_r = Rect::from_center_size(
                                pos2(inner.right() - 8.0, inner.top() + 8.0),
                                vec2(18.0, 18.0),
                            );
                            card_painter.rect_filled(
                                open_r,
                                CornerRadius::same(4),
                                with_alpha(p.bg_elevated, 0.85),
                            );
                            draw_icon(
                                &card_painter,
                                open_r.shrink(3.0),
                                Icon::Maximize,
                                p.accent_text,
                            );
                        }
                    } else if kind == VaultFileKind::Markdown {
                        let card_scroll_active = selected
                            && state.dragging_node.is_none()
                            && state.resizing_node.is_none()
                            && !state.file_picker_open
                            && state.convert_card_modal.is_none();
                        if card_scroll_active && pointer_pos.is_some_and(|mp| srect.contains(mp)) {
                            pointer_over_selected_card = true;
                        }
                        if let Some(note_data) =
                            resolve_embedded_note(file_path, md_ctx.embedded_notes)
                        {
                            let content_rect = srect.shrink((8.0 * zoom).clamp(5.0, 12.0));
                            let strict_clip = canvas_rect.intersect(srect.shrink(2.0));
                            if content_rect.width() >= 24.0
                                && content_rect.height() >= 24.0
                                && strict_clip.is_positive()
                            {
                                let mut child = ui.new_child(
                                    egui::UiBuilder::new()
                                        .max_rect(content_rect)
                                        .layout(Layout::top_down(Align::LEFT)),
                                );
                                child.set_clip_rect(strict_clip);
                                let scroll_h = content_rect.height().max(24.0);
                                let scroll_w = content_rect.width().max(32.0);
                                let allow_restore = state.pending_scroll_restore.remove(&node.id);
                                let mut scroll_area = egui::ScrollArea::vertical()
                                    .id_salt(("canvas_md_scroll", &node.id))
                                    .scroll(egui::Vec2b::new(
                                        card_scroll_active,
                                        card_scroll_active,
                                    ))
                                    .max_height(scroll_h);
                                if allow_restore {
                                    scroll_area = scroll_area.vertical_scroll_offset(node.scroll_y);
                                }
                                let scroll_out = scroll_area.show(&mut child, |ui| {
                                    ui.set_width(scroll_w);
                                    ui.set_max_width(scroll_w);
                                    if let Some(pv_act) = render_markdown_preview(
                                        ui,
                                        p,
                                        lang,
                                        md_ctx.today,
                                        &note_data.body,
                                        (13.5 * zoom).clamp(8.0, 18.0),
                                        md_ctx.heading_serif,
                                        md_ctx.resolved_titles,
                                        md_ctx.copied_code_hash,
                                        vault_dir,
                                        image_cache,
                                        md_ctx.embedded_boards,
                                        md_ctx.available_boards,
                                        md_ctx.embedded_notes,
                                        Some(&note_data.path),
                                    ) {
                                        if selected {
                                            match pv_act {
                                                PreviewAction::NavigateWikilink(target) => {
                                                    actions.push(
                                                        NoteAction::OpenOrCreateWikilink(target)
                                                            .into(),
                                                    );
                                                }
                                                PreviewAction::CopyCode(code) => {
                                                    actions
                                                        .push(ShellAction::CopyText(code).into());
                                                }
                                                PreviewAction::OpenImage(path) => {
                                                    actions.push(
                                                        ShellAction::OpenImageLightbox(path).into(),
                                                    );
                                                }
                                                _ => {}
                                            }
                                        }
                                    }
                                });
                                // Only a scrolled (selected) card owns its offset; otherwise an
                                // idle card would report 0 and wipe the saved position.
                                if card_scroll_active || allow_restore {
                                    let new_scroll = scroll_out.state.clamped_offset().y;
                                    if (new_scroll - node.scroll_y).abs() > 1.0 {
                                        if let Some(n) = state.doc.nodes.get_mut(ci) {
                                            n.scroll_y = new_scroll;
                                        }
                                        // Scrolling is an edit: it rides the canvas debounced autosave.
                                        if !allow_restore {
                                            dirty = true;
                                        }
                                    }
                                }
                                if (is_hovered || selected) && zoom >= 0.48 {
                                    let open_r = Rect::from_center_size(
                                        pos2(inner.right() - 8.0, inner.top() + 8.0),
                                        vec2(18.0, 18.0),
                                    );
                                    card_painter.rect_filled(
                                        open_r,
                                        CornerRadius::same(4),
                                        with_alpha(p.bg_elevated, 0.85),
                                    );
                                    draw_icon(
                                        &card_painter,
                                        open_r.shrink(3.0),
                                        Icon::Maximize,
                                        p.accent_text,
                                    );
                                }
                            }
                        } else {
                            let resolved_title = notes
                                .iter()
                                .find(|n| n.path.eq_ignore_ascii_case(file_path))
                                .map(|n| n.title.clone())
                                .unwrap_or_else(|| vault_file_stem(file_path).to_string());
                            let ic_r = Rect::from_center_size(
                                pos2(inner.left() + 8.0 * zoom, inner.top() + 9.0 * zoom),
                                vec2(14.0 * zoom, 14.0 * zoom),
                            );
                            draw_icon(
                                &card_painter,
                                ic_r,
                                Icon::Document,
                                accent.unwrap_or(p.accent_text),
                            );
                            let title_g = card_painter.layout(
                                resolved_title,
                                font_semibold((13.0 * zoom).clamp(10.0, 16.0)),
                                p.text_primary,
                                (inner.width() - 40.0 * zoom).max(40.0),
                            );
                            card_painter.galley(
                                pos2(inner.left() + 20.0 * zoom, inner.top()),
                                title_g,
                                p.text_primary,
                            );
                        }
                    } else {
                        let icon = match kind {
                            VaultFileKind::Board => Icon::Board,
                            VaultFileKind::Table => Icon::Table,
                            VaultFileKind::Canvas => Icon::Canvas,
                            VaultFileKind::Asset => Icon::Image,
                            VaultFileKind::EncryptedMarkdown => Icon::Lock,
                            VaultFileKind::Markdown => Icon::Document,
                        };
                        let resolved_title = notes
                            .iter()
                            .find(|n| n.path.eq_ignore_ascii_case(file_path))
                            .map(|n| n.title.clone())
                            .or_else(|| {
                                collections
                                    .iter()
                                    .find(|c| c.path.eq_ignore_ascii_case(file_path))
                                    .map(|c| c.title.clone())
                            })
                            .unwrap_or_else(|| vault_file_stem(file_path).to_string());
                        let resolved_excerpt = notes
                            .iter()
                            .find(|n| n.path.eq_ignore_ascii_case(file_path))
                            .map(|n| n.excerpt.clone())
                            .or_else(|| {
                                collections
                                    .iter()
                                    .find(|c| c.path.eq_ignore_ascii_case(file_path))
                                    .map(|c| c.excerpt.clone())
                            })
                            .unwrap_or_default();

                        let ic_r = Rect::from_center_size(
                            pos2(inner.left() + 8.0 * zoom, inner.top() + 9.0 * zoom),
                            vec2(14.0 * zoom, 14.0 * zoom),
                        );
                        draw_icon(&card_painter, ic_r, icon, accent.unwrap_or(p.accent_text));

                        let title_g = card_painter.layout(
                            resolved_title,
                            font_semibold((13.0 * zoom).clamp(10.0, 16.0)),
                            p.text_primary,
                            (inner.width() - 40.0 * zoom).max(40.0),
                        );
                        let title_h = title_g.size().y;
                        card_painter.galley(
                            pos2(inner.left() + 20.0 * zoom, inner.top()),
                            title_g,
                            p.text_primary,
                        );

                        let path_y = inner.top() + title_h + 3.0 * zoom;
                        let path_g = card_painter.layout_no_wrap(
                            file_path.to_string(),
                            font_mono((10.0 * zoom).clamp(8.5, 12.0)),
                            p.text_muted,
                        );
                        card_painter.galley(pos2(inner.left(), path_y), path_g, p.text_muted);

                        if !resolved_excerpt.is_empty() && path_y + 22.0 < inner.bottom() {
                            let ex_g = card_painter.layout(
                                resolved_excerpt,
                                font_body((11.5 * zoom).clamp(9.0, 14.0)),
                                p.text_secondary,
                                inner.width().max(40.0),
                            );
                            card_painter.galley(
                                pos2(inner.left(), path_y + 17.0 * zoom),
                                ex_g,
                                p.text_secondary,
                            );
                        }

                        // External jump icon at top-right (hit-tested below)
                        let open_r = Rect::from_center_size(
                            pos2(inner.right() - 8.0, inner.top() + 8.0),
                            vec2(18.0, 18.0),
                        );
                        draw_icon(
                            &card_painter,
                            open_r.shrink(3.0),
                            Icon::OutLink,
                            p.accent_text,
                        );
                    }
                }
                CanvasNodeKind::Link | CanvasNodeKind::Group => {
                    let lbl = node.display_title();
                    let g = card_painter.layout(
                        lbl,
                        font_medium((12.5 * zoom).clamp(10.0, 15.0)),
                        p.accent_text,
                        inner.width().max(40.0),
                    );
                    card_painter.galley(inner.min, g, p.accent_text);
                }
            }
        }

        // Connection Ports (show on hover/selected or while actively dragging a connection)
        let connecting_from = state.connecting_from.as_ref().map(|(f, _)| f.as_str());
        let ports = paint_ports(
            PortPaint {
                painter: &painter,
                p,
                viewport: &state.viewport,
                canvas_rect,
                zoom,
                pointer_pos,
                pressed: primary_pressed,
                released: primary_released && state.connecting_from.is_some(),
                show: is_hovered || selected || state.connecting_from.is_some(),
                allow_hit: true,
            },
            &node,
            connecting_from,
        );
        if ports.drag.is_some() {
            port_drag_started = ports.drag;
        }
        if ports.complete.is_some() {
            complete_connection_to = ports.complete;
        }

        // Drop connection anywhere on card body
        if let Some((ref from_id, _)) = state.connecting_from {
            if primary_released
                && from_id != &node.id
                && pointer_pos.is_some_and(|mp| srect.contains(mp))
                && complete_connection_to.is_none()
            {
                let side = if let Some(from_n) = state.doc.nodes.iter().find(|n| n.id == *from_id) {
                    choose_best_sides(from_n, &node).1
                } else {
                    CanvasSide::Left
                };
                complete_connection_to = Some((node.id.clone(), side));
            }
        }

        // Bottom-right resize corner
        let resize_r = Rect::from_min_size(
            pos2(srect.right() - 16.0, srect.bottom() - 16.0),
            vec2(16.0, 16.0),
        );
        if selected || is_hovered {
            painter.circle_filled(
                resize_r.center(),
                3.2,
                if selected { p.accent } else { p.text_muted },
            );
        }
    }

    // FigCraft-style `+` handles around a single selected object.
    let mut plus_buttons: Vec<(CanvasSide, Rect)> = Vec::new();
    if state.connecting_from.is_none()
        && state.editing_node_id.is_none()
        && zoom >= 0.35
        && state.selected_node_ids_vec().len() == 1
    {
        if let Some(sel_id) = state.selected_node_id.clone() {
            if let Some(node) = state.doc.nodes.iter().find(|n| n.id == sel_id) {
                let srect = state
                    .viewport
                    .world_rect_to_screen(canvas_rect, node_world_rect(node));
                for side in [
                    CanvasSide::Top,
                    CanvasSide::Right,
                    CanvasSide::Bottom,
                    CanvasSide::Left,
                ] {
                    let center = srect.center() + side_tangent(side) * plus_offset(srect, side);
                    let hit = Rect::from_center_size(center, vec2(18.0, 18.0));
                    let hov = pointer_pos.is_some_and(|mp| hit.contains(mp));
                    painter.circle_filled(center, if hov { 10.0 } else { 9.0 }, p.bg_elevated);
                    painter.circle_stroke(
                        center,
                        if hov { 10.0 } else { 9.0 },
                        Stroke::new(1.4_f32, if hov { p.accent_hover } else { p.accent }),
                    );
                    draw_icon(
                        &painter,
                        Rect::from_center_size(center, vec2(10.0, 10.0)),
                        Icon::Plus,
                        p.accent_text,
                    );
                    ui.interact(
                        hit,
                        egui::Id::unique(("canvas_plus", node.id.as_str(), side)),
                        Sense::hover(),
                    )
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .on_hover_text(s.canvas_add_child);
                    plus_buttons.push((side, hit));
                }
            }
        }
    }

    if let Some((to_id, to_side)) = complete_connection_to {
        if let Some((from_id, from_side)) = state.connecting_from.take() {
            state.push_undo();
            if let Some(eid) =
                state
                    .doc
                    .add_edge(&from_id, Some(from_side), &to_id, Some(to_side), None)
            {
                state.select_single_edge(eid);
                state.edge_label_draft.clear();
                dirty = true;
            }
        }
    } else if primary_released {
        if let Some((from_id, from_side)) = state.connecting_from.take() {
            if let (Some(_mp), Some(wp)) = (pointer_pos, pointer_world) {
                let far_enough = state
                    .doc
                    .nodes
                    .iter()
                    .find(|n| n.id == from_id)
                    .is_some_and(|fn_node| wp.distance(port_world_pos(fn_node, from_side)) >= 40.0);
                if far_enough {
                    state.push_undo();
                    let new_id = state.doc.add_text_node(
                        snap(wp.x - 120.0, state.snap_to_grid),
                        snap(wp.y - 60.0, state.snap_to_grid),
                        if lang == Lang::Ru {
                            "Новая карточка"
                        } else {
                            "New card"
                        },
                        Some("5"),
                    );
                    let to_side = match from_side {
                        CanvasSide::Right => CanvasSide::Left,
                        CanvasSide::Left => CanvasSide::Right,
                        CanvasSide::Bottom => CanvasSide::Top,
                        CanvasSide::Top => CanvasSide::Bottom,
                    };
                    let _ =
                        state
                            .doc
                            .add_edge(&from_id, Some(from_side), &new_id, Some(to_side), None);
                    state.select_single_node(new_id.clone());
                    state.editing_node_id = Some(new_id);
                    dirty = true;
                }
            }
        }
    }

    // Strict top-down Z-order hit-testing on press, secondary-click, and double-click
    // Layer order: 1. Content Nodes -> 2. Edges -> 3. Group Nodes
    let mut hit_handled = false;
    if let Some((fid, fside)) = port_drag_started {
        state.connecting_from = Some((fid, fside));
        state.pressed_on_empty_bg = false;
        hit_handled = true;
    }

    if !hit_handled && primary_pressed && state.connecting_from.is_none() {
        if let Some(mp) = pointer_pos {
            if let Some(&(side, _)) = plus_buttons.iter().find(|(_, r)| r.contains(mp)) {
                if let Some(src_id) = state.selected_node_id.clone() {
                    if let Some(src) = state.doc.nodes.iter().find(|n| n.id == src_id) {
                        let target =
                            plus_target_rect(node_world_rect(src), side, 44.0, vec2(240.0, 120.0));
                        state.push_undo();
                        let new_id = state.doc.add_text_node(
                            snap(target.left(), state.snap_to_grid),
                            snap(target.top(), state.snap_to_grid),
                            if lang == Lang::Ru {
                                "Новая карточка"
                            } else {
                                "New card"
                            },
                            Some("5"),
                        );
                        let _ = state.doc.add_edge(
                            &src_id,
                            Some(side),
                            &new_id,
                            Some(opposite_side(side)),
                            None,
                        );
                        state.select_single_node(new_id.clone());
                        state.editing_node_id = Some(new_id);
                        dirty = true;
                        hit_handled = true;
                    }
                }
            }
        }
    }

    if !hit_handled && primary_pressed {
        if let Some(mp) = pointer_pos {
            let mut hit_any = false;
            // 0. External note filename labels above .md File cards
            for (lbl_r, fp) in external_label_rects.iter().rev() {
                if lbl_r.contains(mp) {
                    open_external_target = Some(fp.clone());
                    hit_any = true;
                    break;
                }
            }

            // 1. Content nodes (topmost first); the hand tool pans over them
            if !hit_any && !state.hand_mode {
                for &ci in content_indices.iter().rev() {
                    let node = state.doc.nodes[ci].clone();
                    if state.editing_node_id.as_deref() == Some(&node.id) {
                        let srect = state
                            .viewport
                            .world_rect_to_screen(canvas_rect, node_world_rect(&node));
                        if srect.contains(mp) {
                            hit_any = true;
                            break;
                        }
                        continue;
                    }
                    let srect = state
                        .viewport
                        .world_rect_to_screen(canvas_rect, node_world_rect(&node));
                    let resize_r = Rect::from_min_size(
                        pos2(srect.right() - 16.0, srect.bottom() - 16.0),
                        vec2(16.0, 16.0),
                    );
                    let pad = (11.0 * zoom).clamp(6.0, 15.0);
                    let inner = srect.shrink(pad);
                    let open_r = Rect::from_center_size(
                        pos2(inner.right() - 8.0, inner.top() + 8.0),
                        vec2(18.0, 18.0),
                    );

                    let is_md_file = node.kind == CanvasNodeKind::File
                        && node.file.as_deref().is_some_and(|fp| {
                            VaultFileKind::from_path(fp) == Some(VaultFileKind::Markdown)
                        });
                    if node.kind == CanvasNodeKind::File
                        && !is_md_file
                        && zoom >= 0.48
                        && open_r.contains(mp)
                    {
                        if let Some(fp) = &node.file {
                            open_external_target = Some(fp.clone());
                        }
                        hit_any = true;
                        break;
                    } else if is_md_file && zoom >= 0.48 && open_r.contains(mp) {
                        if let Some(fp) = &node.file {
                            open_floating_target = Some(fp.clone());
                        }
                        hit_any = true;
                        break;
                    } else if resize_r.contains(mp) {
                        state.select_single_node(node.id.clone());
                        state.editing_node_id = None;
                        if let Some(wp) = pointer_world {
                            state.resizing_node = Some(ResizingNode {
                                node_id: node.id,
                                start_world: wp,
                                orig_size: vec2(node.width, node.height),
                            });
                        }
                        hit_any = true;
                        break;
                    } else if srect.contains(mp) {
                        let ctrl_held = ctx.input(|i| i.modifiers.command);
                        if ctrl_held {
                            state.toggle_node_selection(node.id.clone());
                            state.editing_node_id = None;
                        } else if state.is_node_selected(&node.id)
                            && state.selected_node_ids_vec().len() > 1
                        {
                            state.editing_node_id = None;
                            if let Some(wp) = pointer_world {
                                let orig_positions = state
                                    .selected_node_ids_vec()
                                    .into_iter()
                                    .filter_map(|sid| {
                                        state
                                            .doc
                                            .nodes
                                            .iter()
                                            .find(|n| n.id == sid)
                                            .map(|n| (sid, pos2(n.x, n.y)))
                                    })
                                    .collect();
                                state.dragging_node = Some(DraggingNode {
                                    start_world: wp,
                                    orig_positions,
                                });
                            }
                        } else {
                            state.select_single_node(node.id.clone());
                            state.editing_node_id = None;
                            if let Some(wp) = pointer_world {
                                state.dragging_node = Some(DraggingNode {
                                    start_world: wp,
                                    orig_positions: vec![(node.id, pos2(node.x, node.y))],
                                });
                            }
                        }
                        hit_any = true;
                        break;
                    }
                }
            }

            // 2. Edges (sit ABOVE Groups so edges inside a group are always selectable)
            if !hit_any {
                if let Some(eid) = hovered_edge_id.clone() {
                    state.clear_selection();
                    state.selected_edge_id = Some(eid.clone());
                    state.editing_node_id = None;
                    state.edge_label_draft = state
                        .doc
                        .edges
                        .iter()
                        .find(|e| e.id == eid)
                        .and_then(|e| e.label.clone())
                        .unwrap_or_default();
                    hit_any = true;
                }
            }

            // 3. Group nodes (smallest/topmost first)
            if !hit_any && !state.hand_mode {
                for &gi in group_indices.iter().rev() {
                    let gnode = &state.doc.nodes[gi];
                    let srect = state
                        .viewport
                        .world_rect_to_screen(canvas_rect, node_world_rect(gnode));
                    let header_h = (28.0 * zoom).clamp(18.0, 32.0);
                    let header_rect = Rect::from_min_size(srect.min, vec2(srect.width(), header_h));
                    let pill_hit = Rect::from_min_size(
                        pos2(srect.left(), srect.top() - 14.0 * zoom),
                        vec2(
                            (srect.width() * 0.7).clamp(72.0, 220.0),
                            header_h + 14.0 * zoom,
                        ),
                    );
                    let resize_r = Rect::from_min_size(
                        pos2(srect.right() - 16.0, srect.bottom() - 16.0),
                        vec2(16.0, 16.0),
                    );
                    let on_border =
                        srect.expand(4.0).contains(mp) && !srect.shrink(10.0).contains(mp);

                    if state.is_node_selected(&gnode.id) && resize_r.contains(mp) {
                        let nid = gnode.id.clone();
                        state.resizing_node = Some(ResizingNode {
                            node_id: nid,
                            start_world: pointer_world.unwrap_or(mp),
                            orig_size: vec2(gnode.width, gnode.height),
                        });
                        hit_any = true;
                        break;
                    } else if header_rect.union(pill_hit).contains(mp) || on_border {
                        let gid = gnode.id.clone();
                        let grect = node_world_rect(gnode);
                        let gpos = pos2(gnode.x, gnode.y);
                        state.select_single_node(gid.clone());
                        state.editing_node_id = None;
                        if let Some(wp) = pointer_world {
                            let mut orig_positions = vec![(gid, gpos)];
                            for child in &state.doc.nodes {
                                if child.kind != CanvasNodeKind::Group {
                                    let cc = pos2(
                                        child.x + child.width * 0.5,
                                        child.y + child.height * 0.5,
                                    );
                                    if grect.contains(cc) {
                                        orig_positions
                                            .push((child.id.clone(), pos2(child.x, child.y)));
                                    }
                                }
                            }
                            state.dragging_node = Some(DraggingNode {
                                start_world: wp,
                                orig_positions,
                            });
                        }
                        hit_any = true;
                        break;
                    } else if srect.contains(mp) {
                        let shift_held = ctx.input(|i| i.modifiers.shift);
                        if state.marquee_mode || shift_held {
                            break;
                        }
                        let gid = gnode.id.clone();
                        state.select_single_node(gid);
                        state.editing_node_id = None;
                        hit_any = true;
                        break;
                    }
                }
            }

            if !hit_any
                && !state.hand_mode
                && (state.marquee_mode || ctx.input(|i| i.modifiers.shift))
            {
                if let Some(wp) = pointer_world {
                    state.marquee_start_world = Some(wp);
                    state.marquee_current_world = Some(wp);
                }
                state.pressed_on_empty_bg = false;
                hit_handled = true;
            } else {
                state.pressed_on_empty_bg = !hit_any;
                hit_handled = hit_any;
            }
        }
    }

    // Handle Double-click INDEPENDENTLY of primary_pressed so release fires cleanly!
    if double_clicked {
        if let Some(mp) = pointer_pos {
            let mut dc_handled = false;
            let mut hit_content: Option<(String, CanvasNodeKind, Option<String>)> = None;
            for &ci in content_indices.iter().rev() {
                let node = &state.doc.nodes[ci];
                let srect = state
                    .viewport
                    .world_rect_to_screen(canvas_rect, node_world_rect(node));
                if srect.contains(mp) {
                    hit_content = Some((node.id.clone(), node.kind, node.file.clone()));
                    break;
                }
            }
            if let Some((node_id, kind, file)) = hit_content {
                state.select_single_node(node_id.clone());
                if kind == CanvasNodeKind::Text {
                    state.push_undo();
                    state.editing_node_id = Some(node_id);
                } else if kind == CanvasNodeKind::File {
                    if let Some(fp) = file {
                        open_external_target = Some(fp);
                    }
                }
                dc_handled = true;
            }
            if !dc_handled {
                if let Some(eid) = hovered_edge_id.clone() {
                    state.select_single_edge(eid.clone());
                    state.editing_node_id = None;
                    state.edge_label_draft = state
                        .doc
                        .edges
                        .iter()
                        .find(|e| e.id == eid)
                        .and_then(|e| e.label.clone())
                        .unwrap_or_default();
                    state.focus_edge_label_next = true;
                    dc_handled = true;
                }
            }
            if !dc_handled {
                let mut hit_group: Option<String> = None;
                for &gi in group_indices.iter().rev() {
                    let gnode = &state.doc.nodes[gi];
                    let srect = state
                        .viewport
                        .world_rect_to_screen(canvas_rect, node_world_rect(gnode));
                    let header_h = (28.0 * zoom).clamp(18.0, 32.0);
                    let pill_hit = Rect::from_min_size(
                        pos2(srect.left(), srect.top() - 14.0 * zoom),
                        vec2(
                            (srect.width() * 0.7).clamp(72.0, 220.0),
                            header_h + 14.0 * zoom,
                        ),
                    );
                    if srect.contains(mp) || pill_hit.contains(mp) {
                        hit_group = Some(gnode.id.clone());
                        break;
                    }
                }
                if let Some(gid) = hit_group {
                    state.push_undo();
                    state.select_single_node(gid.clone());
                    state.editing_node_id = Some(gid);
                    dc_handled = true;
                }
            }
            if !dc_handled {
                if let Some(wp) = pointer_world {
                    state.push_undo();
                    let id = state.doc.add_text_node(
                        snap(wp.x - 115.0, state.snap_to_grid),
                        snap(wp.y - 58.0, state.snap_to_grid),
                        if lang == Lang::Ru {
                            "Новая карточка"
                        } else {
                            "New card"
                        },
                        Some("5"),
                    );
                    state.select_single_node(id.clone());
                    state.editing_node_id = Some(id);
                    dirty = true;
                }
            }
        }
    }

    // Handle Right-click Context Menu
    if secondary_clicked {
        if let (Some(mp), Some(wp)) = (pointer_pos, pointer_world) {
            let mut hit_node: Option<String> = None;
            for &ci in content_indices.iter().rev() {
                let srect = state
                    .viewport
                    .world_rect_to_screen(canvas_rect, node_world_rect(&state.doc.nodes[ci]));
                if srect.contains(mp) {
                    hit_node = Some(state.doc.nodes[ci].id.clone());
                    break;
                }
            }
            state.context_menu_pos = Some(mp);
            state.context_menu_world = wp;
            if let Some(nid) = hit_node {
                state.select_single_node(nid.clone());
                state.context_menu_node = Some(nid);
                state.context_menu_edge = None;
            } else if let Some(eid) = hovered_edge_id.clone() {
                state.select_single_edge(eid.clone());
                state.context_menu_node = None;
                state.context_menu_edge = Some(eid);
            } else {
                let mut hit_group: Option<String> = None;
                for &gi in group_indices.iter().rev() {
                    let srect = state
                        .viewport
                        .world_rect_to_screen(canvas_rect, node_world_rect(&state.doc.nodes[gi]));
                    if srect.contains(mp) {
                        hit_group = Some(state.doc.nodes[gi].id.clone());
                        break;
                    }
                }
                if let Some(gid) = hit_group {
                    state.select_single_node(gid.clone());
                    state.context_menu_node = Some(gid);
                    state.context_menu_edge = None;
                } else {
                    state.context_menu_node = None;
                    state.context_menu_edge = None;
                }
            }
        }
    }

    if let Some(path) = open_floating_target {
        actions.push(NoteAction::OpenFloatingNote(path).into());
    }

    if let Some(target_path) = open_external_target {
        match VaultFileKind::from_path(&target_path) {
            Some(VaultFileKind::Board | VaultFileKind::Table) => {
                actions.push(CollectionAction::OpenCollection(target_path).into());
            }
            Some(VaultFileKind::Canvas) => {
                actions.push(CanvasAction::OpenCanvas(target_path).into());
            }
            Some(VaultFileKind::Asset) => {
                actions.push(ShellAction::OpenImageLightbox(target_path).into());
            }
            _ => {
                actions.push(NoteAction::OpenNote(target_path).into());
            }
        }
    }

    // Smart alignment guides & active marquee rectangle
    for &gx in &state.smart_guides_x {
        let sx = state.viewport.world_to_screen(canvas_rect, pos2(gx, 0.0)).x;
        painter.line_segment(
            [pos2(sx, canvas_rect.top()), pos2(sx, canvas_rect.bottom())],
            Stroke::new(1.0_f32, with_alpha(p.accent, 0.72)),
        );
    }
    for &gy in &state.smart_guides_y {
        let sy = state.viewport.world_to_screen(canvas_rect, pos2(0.0, gy)).y;
        painter.line_segment(
            [pos2(canvas_rect.left(), sy), pos2(canvas_rect.right(), sy)],
            Stroke::new(1.0_f32, with_alpha(p.accent, 0.72)),
        );
    }

    if let Some(m_start) = state.marquee_start_world {
        if let Some(wp) = pointer_world {
            state.marquee_current_world = Some(wp);
        }
        let m_end = state.marquee_current_world.unwrap_or(m_start);
        let world_box = Rect::from_two_pos(m_start, m_end);
        let screen_box = state.viewport.world_rect_to_screen(canvas_rect, world_box);
        if primary_down {
            painter.rect_filled(
                screen_box,
                CornerRadius::same(3),
                with_alpha(p.accent, 0.14),
            );
            painter.rect_stroke(
                screen_box,
                CornerRadius::same(3),
                Stroke::new(1.2_f32, p.accent),
                egui::StrokeKind::Inside,
            );
            ctx.set_cursor_icon(CursorIcon::Crosshair);
        } else {
            if world_box.width() > 4.0 || world_box.height() > 4.0 {
                let mut picked: Vec<String> = state
                    .doc
                    .nodes
                    .iter()
                    .filter(|n| {
                        n.kind != CanvasNodeKind::Group && world_box.intersects(node_world_rect(n))
                    })
                    .map(|n| n.id.clone())
                    .collect();
                if picked.is_empty() {
                    picked = state
                        .doc
                        .nodes
                        .iter()
                        .filter(|n| world_box.intersects(node_world_rect(n)))
                        .map(|n| n.id.clone())
                        .collect();
                }
                state.clear_selection();
                state.selected_node_ids = picked.iter().cloned().collect();
                state.selected_node_id = picked.first().cloned();
            }
            state.marquee_start_world = None;
            state.marquee_current_world = None;
        }
    }

    // Background Pan / Zoom & Safe Single-Click Deselect (only if pressed on empty bg!)
    let allow_pan = state.dragging_node.is_none()
        && state.resizing_node.is_none()
        && state.connecting_from.is_none()
        && state.marquee_start_world.is_none()
        && state.editing_node_id.is_none();
    state.viewport.handle_pan_zoom_ex(
        ui,
        canvas_rect,
        &bg_resp,
        allow_pan,
        false,
        !pointer_over_selected_card,
    );
    if clicked {
        if state.pressed_on_empty_bg && !hit_handled {
            state.clear_selection();
            state.editing_node_id = None;
        }
        state.pressed_on_empty_bg = false;
    } else if primary_released {
        state.pressed_on_empty_bg = false;
    }

    if let Some(drag) = crate::ui::active_workspace_drag(ctx) {
        let _ = drag;
        if ctx
            .pointer_hover_pos()
            .is_some_and(|pos| canvas_rect.contains(pos))
        {
            let zone = canvas_rect.shrink(6.0);
            ui.painter().rect_stroke(
                zone,
                CornerRadius::same(10),
                Stroke::new(1.8_f32, p.accent),
                egui::StrokeKind::Inside,
            );
            let lbl = match lang {
                Lang::Ru => "Отпустите, чтобы добавить карточку на холст",
                Lang::En => "Drop to add file card to canvas",
            };
            let g = ctx
                .fonts_mut(|f| f.layout_no_wrap(lbl.to_string(), font_medium(12.0), p.accent_text));
            let pill_r = Rect::from_center_size(
                pos2(zone.center().x, zone.top() + 26.0),
                vec2(g.size().x + 24.0, 28.0),
            );
            ui.painter()
                .rect_filled(pill_r, CornerRadius::same(8), p.bg_elevated);
            ui.painter().rect_stroke(
                pill_r,
                CornerRadius::same(8),
                Stroke::new(1.0_f32, p.accent),
                egui::StrokeKind::Inside,
            );
            ui.painter().galley(
                pos2(
                    pill_r.center().x - g.size().x * 0.5,
                    pill_r.center().y - g.size().y * 0.5,
                ),
                g,
                p.accent_text,
            );
        }
    }
    if let Some(drop) = crate::ui::take_workspace_drop_in(ctx, canvas_rect) {
        let wp = state.viewport.screen_to_world(canvas_rect, drop.pos);
        state.push_undo();
        let id = state.doc.add_file_node(
            snap(wp.x - 120.0, state.snap_to_grid),
            snap(wp.y - 56.0, state.snap_to_grid),
            &drop.payload.path,
            Some("2"),
        );
        state.select_single_node(id);
        dirty = true;
    }

    if panels::render_canvas_hud_panels(ui, p, lang, layout, state, canvas_rect, &mut actions) {
        dirty = true;
    }

    // 8. Interactive Mini-Map (zoom controls live in the bottom dock)
    if !layout.is_mobile()
        && canvas_rect.width() >= 640.0
        && state.show_minimap
        && !state.doc.nodes.is_empty()
    {
        render_canvas_minimap(ui, canvas_rect, p, state, bounds);
    } else {
        ctx.data_mut(|d| d.remove::<Rect>(egui::Id::unique("c_hud_block_minimap")));
    }

    // 8b. Right-Click Context Menu
    if state.context_menu_pos.is_some() {
        if render_canvas_context_menu(ctx, p, lang, state, &mut actions) {
            dirty = true;
        }
    } else {
        ctx.data_mut(|d| d.remove::<Rect>(egui::Id::unique("c_hud_block_ctx")));
    }

    // 9. File Picker Overlay (drop Note / Board / Table onto Canvas)
    let fp_gate_id = egui::Id::unique("canvas_fp_foc_gate");
    if state.file_picker_open {
        if render_file_picker_modal(ctx, p, lang, state, notes, collections, fp_gate_id) {
            dirty = true;
        }
    } else {
        reset_focus_gate(ctx, fp_gate_id);
    }

    panels::render_convert_to_note_modal(ctx, p, lang, state, &mut actions);

    if dirty {
        actions.push(CanvasAction::MarkCanvasDirty.into());
    }

    actions
}
