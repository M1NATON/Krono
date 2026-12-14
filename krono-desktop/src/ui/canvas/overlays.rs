use crate::i18n::{strings, Lang};
use crate::storage::index::CollectionMeta;
use crate::ui::components::{
    context_menu_row, focus_once, hairline_h, icon_button, styled_text_input,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Layout, Margin, Pos2, Rect,
    Sense, Stroke, Ui,
};
use krono_core::{
    canvas::{suggest_note_title_from_card, CanvasEnd, CanvasNode, CanvasNodeKind},
    note::NoteMeta,
    path::VaultFileKind,
};

use super::geometry::{
    canvas_accent_color, node_world_rect, snap, text_lod, TextLod, PALETTE_SWATCHES,
};
use super::state::CanvasEditorState;

use crate::ui::CanvasAction;
use crate::ui::NoteAction;
use crate::ui::ShellAction;

pub(super) fn render_text_card_body(
    painter: &egui::Painter,
    inner: Rect,
    zoom: f32,
    p: &ThemePalette,
    body: &str,
) {
    let base_px = match text_lod(zoom) {
        TextLod::Full { px } | TextLod::Compact { px } => px,
    };
    let wrap_w = (inner.width() - 2.0).max(16.0);
    let line_gap = (base_px * 0.35).clamp(2.5, 8.5);
    let empty_gap = (base_px * 0.55).clamp(4.0, 12.0);
    let mut y = inner.top();
    for (li, raw_line) in body.lines().enumerate() {
        if y > inner.bottom() - (6.0 * zoom).max(2.0) {
            break;
        }
        let trimmed = raw_line.trim();
        if trimmed.is_empty() {
            y += empty_gap;
            continue;
        }

        // Visual checklist checkboxes for `- [ ] ` and `- [x] `
        if let Some((done, rest)) = trimmed
            .strip_prefix("- [ ] ")
            .map(|r| (false, r))
            .or_else(|| trimmed.strip_prefix("- [x] ").map(|r| (true, r)))
            .or_else(|| trimmed.strip_prefix("- [X] ").map(|r| (true, r)))
        {
            let font_sz = (base_px * 0.96).clamp(8.5, 23.0);
            let box_sz = (12.0 * zoom).clamp(6.0, 18.0);
            let box_r =
                Rect::from_min_size(pos2(inner.left(), y + 2.0 * zoom), vec2(box_sz, box_sz));
            if done {
                painter.rect_filled(box_r, CornerRadius::same(2), p.accent);
                draw_icon(painter, box_r.shrink(1.5), Icon::Check, Color32::WHITE);
            } else {
                painter.rect_stroke(
                    box_r,
                    CornerRadius::same(2),
                    Stroke::new(1.1_f32, p.border_strong),
                    egui::StrokeKind::Inside,
                );
            }
            let text_col = if done { p.text_muted } else { p.text_primary };
            let indent_x = box_sz + 6.0 * zoom;
            let g = painter.layout(
                rest.to_string(),
                font_body(font_sz),
                text_col,
                (inner.width() - indent_x - 2.0).max(16.0),
            );
            let gh = g.size().y.max(box_sz);
            painter.galley(pos2(inner.left() + indent_x, y), g, text_col);
            y += gh + line_gap;
            continue;
        }

        let is_h = trimmed.starts_with('#');
        let display = if is_h {
            trimmed.trim_start_matches('#').trim().to_string()
        } else {
            trimmed.to_string()
        };
        let font_sz = if is_h || li == 0 {
            (base_px * 1.10).clamp(9.5, 26.4)
        } else {
            base_px
        };
        let font = if is_h || li == 0 {
            font_semibold(font_sz)
        } else {
            font_body(font_sz)
        };
        let col = p.text_primary;
        let g = painter.layout(display, font, col, wrap_w);
        let gh = g.size().y;
        painter.galley(pos2(inner.left(), y), g, col);
        y += gh + line_gap;
    }
}

