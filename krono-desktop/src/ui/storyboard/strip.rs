use super::state::{StoryboardEditorState, StoryboardViewMode};
use super::{shot_kind_color, shot_kind_label, shot_kind_token};
use crate::i18n::Strings;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Layout, Margin, Rect, RichText, Sense,
    Stroke, Ui,
};
use krono_core::storyboard::{compute_timecodes, dominant_shot_kind, format_timecode_compact};

pub(super) fn render_strip(
    ui: &mut Ui,
    p: &ThemePalette,
    s: &Strings,
    state: &mut StoryboardEditorState,
) {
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
                    let card_w = 240.0;
                    let card_h = (ui.available_height() - 24.0).clamp(200.0, 340.0);

                    let (card_r, card_resp) =
                        ui.allocate_exact_size(vec2(card_w, card_h), Sense::click());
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
                    child.set_clip_rect(inner);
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
                                            RichText::new(shot_kind_label(sh.kind, s))
                                                .font(font_medium(10.5))
                                                .color(fg),
                                        );
                                    });
                            }
                        });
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
                    let _ = pos2(0.0, 0.0);
                }
            });
        });
}
