use super::state::{StoryboardEditorState, StoryboardViewMode};
use super::{format_scenes_count, pill, status_color, Studio, KINDS};
use super::{shot_kind_color, shot_kind_label, shot_kind_token};
use crate::ui::theme::{font_body, font_medium, font_semibold};
use eframe::egui::{
    self, vec2, Align, CornerRadius, CursorIcon, Layout, Margin, Rect, RichText, Sense, Stroke, Ui,
};
use krono_core::storyboard::{compute_timecodes, dominant_shot_kind, format_timecode_compact};
use krono_core::storyboard::{format_duration_mmss, total_duration_sec};

pub(super) fn compute_strip_card_width(dur_sec: u32, zoom: f32) -> f32 {
    (dur_sec.max(4) as f32 * 4.5 * zoom.clamp(0.5, 2.)).clamp(140., 480.)
}

pub(super) fn render_strip(
    ui: &mut Ui,
    state: &mut StoryboardEditorState,
    studio: &mut Studio<'_>,
) {
    let (p, s) = (studio.p, studio.s);
    ui.horizontal_wrapped(|ui| {
        ui.label(format!(
            "{} · {}",
            format_duration_mmss(total_duration_sec(&state.doc)),
            format_scenes_count(state.doc.scenes.len(), studio.lang)
        ));
        for kind in KINDS {
            ui.label(
                RichText::new(format!("● {}", shot_kind_label(kind, s)))
                    .font(font_medium(11.))
                    .color(shot_kind_color(p, kind)),
            );
        }
        ui.add_space((ui.available_size_before_wrap().x - 230.).max(0.));
        let zoom = &mut state.strip_zoom;
        ui.horizontal(|ui| {
            if ui.small_button("−").clicked() {
                *zoom -= 0.1;
            }
            ui.label(format!("{zoom:.1}×"));
            if ui.small_button("+").clicked() {
                *zoom += 0.1;
            }
            *zoom = zoom.clamp(0.5, 2.);
            ui.add(egui::Slider::new(zoom, 0.5..=2.).show_value(false));
        });
    });
    let timecodes = compute_timecodes(&state.doc);

    egui::ScrollArea::horizontal()
        .id_salt("sb_strip_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (idx, sc) in state.doc.scenes.iter().enumerate() {
                    let (start, end) = timecodes.get(idx).copied().unwrap_or((0, 0));
                    let dom_col = shot_kind_color(p, dominant_shot_kind(sc));
                    let duration = end.saturating_sub(start);
                    let card_w = compute_strip_card_width(duration, state.strip_zoom);
                    let card_h = (ui.available_height() - 24.0).clamp(200.0, 340.0);

                    let (outer, card_resp) =
                        ui.allocate_exact_size(vec2(card_w, card_h + 28.), Sense::click());
                    if !ui.is_rect_visible(outer) {
                        continue;
                    }
                    let mut card_r = outer;
                    card_r.min.y += 28.;
                    ui.painter().hline(
                        outer.x_range(),
                        outer.top() + 22.,
                        Stroke::new(1., p.border_subtle),
                    );
                    ui.painter().vline(
                        outer.left(),
                        outer.top() + 12. ..=outer.top() + 25.,
                        Stroke::new(1., p.text_muted),
                    );
                    ui.painter().text(
                        outer.min + vec2(5., 2.),
                        egui::Align2::LEFT_TOP,
                        format_timecode_compact(start),
                        font_medium(11.),
                        p.text_secondary,
                    );
                    ui.painter().rect_filled(
                        card_r,
                        CornerRadius::same(10),
                        if card_resp.hovered() {
                            p.bg_hover
                        } else {
                            p.bg_elevated
                        },
                    );
                    ui.painter().rect_stroke(
                        card_r,
                        CornerRadius::same(10),
                        Stroke::new(
                            1.0,
                            if card_resp.hovered() {
                                p.accent
                            } else {
                                p.border_subtle
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    // Top accent bar
                    ui.painter().rect_filled(
                        Rect::from_min_size(card_r.min, vec2(card_w, 4.0)),
                        CornerRadius {
                            nw: 10,
                            ne: 10,
                            sw: 0,
                            se: 0,
                        },
                        dom_col,
                    );

                    let inner = card_r.shrink2(vec2(12.0, 12.0));
                    let mut child = ui.new_child(
                        egui::UiBuilder::new()
                            .max_rect(inner)
                            .layout(Layout::top_down(Align::LEFT)),
                    );
                    child.set_clip_rect(ui.clip_rect().intersect(inner));
                    child.spacing_mut().item_spacing.y = 6.0;

                    child.label(
                        RichText::new(format!(
                            "{} – {}",
                            format_timecode_compact(start),
                            format_timecode_compact(end)
                        ))
                        .font(font_medium(11.0))
                        .color(p.text_muted),
                    );

                    child.horizontal_wrapped(|ui| {
                        ui.add(
                            pill(format_duration_mmss(duration), p.text_secondary)
                                .sense(Sense::hover()),
                        );
                        ui.add(
                            pill(
                                s.sb_statuses[sc.status as usize],
                                status_color(p, sc.status),
                            )
                            .sense(Sense::hover()),
                        );
                        if !sc.act.is_empty() {
                            ui.small(&sc.act);
                        }
                    });
                    let title = if sc.title.trim().is_empty() {
                        format!("{} {}", s.sb_scenes_word, idx + 1)
                    } else {
                        sc.title.trim().to_string()
                    };
                    child.label(
                        RichText::new(title)
                            .font(font_semibold(14.0))
                            .color(p.text_primary),
                    );

                    if !sc.shots.is_empty() {
                        child.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                            for sh in sc.shots.iter().take(4) {
                                let (bg, _, fg) = p.token_colors(shot_kind_token(sh.kind));
                                egui::Frame::NONE
                                    .fill(bg)
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(5, 2))
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(format!(
                                                "{}{}",
                                                if sh.done { "✓ " } else { "" },
                                                shot_kind_label(sh.kind, s)
                                            ))
                                            .font(font_medium(10.5))
                                            .color(fg),
                                        );
                                    });
                            }
                        });
                    }

                    if let Some(path) = sc.shots.iter().find_map(|sh| sh.image_path.as_deref()) {
                        super::scene_card::thumbnail(&mut child, studio, path, Sense::hover());
                    }
                    let speech_preview = sc.speech.trim();
                    if !speech_preview.is_empty() {
                        child.label(
                            RichText::new(speech_preview)
                                .font(font_body(12.5))
                                .color(p.text_secondary),
                        );
                    }

                    if card_resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        state.mode = StoryboardViewMode::Board;
                        state.scroll_to_scene = Some(idx);
                    }
                }
            });
        });
}