pub(super) fn render_compact_card_text(
    painter: &egui::Painter,
    inner: Rect,
    srect: Rect,
    base_px: f32,
    p: &ThemePalette,
    node: &CanvasNode,
) {
    let px = if srect.height() < 34.0 {
        10.0
    } else {
        base_px.clamp(11.5, 12.5)
    };
    let row_h = (px * 1.35).max(1.0);
    let max_rows = ((inner.height() / row_h).floor() as usize).max(1);
    let mut job = egui::text::LayoutJob::default();
    if node.kind == CanvasNodeKind::Text {
        let mut lines = node
            .text
            .as_deref()
            .unwrap_or("")
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty());
        if let Some(first) = lines.next() {
            let head = first.trim_start_matches('#').trim();
            let head_str = if head.is_empty() { first } else { head };
            job.append(
                head_str,
                0.0,
                egui::TextFormat {
                    font_id: font_semibold(px),
                    color: p.text_primary,
                    ..Default::default()
                },
            );
            let rest: Vec<&str> = lines
                .map(|l| {
                    let s = l.trim_start_matches('#').trim();
                    if s.is_empty() {
                        l
                    } else {
                        s
                    }
                })
                .collect();
            if !rest.is_empty() {
                job.append(
                    &format!("\n{}", rest.join("\n")),
                    0.0,
                    egui::TextFormat {
                        font_id: font_body(px),
                        color: p.text_primary,
                        ..Default::default()
                    },
                );
            }
        } else {
            job.append(
                &node.display_title(),
                0.0,
                egui::TextFormat {
                    font_id: font_semibold(px),
                    color: p.text_primary,
                    ..Default::default()
                },
            );
        }
    } else {
        job.append(
            &node.display_title(),
            0.0,
            egui::TextFormat {
                font_id: font_semibold(px),
                color: p.text_primary,
                ..Default::default()
            },
        );
    }
    job.wrap = egui::text::TextWrapping {
        max_width: (inner.width() - 2.0).max(16.0),
        max_rows,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let g = painter.layout_job(job);
    painter.galley(inner.min, g, p.text_primary);
}

