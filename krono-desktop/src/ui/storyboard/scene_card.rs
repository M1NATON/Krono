use super::{next_shot_kind, shot_kind_color, shot_kind_label, shot_kind_token};
use crate::i18n::Strings;
use crate::ui::components::hairline_h;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Margin, Pos2, RichText,
    Sense, Stroke, Ui, Vec2,
};
use krono_core::storyboard::{
    effective_scene_duration, format_timecode_compact, Scene, Shot, ShotKind,
};

pub(super) struct SceneDragStart {
    pub idx: usize,
    pub grab_offset: Vec2,
    pub card_size: Vec2,
}

pub(super) struct SceneCardCtx<'a> {
    pub idx: usize,
    pub total_scenes: usize,
    pub tc: (u32, u32),
    pub wpm: u32,
    pub next_shot_id: &'a str,
    pub est_size: Vec2,
    pub card_min: Pos2,
}

pub(super) struct SceneCardIo<'a> {
    pub drag_start: &'a mut Option<SceneDragStart>,
    pub swap_pair: &'a mut Option<(usize, usize)>,
    pub remove_scene: &'a mut Option<usize>,
}

pub(super) fn render_scene_card(
    ui: &mut Ui,
    p: &ThemePalette,
    s: &Strings,
    scene: &mut Scene,
    card_ctx: &SceneCardCtx<'_>,
    io: &mut SceneCardIo<'_>,
) -> bool {
    let idx = card_ctx.idx;
    let total_scenes = card_ctx.total_scenes;
    let tc = card_ctx.tc;
    let wpm = card_ctx.wpm;
    let next_shot_id = card_ctx.next_shot_id;
    let mut dirty = false;

    // Header row
    let hdr_resp = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;

        // Drag handle `⋮⋮`
        let (handle_r, handle_resp) = ui.allocate_exact_size(vec2(18.0, 22.0), Sense::drag());
        let grip_col = if handle_resp.hovered() {
            p.accent_text
        } else {
            p.text_muted
        };
        for dx in [-2.5_f32, 2.5_f32] {
            for dy in [-4.5_f32, 0.0_f32, 4.5_f32] {
                ui.painter().circle_filled(
                    pos2(handle_r.center().x + dx, handle_r.center().y + dy),
                    1.2,
                    grip_col,
                );
            }
        }
        if handle_resp.on_hover_cursor(CursorIcon::Grab).drag_started() {
            let ptr = ui
                .ctx()
                .input(|i| i.pointer.interact_pos())
                .unwrap_or(handle_r.center());
            *io.drag_start = Some(SceneDragStart {
                idx,
                grab_offset: ptr - card_ctx.card_min,
                card_size: card_ctx.est_size,
            });
        }

        // Borderless scene title
        let title_w = (ui.available_width() - 210.0).clamp(110.0, 320.0);
        let title_id = ui.make_persistent_id(("sb_scene_title", &scene.id));
        let title_resp = ui.add(
            egui::TextEdit::singleline(&mut scene.title)
                .id(title_id)
                .frame(egui::Frame::NONE)
                .hint_text(s.sb_scene_title_hint)
                .font(font_semibold(15.0))
                .text_color(p.text_primary)
                .desired_width(title_w),
        );
        if title_resp.has_focus() {
            let r = title_resp.rect.expand2(vec2(4.0, 2.0));
            ui.painter().line_segment(
                [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                Stroke::new(1.5, p.accent),
            );
        } else if title_resp.hovered() {
            let r = title_resp.rect.expand2(vec2(4.0, 2.0));
            ui.painter()
                .rect_filled(r, CornerRadius::same(4), with_alpha(p.bg_hover, 0.35));
        }
        if title_resp.changed() {
            dirty = true;
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Muted trash icon (brightens on hover)
            let (tr_r, tr_resp) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::click());
            let tr_col = if tr_resp.hovered() {
                p.danger
            } else {
                with_alpha(p.text_muted, 0.45)
            };
            draw_icon(ui.painter(), tr_r.shrink(4.0), Icon::Trash, tr_col);
            if tr_resp
                .on_hover_cursor(CursorIcon::PointingHand)
                .on_hover_text(s.sb_delete_scene)
                .clicked()
            {
                *io.remove_scene = Some(idx);
            }

            // Auto toggle
            let auto_btn =
                egui::Button::new(RichText::new(s.sb_auto_dur).font(font_medium(11.0)).color(
                    if scene.auto_duration {
                        p.accent_text
                    } else {
                        p.text_muted
                    },
                ))
                .fill(if scene.auto_duration {
                    p.accent_soft
                } else {
                    p.bg_sidebar
                })
                .stroke(Stroke::new(
                    1.0,
                    if scene.auto_duration {
                        p.accent
                    } else {
                        p.border_hairline
                    },
                ))
                .corner_radius(CornerRadius::same(5));
            if ui
                .add(auto_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                if scene.auto_duration {
                    scene.duration_sec = effective_scene_duration(scene, wpm);
                }
                scene.auto_duration = !scene.auto_duration;
                dirty = true;
            }

            if scene.auto_duration {
                let eff = effective_scene_duration(scene, wpm);
                egui::Frame::NONE
                    .fill(p.bg_sidebar)
                    .stroke(Stroke::new(1.0, p.border_hairline))
                    .corner_radius(CornerRadius::same(5))
                    .inner_margin(Margin::symmetric(6, 3))
                    .show(ui, |ui| {
                        ui.label(
                            RichText::new(format!("{eff}{}", s.sb_sec_suffix))
                                .font(font_medium(11.5))
                                .color(p.text_secondary),
                        );
                    });
            } else if ui
                .add(
                    egui::DragValue::new(&mut scene.duration_sec)
                        .range(0..=3600)
                        .suffix(s.sb_sec_suffix),
                )
                .changed()
            {
                dirty = true;
            }

            let tc_txt = format!(
                "{} – {}",
                format_timecode_compact(tc.0),
                format_timecode_compact(tc.1)
            );
            egui::Frame::NONE
                .fill(p.bg_sidebar)
                .corner_radius(CornerRadius::same(5))
                .inner_margin(Margin::symmetric(7, 3))
                .show(ui, |ui| {
                    ui.label(
                        RichText::new(tc_txt)
                            .font(font_medium(11.5))
                            .color(p.text_muted),
                    );
                });
        });
    });

    hdr_resp.response.context_menu(|ui| {
        if idx > 0 && ui.button(s.sb_move_up).clicked() {
            *io.swap_pair = Some((idx, idx - 1));
            ui.close();
        }
        if idx + 1 < total_scenes && ui.button(s.sb_move_down).clicked() {
            *io.swap_pair = Some((idx, idx + 1));
            ui.close();
        }
        if ui.button(s.sb_delete_scene).clicked() {
            *io.remove_scene = Some(idx);
            ui.close();
        }
    });

    ui.add_space(6.0);
    hairline_h(ui, p);
    ui.add_space(8.0);

    // Body: Left (35% Shots) | 1px divider | Right (65% Speech)
    let total_w = ui.available_width().max(240.0);
    let left_w = (total_w * 0.35).clamp(150.0, 320.0);
    let right_w = (total_w - left_w - 22.0).max(160.0);
    let mut remove_shot: Option<usize> = None;

    let body_resp = ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;

        ui.allocate_ui_with_layout(vec2(left_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_width(left_w);
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(
                RichText::new(s.sb_col_shots)
                    .font(font_medium(10.5))
                    .color(p.text_muted),
            );
            for (si, shot) in scene.shots.iter_mut().enumerate() {
                let (pill_bg, dot_col, txt_col) = p.token_colors(shot_kind_token(shot.kind));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 5.0;
                    let kind_btn = egui::Button::new(
                        RichText::new(shot_kind_label(shot.kind, s))
                            .font(font_medium(11.0))
                            .color(txt_col),
                    )
                    .fill(pill_bg)
                    .stroke(Stroke::new(1.0, dot_col))
                    .corner_radius(CornerRadius::same(5));
                    if ui
                        .add(kind_btn)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        shot.kind = next_shot_kind(shot.kind);
                        dirty = true;
                    }

                    let note_w = (ui.available_width() - 22.0).max(60.0);
                    let note_id = ui.make_persistent_id(("sb_shot_note", &scene.id, &shot.id));
                    let has_foc = ui.ctx().memory(|m| m.has_focus(note_id));
                    egui::Frame::NONE
                        .fill(if has_foc {
                            with_alpha(p.bg_hover, 0.55)
                        } else {
                            Color32::TRANSPARENT
                        })
                        .stroke(if has_foc {
                            Stroke::new(1.0, p.accent)
                        } else {
                            Stroke::NONE
                        })
                        .corner_radius(CornerRadius::same(5))
                        .inner_margin(Margin::symmetric(5, 3))
                        .show(ui, |ui| {
                            if ui
                                .add(
                                    egui::TextEdit::singleline(&mut shot.note)
                                        .id(note_id)
                                        .frame(egui::Frame::NONE)
                                        .hint_text(s.sb_shot_note_hint)
                                        .font(font_body(12.5))
                                        .text_color(p.text_primary)
                                        .desired_width((note_w - 10.0).max(40.0)),
                                )
                                .changed()
                            {
                                dirty = true;
                            }
                        });

                    let (cl_r, cl_resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    let cl_col = if cl_resp.hovered() {
                        p.danger
                    } else {
                        with_alpha(p.text_muted, 0.40)
                    };
                    draw_icon(ui.painter(), cl_r.shrink(3.5), Icon::Close, cl_col);
                    if cl_resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(s.sb_delete_shot)
                        .clicked()
                    {
                        remove_shot = Some(si);
                    }
                });
            }

            let add_shot_btn = egui::Button::new(
                RichText::new(s.sb_add_shot)
                    .font(font_medium(11.5))
                    .color(shot_kind_color(p, ShotKind::ARoll)),
            )
            .fill(Color32::TRANSPARENT)
            .stroke(Stroke::new(1.0, p.border_hairline))
            .corner_radius(CornerRadius::same(5));
            if ui
                .add(add_shot_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                scene.shots.push(Shot {
                    id: format!("{next_shot_id}_{}", scene.shots.len() + 1),
                    kind: ShotKind::BRoll,
                    note: String::new(),
                    image_path: None,
                });
                dirty = true;
            }
        });

        let sep_x = ui.next_widget_position().x;
        ui.add_space(2.0);

        ui.allocate_ui_with_layout(vec2(right_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.set_width(right_w);
            ui.spacing_mut().item_spacing.y = 5.0;
            ui.label(
                RichText::new(s.sb_col_speech)
                    .font(font_medium(10.5))
                    .color(p.text_muted),
            );
            let sp_id = ui.make_persistent_id(("sb_scene_speech", &scene.id));
            let has_foc = ui.ctx().memory(|m| m.has_focus(sp_id));
            egui::Frame::NONE
                .fill(if has_foc {
                    with_alpha(p.bg_hover, 0.45)
                } else {
                    with_alpha(p.bg_sidebar, 0.35)
                })
                .stroke(Stroke::new(
                    1.0,
                    if has_foc { p.accent } else { p.border_hairline },
                ))
                .corner_radius(CornerRadius::same(7))
                .inner_margin(Margin::symmetric(8, 6))
                .show(ui, |ui| {
                    if ui
                        .add(
                            egui::TextEdit::multiline(&mut scene.speech)
                                .id(sp_id)
                                .frame(egui::Frame::NONE)
                                .hint_text(s.sb_speech_hint)
                                .font(font_body(15.0))
                                .text_color(p.text_primary)
                                .desired_rows(4)
                                .desired_width((right_w - 16.0).max(120.0)),
                        )
                        .changed()
                    {
                        dirty = true;
                    }
                });
        });
        sep_x
    });

    let sep_x = body_resp.inner;
    let body_r = body_resp.response.rect;
    ui.painter().line_segment(
        [
            pos2(sep_x, body_r.top() + 2.0),
            pos2(sep_x, body_r.bottom() - 2.0),
        ],
        Stroke::new(1.0, p.border_subtle),
    );

    if let Some(si) = remove_shot {
        if si < scene.shots.len() {
            scene.shots.remove(si);
            dirty = true;
        }
    }

    dirty
}
