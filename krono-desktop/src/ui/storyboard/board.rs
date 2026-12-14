use super::scene_card::{render_scene_card, SceneCardCtx, SceneCardIo, SceneDragStart};
use super::shot_kind_color;
use super::state::{SceneDragState, StoryboardEditorState};
use crate::i18n::Strings;
use crate::ui::board_dnd::{
    compute_target_index, paint_dnd_active_bar, GHOST_LIFT_Y, HYSTERESIS_PX, SLOT_ANIM_SECS,
};
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Margin, Rect, RichText, Sense, Stroke, Ui,
};
use krono_core::storyboard::{
    compute_timecodes, dominant_shot_kind, format_timecode_compact, Scene, Shot, ShotKind,
};

pub(super) fn render_board(
    ui: &mut Ui,
    state: &mut StoryboardEditorState,
    studio: &mut super::Studio<'_>,
) -> bool {
    let (p, s) = (studio.p, studio.s);
    let mut duplicate_scene = None;
    let mut dirty = false;
    let timecodes = compute_timecodes(&state.doc);
    let total_scenes = state.doc.scenes.len();
    let wpm = state.doc.wpm;
    let next_scene_id = state.doc.next_scene_id();
    let next_shot_id = state.doc.next_shot_id();

    if state.drag.is_some()
        && !crate::ui::is_frame_modal_open(ui.ctx())
        && ui.ctx().input(|i| i.key_pressed(egui::Key::Escape))
    {
        state.drag = None;
    }

    let mut swap_pair: Option<(usize, usize)> = None;
    let mut remove_scene: Option<usize> = None;
    let mut drag_start: Option<SceneDragStart> = None;
    let scroll_target = state.scroll_to_scene.take();
    let dragging_from = state.drag.as_ref().map(|d| d.from_idx);
    let drag_target = state.drag.as_ref().map(|d| d.target_idx);
    let drag_h = state
        .drag
        .as_ref()
        .map(|d| d.card_size.y.clamp(68.0, 148.0))
        .unwrap_or(96.0);

    let pointer_pos = ui.ctx().input(|i| i.pointer.hover_pos());
    let pointer_released = ui.ctx().input(|i| i.pointer.any_released());

    let mut remaining_rects: Vec<(String, f32, f32)> = Vec::new();
    let avail_w = ui.available_width().max(240.0);

    egui::ScrollArea::vertical()
        .id_salt("sb_board_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let mut slot_idx = 0usize;

            for idx in 0..total_scenes {
                if dragging_from == Some(idx) {
                    continue;
                }

                if state.drag.is_some() {
                    paint_animated_slot(
                        ui,
                        p,
                        slot_idx,
                        drag_target == Some(slot_idx),
                        drag_h,
                        avail_w,
                    );
                }

                let tc = timecodes.get(idx).copied().unwrap_or((0, 0));
                let scene_id = state.doc.scenes[idx].id.clone();
                let card_top = ui.next_widget_position();
                let est_h = state.card_heights.get(&scene_id).copied().unwrap_or(140.0);

                let card_resp = egui::Frame::NONE
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .corner_radius(CornerRadius::same(10))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        let scene = &mut state.doc.scenes[idx];
                        let card_ctx = SceneCardCtx {
                            idx,
                            total_scenes,
                            tc,
                            wpm,
                            next_shot_id: &next_shot_id,
                            est_size: vec2(avail_w, est_h),
                            card_min: card_top,
                        };
                        let mut card_io = SceneCardIo {
                            drag_start: &mut drag_start,
                            swap_pair: &mut swap_pair,
                            remove_scene: &mut remove_scene,
                            duplicate_scene: &mut duplicate_scene,
                        };
                        dirty |= ui
                            .push_id(&scene_id, |ui| {
                                render_scene_card(ui, studio, scene, &card_ctx, &mut card_io)
                            })
                            .inner;
                    });

                let rect = card_resp.response.rect;
                state.card_heights.insert(scene_id.clone(), rect.height());
                let dom_col = shot_kind_color(p, dominant_shot_kind(&state.doc.scenes[idx]));
                ui.painter().rect_filled(
                    Rect::from_min_size(
                        pos2(rect.left(), rect.top() + 6.0),
                        vec2(3.0, (rect.height() - 12.0).max(8.0)),
                    ),
                    CornerRadius::same(2),
                    dom_col,
                );

                remaining_rects.push((scene_id, rect.top(), rect.height()));
                if scroll_target == Some(idx) {
                    ui.scroll_to_rect(rect, Some(Align::TOP));
                }
                slot_idx += 1;
            }

            if state.drag.is_some() {
                paint_animated_slot(
                    ui,
                    p,
                    slot_idx,
                    drag_target == Some(slot_idx),
                    drag_h,
                    avail_w,
                );
            }

            ui.add_space(4.0);
            let (add_r, add_resp) =
                ui.allocate_exact_size(vec2(ui.available_width().max(120.0), 34.0), Sense::click());
            ui.painter().rect_filled(
                add_r,
                CornerRadius::same(8),
                if add_resp.hovered() {
                    p.bg_hover
                } else {
                    with_alpha(p.bg_elevated, 0.7)
                },
            );
            ui.painter().rect_stroke(
                add_r,
                CornerRadius::same(8),
                Stroke::new(
                    1.0,
                    if add_resp.hovered() {
                        p.accent
                    } else {
                        p.border_subtle
                    },
                ),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                add_r.center(),
                egui::Align2::CENTER_CENTER,
                s.sb_add_scene_full,
                font_medium(12.5),
                if add_resp.hovered() {
                    p.accent_text
                } else {
                    p.text_secondary
                },
            );
            if add_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                state.doc.scenes.push(Scene {
                    id: next_scene_id,
                    title: format!("{} {}", s.sb_scenes_word, total_scenes + 1),
                    duration_sec: 0,
                    auto_duration: true,
                    shots: vec![Shot {
                        id: next_shot_id,
                        kind: ShotKind::ARoll,
                        note: String::new(),
                        image_path: None,
                        ..Default::default()
                    }],
                    speech: String::new(),
                    ..Default::default()
                });
                dirty = true;
            }
            ui.add_space(16.0);
        });

    if let Some(ds) = drag_start {
        if ds.idx < state.doc.scenes.len() {
            state.drag = Some(SceneDragState {
                from_idx: ds.idx,
                grab_offset: ds.grab_offset,
                card_size: ds.card_size,
                target_idx: ds.idx,
            });
        }
    }

    if let Some(mut drag) = state.drag.take() {
        if let Some(pos) = pointer_pos {
            drag.target_idx = compute_target_index(
                pos.y,
                &remaining_rects,
                Some(drag.target_idx),
                HYSTERESIS_PX,
            );
            render_drag_ghost(ui.ctx(), p, s, &state.doc.scenes, &timecodes, &drag, pos);
        }
        if pointer_released {
            let from = drag.from_idx;
            let to = drag.target_idx;
            if from < state.doc.scenes.len() {
                let item = state.doc.scenes.remove(from);
                let ins = to.min(state.doc.scenes.len());
                if ins != from {
                    dirty = true;
                }
                state.doc.scenes.insert(ins, item);
            }
        } else {
            state.drag = Some(drag);
            ui.ctx().request_repaint();
        }
    }

    if let Some(idx) = duplicate_scene {
        duplicate(&mut state.doc, idx);
        state.scroll_to_scene = Some(idx + 1);
        dirty = true;
    }
    if let Some((a, b)) = swap_pair {
        if a < state.doc.scenes.len() && b < state.doc.scenes.len() {
            state.doc.scenes.swap(a, b);
            dirty = true;
        }
    }
    if let Some(rem) = remove_scene {
        if rem < state.doc.scenes.len() {
            state.doc.scenes.remove(rem);
            dirty = true;
        }
    }

    dirty
}