pub(super) fn render_canvas_minimap(
    ui: &mut Ui,
    canvas_rect: Rect,
    p: &ThemePalette,
    state: &mut CanvasEditorState,
    bounds: Option<Rect>,
) {
    let Some(wb) = bounds else {
        return;
    };
    let map_w = 148.0;
    let map_h = 94.0;
    if canvas_rect.width() < 440.0 || canvas_rect.height() < 260.0 {
        return;
    }
    let map_rect = Rect::from_min_size(
        pos2(
            canvas_rect.right() - map_w - 14.0,
            canvas_rect.bottom() - map_h - 56.0,
        ),
        vec2(map_w, map_h),
    );
    ui.ctx().data_mut(|d| {
        d.insert_temp(
            egui::Id::unique("c_hud_block_minimap"),
            map_rect.expand(2.0),
        )
    });

    let painter = ui.painter_at(canvas_rect);
    painter.add(p.shadow_elevated.as_shape(map_rect, CornerRadius::same(8)));
    painter.rect_filled(
        map_rect,
        CornerRadius::same(8),
        with_alpha(p.bg_elevated, 0.92),
    );
    painter.rect_stroke(
        map_rect,
        CornerRadius::same(8),
        Stroke::new(1.0_f32, p.border_subtle),
        egui::StrokeKind::Inside,
    );

    let view_world = Rect::from_center_size(
        state.viewport.pan.to_pos2(),
        vec2(
            canvas_rect.width() / state.viewport.zoom.max(0.1),
            canvas_rect.height() / state.viewport.zoom.max(0.1),
        ),
    );
    let total_world = wb.union(view_world).expand(120.0);
    let inner = map_rect.shrink(6.0);
    let sx = inner.width() / total_world.width().max(1.0);
    let sy = inner.height() / total_world.height().max(1.0);
    let scale = sx.min(sy);
    let off = pos2(
        inner.center().x - total_world.center().x * scale,
        inner.center().y - total_world.center().y * scale,
    );
    let to_mini = |wp: Pos2| -> Pos2 { pos2(off.x + wp.x * scale, off.y + wp.y * scale) };

    for n in &state.doc.nodes {
        let nr = node_world_rect(n);
        let mr = Rect::from_min_max(to_mini(nr.min), to_mini(nr.max));
        let acc = canvas_accent_color(p, n.color.as_deref()).unwrap_or(p.text_muted);
        if n.kind == CanvasNodeKind::Group {
            painter.rect_stroke(
                mr,
                CornerRadius::same(2),
                Stroke::new(1.0_f32, with_alpha(acc, 0.6)),
                egui::StrokeKind::Inside,
            );
        } else {
            let is_sel = state.is_node_selected(&n.id);
            painter.rect_filled(
                mr,
                CornerRadius::same(2),
                if is_sel {
                    p.accent
                } else {
                    with_alpha(acc, 0.72)
                },
            );
        }
    }

    let vr = Rect::from_min_max(to_mini(view_world.min), to_mini(view_world.max)).intersect(inner);
    if vr.width() > 2.0 && vr.height() > 2.0 {
        painter.rect_filled(vr, CornerRadius::same(2), with_alpha(p.accent, 0.10));
        painter.rect_stroke(
            vr,
            CornerRadius::same(2),
            Stroke::new(1.2_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    }

    let resp = ui.interact(
        map_rect,
        egui::Id::unique("krono_canvas_minimap_hit"),
        Sense::click_and_drag(),
    );
    if (resp.clicked() || resp.dragged()) && resp.interact_pointer_pos().is_some() {
        if let Some(mp) = resp.interact_pointer_pos() {
            state.viewport.pan = vec2((mp.x - off.x) / scale, (mp.y - off.y) / scale);
            state.viewport.target_pan = state.viewport.pan;
        }
    }
}

pub(super) fn render_canvas_context_menu(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CanvasEditorState,
    actions: &mut Vec<UiAction>,
) -> bool {
    let Some(pos) = state.context_menu_pos else {
        return false;
    };
    let s = strings(lang);
    let screen = ctx.viewport_rect();
    let menu_w = 186.0;
    let mx = pos.x.clamp(
        screen.left() + 8.0,
        (screen.right() - menu_w - 8.0).max(screen.left() + 8.0),
    );
    let my = pos.y.clamp(
        screen.top() + 8.0,
        (screen.bottom() - 220.0).max(screen.top() + 8.0),
    );
    let mut dirty = false;
    let mut close = false;

    let area_resp = egui::Area::new(egui::Id::unique("canvas_ctx_menu_area"))
        .order(egui::Order::Foreground)
        .fixed_pos(pos2(mx, my))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(9))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(6))
                .show(ui, |ui| {
                    ui.set_width(menu_w - 12.0);
                    ui.spacing_mut().item_spacing.y = 2.0;

                    if let Some(nid) = state.context_menu_node.clone() {
                        let is_editable =
                            state
                                .doc
                                .nodes
                                .iter()
                                .find(|n| n.id == nid)
                                .is_some_and(|n| {
                                    matches!(n.kind, CanvasNodeKind::Text | CanvasNodeKind::Group)
                                });
                        let is_text_card = state
                            .doc
                            .nodes
                            .iter()
                            .find(|n| n.id == nid)
                            .is_some_and(|n| n.kind == CanvasNodeKind::Text);
                        let md_file = state
                            .doc
                            .nodes
                            .iter()
                            .find(|n| n.id == nid)
                            .and_then(|n| n.file.clone())
                            .filter(|fp| {
                                VaultFileKind::from_path(fp) == Some(VaultFileKind::Markdown)
                            });
                        if let Some(fp) = md_file {
                            if context_menu_row(ui, p, Icon::Split, s.sidebar_ctx_open_right, false)
                                .clicked()
                            {
                                actions.push(
                                    ShellAction::OpenInSplit(crate::ui::NavTarget::Note(
                                        fp.clone(),
                                    ))
                                    .into(),
                                );
                                close = true;
                            }
                            if context_menu_row(
                                ui,
                                p,
                                Icon::ExternalLink,
                                s.sidebar_ctx_open_float,
                                false,
                            )
                            .clicked()
                            {
                                actions.push(NoteAction::OpenFloatingNote(fp).into());
                                close = true;
                            }
                        }
                        if is_editable
                            && context_menu_row(ui, p, Icon::Edit, s.canvas_edit_card, false)
                                .clicked()
                        {
                            state.push_undo();
                            state.selected_node_id = Some(nid.clone());
                            state.editing_node_id = Some(nid.clone());
                            close = true;
                        }
                        if is_text_card
                            && context_menu_row(
                                ui,
                                p,
                                Icon::FileOutput,
                                s.canvas_convert_to_note,
                                false,
                            )
                            .clicked()
                        {
                            let raw_text = state
                                .doc
                                .nodes
                                .iter()
                                .find(|n| n.id == nid)
                                .and_then(|n| n.text.as_deref())
                                .unwrap_or("");
                            let fb = if lang == Lang::Ru {
                                "Заметка"
                            } else {
                                "Note"
                            };
                            let suggested = suggest_note_title_from_card(raw_text, fb);
                            state.convert_card_modal = Some((nid.clone(), suggested));
                            close = true;
                        }
                        if context_menu_row(ui, p, Icon::Copy, s.canvas_duplicate, false).clicked()
                        {
                            state.selected_node_id = Some(nid.clone());
                            if state.duplicate_selected() {
                                dirty = true;
                            }
                            close = true;
                        }
                        ui.add_space(2.0);
                        ui.horizontal(|ui| {
                            ui.add_space(6.0);
                            ui.spacing_mut().item_spacing.x = 5.0;
                            for (code, tok) in PALETTE_SWATCHES {
                                let dot = p.token_colors(tok).1;
                                let (sr, sresp) =
                                    ui.allocate_exact_size(vec2(16.0, 22.0), Sense::click());
                                ui.painter().circle_filled(sr.center(), 5.5, dot);
                                if sresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    state.push_undo();
                                    if let Some(n) =
                                        state.doc.nodes.iter_mut().find(|n| n.id == nid)
                                    {
                                        n.color = Some(code.to_string());
                                        dirty = true;
                                    }
                                    close = true;
                                }
                            }
                        });
                        if context_menu_row(ui, p, Icon::ArrowLeft, s.canvas_front, false).clicked()
                        {
                            if let Some(pos_idx) = state.doc.nodes.iter().position(|n| n.id == nid)
                            {
                                state.push_undo();
                                let item = state.doc.nodes.remove(pos_idx);
                                state.doc.nodes.push(item);
                                dirty = true;
                            }
                            close = true;
                        }
                        if context_menu_row(ui, p, Icon::Minus, s.canvas_back, false).clicked() {
                            if let Some(pos_idx) = state.doc.nodes.iter().position(|n| n.id == nid)
                            {
                                state.push_undo();
                                let item = state.doc.nodes.remove(pos_idx);
                                state.doc.nodes.insert(0, item);
                                dirty = true;
                            }
                            close = true;
                        }
                        hairline_h(ui, p);
                        if context_menu_row(ui, p, Icon::Trash, s.delete_btn, true).clicked() {
                            state.push_undo();
                            state.doc.remove_node(&nid);
                            if state.selected_node_id.as_deref() == Some(nid.as_str()) {
                                state.selected_node_id = None;
                            }
                            dirty = true;
                            close = true;
                        }
                    } else if let Some(eid) = state.context_menu_edge.clone() {
                        if context_menu_row(ui, p, Icon::Link, s.canvas_arrow_style, false)
                            .clicked()
                        {
                            state.push_undo();
                            if let Some(e) = state.doc.edges.iter_mut().find(|e| e.id == eid) {
                                match (e.from_end, e.to_end) {
                                    (None, Some(CanvasEnd::Arrow)) | (None, None) => {
                                        e.from_end = Some(CanvasEnd::Arrow);
                                        e.to_end = Some(CanvasEnd::Arrow);
                                    }
                                    (Some(CanvasEnd::Arrow), Some(CanvasEnd::Arrow)) => {
                                        e.from_end = Some(CanvasEnd::None);
                                        e.to_end = Some(CanvasEnd::None);
                                    }
                                    _ => {
                                        e.from_end = None;
                                        e.to_end = Some(CanvasEnd::Arrow);
                                    }
                                }
                                dirty = true;
                            }
                            close = true;
                        }
                        if context_menu_row(ui, p, Icon::SwapArrows, s.canvas_flip_edge, false)
                            .clicked()
                        {
                            state.push_undo();
                            if let Some(e) = state.doc.edges.iter_mut().find(|e| e.id == eid) {
                                std::mem::swap(&mut e.from_node, &mut e.to_node);
                                std::mem::swap(&mut e.from_side, &mut e.to_side);
                                std::mem::swap(&mut e.from_end, &mut e.to_end);
                                dirty = true;
                            }
                            close = true;
                        }
                        hairline_h(ui, p);
                        if context_menu_row(ui, p, Icon::Trash, s.delete_btn, true).clicked() {
                            state.push_undo();
                            state.doc.remove_edge(&eid);
                            if state.selected_edge_id.as_deref() == Some(eid.as_str()) {
                                state.selected_edge_id = None;
                            }
                            dirty = true;
                            close = true;
                        }
                    } else {
                        let wp = state.context_menu_world;
                        if context_menu_row(ui, p, Icon::StickyNote, s.canvas_add_text, false)
                            .clicked()
                        {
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
                            state.selected_node_id = Some(id.clone());
                            state.editing_node_id = Some(id);
                            dirty = true;
                            close = true;
                        }
                        if context_menu_row(ui, p, Icon::FilePlus, s.canvas_add_file, false)
                            .clicked()
                        {
                            state.file_picker_open = true;
                            state.file_picker_world = Some(wp);
                            state.file_picker_query.clear();
                            close = true;
                        }
                        if context_menu_row(ui, p, Icon::Image, s.canvas_add_image, false).clicked()
                        {
                            actions.push(CanvasAction::PickImageForCanvas.into());
                            close = true;
                        }
                        if context_menu_row(ui, p, Icon::Copy, s.canvas_paste_image, false)
                            .clicked()
                        {
                            actions.push(CanvasAction::PasteClipboardImage.into());
                            close = true;
                        }
                        if context_menu_row(ui, p, Icon::Group, s.canvas_add_group, false).clicked()
                        {
                            state.push_undo();
                            let id = state.doc.add_group_node(
                                snap(wp.x - 160.0, state.snap_to_grid),
                                snap(wp.y - 110.0, state.snap_to_grid),
                                320.0,
                                220.0,
                                if lang == Lang::Ru {
                                    "Секция"
                                } else {
                                    "Section"
                                },
                                Some("6"),
                            );
                            state.selected_node_id = Some(id);
                            dirty = true;
                            close = true;
                        }
                        hairline_h(ui, p);
                        if context_menu_row(ui, p, Icon::Sparkles, s.canvas_tidy, false).clicked() {
                            if state.auto_layout() {
                                dirty = true;
                            }
                            close = true;
                        }
                        if context_menu_row(ui, p, Icon::Maximize, s.canvas_fit_all, false)
                            .clicked()
                        {
                            state.needs_fit = true;
                            close = true;
                        }
                    }
                });
        });

    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("c_hud_block_ctx"), area_resp.response.rect));
    if close {
        state.context_menu_pos = None;
    }
    dirty
}

