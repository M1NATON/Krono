use super::{wpm_stepper, StoryboardEditorState};
use crate::i18n::Strings;
use crate::ui::components::icon_button;
use crate::ui::icons::Icon;
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use eframe::egui::{self, pos2, vec2, Align, Layout, Rect, RichText, Stroke, Ui};
use krono_core::storyboard::{format_duration_mmss, total_duration_sec};
use std::time::Instant;

pub(super) fn render_prompter(
    ui: &mut Ui,
    p: &ThemePalette,
    s: &Strings,
    state: &mut StoryboardEditorState,
) -> bool {
    let mut dirty = false;
    let space = !crate::ui::is_frame_modal_open(ui.ctx())
        && !ui.ctx().egui_wants_keyboard_input()
        && ui.ctx().input(|i| i.key_pressed(egui::Key::Space));
    let mut reset = false;
    let mut timer = None;
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(super::pill(
                if state.prompter_playing {
                    s.sb_pause
                } else {
                    s.sb_play
                },
                p.accent_text,
            ))
            .clicked()
            || space
        {
            state.prompter_playing = !state.prompter_playing;
            state.prompter_last_tick = None;
        }
        if icon_button(ui, p, Icon::RotateCcw, s.settings_ui_zoom_reset, false).clicked() {
            state.prompter_playing = false;
            state.prompter_last_tick = None;
            state.prompter_scroll_y = 0.;
            reset = true;
        }
        dirty |= wpm_stepper(ui, &mut state.doc.wpm);
        timer = Some(
            ui.allocate_exact_size(vec2(110., 20.), egui::Sense::hover())
                .0,
        );
        ui.add_space((ui.available_size_before_wrap().x - 355.).max(0.));
        ui.toggle_value(&mut state.prompter_show_cues, s.sb_cues);
        ui.toggle_value(&mut state.prompter_focus_guide, s.sb_guide);
        ui.allocate_ui_with_layout(
            vec2(112., 22.),
            Layout::left_to_right(Align::Center),
            |ui| {
                if ui.small_button("A−").clicked() {
                    state.prompter_font_px -= 1.;
                }
                ui.label(format!("{:.0}px", state.prompter_font_px));
                if ui.small_button("A+").clicked() {
                    state.prompter_font_px += 1.;
                }
            },
        );
    });
    state.prompter_font_px = state.prompter_font_px.clamp(16., 36.);
    let px = state.prompter_font_px;
    let mut area = egui::ScrollArea::vertical()
        .id_salt(("sb_prompter_scroll", &state.path))
        .auto_shrink([false, false]);
    if state.prompter_playing || reset {
        area = area.vertical_scroll_offset(state.prompter_scroll_y);
    }
    let out = area.show(ui, |ui| {
        let width = ui.available_width().min(680.);
        ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(vec2(width, 0.), Layout::top_down(Align::LEFT), |ui| {
                ui.set_width(width);
                ui.spacing_mut().item_spacing.y = 14.;
                for (i, scene) in state.doc.scenes.iter().enumerate() {
                    if state.prompter_show_cues {
                        ui.label(
                            RichText::new(format!("{}. {}", i + 1, scene.title))
                                .font(font_semibold(px * 0.72))
                                .color(p.text_muted),
                        );
                        for shot in &scene.shots {
                            ui.label(
                                RichText::new(format!(
                                    "[{}] {}",
                                    super::shot_kind_label(shot.kind, s),
                                    shot.note
                                ))
                                .font(font_medium(px * 0.65))
                                .color(p.accent_text),
                            );
                        }
                    }
                    ui.label(
                        RichText::new(&scene.speech)
                            .font(font_body(px))
                            .color(p.text_primary),
                    );
                }
            });
        });
    });
    let viewport = out.inner_rect;
    let max_scroll = (out.content_size.y - viewport.height()).max(0.);
    if state.prompter_playing {
        let now = Instant::now();
        let dt = state
            .prompter_last_tick
            .replace(now)
            .map_or(0., |prev| now.duration_since(prev).as_secs_f32());
        state.prompter_scroll_y +=
            dt.min(0.1) * krono_core::storyboard::clamp_wpm(state.doc.wpm) as f32 * (px / 520.);
        if max_scroll <= 1. || state.prompter_scroll_y >= max_scroll {
            state.prompter_scroll_y = max_scroll;
            state.prompter_playing = false;
            state.prompter_last_tick = None;
        } else {
            ui.ctx().request_repaint();
        }
    } else {
        state.prompter_scroll_y = out.state.clamped_offset().y;
    }
    if let Some(timer) = timer {
        let total = total_duration_sec(&state.doc);
        let elapsed = (total as f32 * state.prompter_scroll_y / max_scroll.max(1.)) as u32;
        ui.painter().text(
            timer.center(),
            egui::Align2::CENTER_CENTER,
            format!(
                "{} / {}",
                format_duration_mmss(elapsed),
                format_duration_mmss(total)
            ),
            font_medium(12.),
            p.text_secondary,
        );
    }
    if state.prompter_focus_guide {
        guide(ui, p, viewport);
    }
    dirty
}
fn guide(ui: &Ui, p: &ThemePalette, rect: Rect) {
    let painter = ui.painter().with_clip_rect(rect);
    let y = rect.top() + rect.height() * 0.34;
    let band = Rect::from_center_size(pos2(rect.center().x, y), vec2(rect.width(), 52.));
    painter.rect_filled(band, 0, with_alpha(p.accent, 0.08));
    for edge in [band.top(), band.bottom()] {
        painter.hline(
            rect.x_range(),
            edge,
            Stroke::new(1., with_alpha(p.accent, 0.32)),
        );
    }
    for (x, dx) in [(rect.left(), 7.), (rect.right(), -7.)] {
        painter.add(egui::Shape::convex_polygon(
            vec![pos2(x, y - 5.), pos2(x + dx, y), pos2(x, y + 5.)],
            p.accent,
            Stroke::NONE,
        ));
    }
}