fn duplicate(doc: &mut krono_core::storyboard::StoryboardDoc, idx: usize) {
    let mut copy = doc.scenes[idx].clone();
    copy.id = doc.next_scene_id();
    let shots = std::mem::take(&mut copy.shots);
    doc.scenes.insert(idx + 1, copy);
    // Generate against the document including each previously assigned ID.
    for mut shot in shots {
        shot.id = doc.next_shot_id();
        doc.scenes[idx + 1].shots.push(shot);
    }
}

fn paint_animated_slot(
    ui: &mut Ui,
    p: &ThemePalette,
    slot_idx: usize,
    is_target: bool,
    target_h: f32,
    width: f32,
) {
    let h = ui.ctx().animate_value_with_time(
        egui::Id::unique(("sb_dnd_slot", slot_idx)),
        if is_target { target_h } else { 0.0 },
        SLOT_ANIM_SECS,
    );
    if h <= 4.0 {
        return;
    }
    let gap_t = (h / target_h.max(1.0)).clamp(0.0, 1.0);
    let (ph, _) = ui.allocate_exact_size(vec2(width, h), Sense::hover());
    paint_dnd_active_bar(ui.painter(), ph, p.accent, gap_t);
    ui.painter().rect_stroke(
        ph,
        CornerRadius::same(10),
        Stroke::new(1.0, with_alpha(p.accent, gap_t * 0.45)),
        egui::StrokeKind::Inside,
    );
}

fn render_drag_ghost(
    ctx: &egui::Context,
    p: &ThemePalette,
    s: &Strings,
    scenes: &[Scene],
    timecodes: &[(u32, u32)],
    drag: &SceneDragState,
    pointer_pos: egui::Pos2,
) {
    let Some(sc) = scenes.get(drag.from_idx) else {
        return;
    };
    let tc = timecodes.get(drag.from_idx).copied().unwrap_or((0, 0));
    let ghost_pos = pointer_pos - drag.grab_offset - vec2(0.0, GHOST_LIFT_Y);
    let dom_col = shot_kind_color(p, dominant_shot_kind(sc));
    let w = drag.card_size.x.clamp(220.0, 760.0);

    egui::Area::new(egui::Id::unique("sb_drag_ghost"))
        .order(egui::Order::Tooltip)
        .fixed_pos(ghost_pos)
        .interactable(false)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(with_alpha(p.bg_elevated, 0.94))
                .stroke(Stroke::new(1.5, with_alpha(p.accent, 0.75)))
                .corner_radius(CornerRadius::same(10))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(w - 24.0);
                    ui.horizontal(|ui| {
                        let (bar_r, _) = ui.allocate_exact_size(vec2(3.0, 18.0), Sense::hover());
                        ui.painter()
                            .rect_filled(bar_r, CornerRadius::same(2), dom_col);
                        let title = if sc.title.trim().is_empty() {
                            format!("{} {}", s.sb_scenes_word, drag.from_idx + 1)
                        } else {
                            sc.title.trim().to_string()
                        };
                        ui.label(
                            RichText::new(title)
                                .font(font_semibold(14.5))
                                .color(p.text_primary),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} – {}",
                                format_timecode_compact(tc.0),
                                format_timecode_compact(tc.1)
                            ))
                            .font(font_medium(11.5))
                            .color(p.text_muted),
                        );
                    });
                    let speech = sc.speech.trim();
                    if !speech.is_empty() {
                        let snippet: String = speech.chars().take(110).collect();
                        ui.label(
                            RichText::new(snippet)
                                .font(font_body(12.5))
                                .color(p.text_secondary),
                        );
                    }
                });
        });
}