pub(super) fn render_file_picker_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CanvasEditorState,
    notes: &[NoteMeta],
    collections: &[CollectionMeta],
    fp_gate_id: egui::Id,
) -> bool {
    let s = strings(lang);
    let screen = ctx.viewport_rect();
    let max_alpha = if p.is_dark { 135.0 } else { 75.0 };
    egui::Area::new(egui::Id::unique("canvas_file_picker_bg"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let r = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, max_alpha as u8),
            );
            if r.clicked() {
                state.file_picker_open = false;
            }
        });

    let mut inserted = false;
    let top_y = ((screen.height() - 420.0) * 0.5).clamp(24.0, 96.0);
    egui::Area::new(egui::Id::unique("canvas_file_picker_win"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, top_y))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(16))
                .show(ui, |ui| {
                    let mw = 400.0_f32.min((screen.width() - 36.0).max(240.0));
                    ui.set_width(mw);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(s.canvas_file_picker_title)
                                .font(font_semibold(14.5))
                                .color(p.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::Close, s.tooltip_close, false).clicked() {
                                state.file_picker_open = false;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    let r = styled_text_input(
                        ui,
                        p,
                        &mut state.file_picker_query,
                        s.search_placeholder,
                        false,
                        f32::INFINITY,
                    );
                    focus_once(ui.ctx(), fp_gate_id, true, r.id);
                    ui.add_space(8.0);
                    hairline_h(ui, p);
                    ui.add_space(6.0);

                    let q = state.file_picker_query.trim().to_lowercase();
                    egui::ScrollArea::vertical()
                        .id_salt("canvas_file_picker_scroll")
                        .auto_shrink([false, true])
                        .max_height(260.0)
                        .show(ui, |ui| {
                            let mut items: Vec<(String, String, Icon)> = Vec::new();
                            for n in notes {
                                items.push((n.path.clone(), n.title.clone(), Icon::Document));
                            }
                            for c in collections {
                                if c.kind != VaultFileKind::Canvas {
                                    let ic = match c.kind {
                                        VaultFileKind::Table => Icon::Table,
                                        _ => Icon::Board,
                                    };
                                    items.push((c.path.clone(), c.title.clone(), ic));
                                }
                            }
                            for (path, title, icon) in items {
                                if !q.is_empty()
                                    && !title.to_lowercase().contains(&q)
                                    && !path.to_lowercase().contains(&q)
                                {
                                    continue;
                                }
                                let (row_r, row_resp) =
                                    ui.allocate_exact_size(vec2(mw, 32.0), Sense::click());
                                if row_resp.hovered() {
                                    ui.painter().rect_filled(
                                        row_r,
                                        CornerRadius::same(6),
                                        p.bg_hover,
                                    );
                                }
                                draw_icon(
                                    ui.painter(),
                                    Rect::from_center_size(
                                        pos2(row_r.left() + 14.0, row_r.center().y),
                                        vec2(14.0, 14.0),
                                    ),
                                    icon,
                                    p.accent_text,
                                );
                                ui.painter().text(
                                    pos2(row_r.left() + 30.0, row_r.center().y),
                                    Align2::LEFT_CENTER,
                                    &title,
                                    font_medium(12.5),
                                    p.text_primary,
                                );
                                if row_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    state.push_undo();
                                    let center = state
                                        .file_picker_world
                                        .unwrap_or_else(|| state.viewport.pan.to_pos2());
                                    let id = state.doc.add_file_node(
                                        snap(center.x - 120.0, state.snap_to_grid),
                                        snap(center.y - 56.0, state.snap_to_grid),
                                        &path,
                                        Some("2"),
                                    );
                                    state.selected_node_id = Some(id);
                                    state.file_picker_open = false;
                                    state.file_picker_world = None;
                                    inserted = true;
                                }
                            }
                        });
                });
        });

    inserted
}
