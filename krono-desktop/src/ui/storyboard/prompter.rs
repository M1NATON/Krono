use super::shot_kind_label;
use super::state::StoryboardEditorState;
use crate::i18n::Strings;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use eframe::egui::{self, vec2, Align, CornerRadius, CursorIcon, Layout, RichText, Stroke, Ui};

pub(super) fn render_prompter(
    ui: &mut Ui,
    p: &ThemePalette,
    s: &Strings,
    state: &mut StoryboardEditorState,
) {
    // Compact A− / A+ font size bar
    ui.horizontal(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let plus = egui::Button::new(
                RichText::new("A+")
                    .font(font_medium(12.0))
                    .color(p.text_primary),
            )
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(6));
            if ui
                .add(plus)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                state.prompter_font_px = (state.prompter_font_px + 1.5).clamp(16.0, 32.0);
            }

            ui.label(
                RichText::new(format!("{}px", state.prompter_font_px.round() as i32))
                    .font(font_body(11.5))
                    .color(p.text_muted),
            );

            let minus = egui::Button::new(
                RichText::new("A−")
                    .font(font_medium(12.0))
                    .color(p.text_primary),
            )
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(6));
            if ui
                .add(minus)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                state.prompter_font_px = (state.prompter_font_px - 1.5).clamp(16.0, 32.0);
            }
        });
    });

    ui.add_space(6.0);
    let col_w = 680.0_f32.min((ui.available_width() - 32.0).max(240.0));
    let px = state.prompter_font_px.clamp(16.0, 32.0);

    egui::ScrollArea::vertical()
        .id_salt("sb_prompter_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.vertical_centered(|ui| {
                ui.allocate_ui_with_layout(vec2(col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
                    ui.set_width(col_w);
                    ui.spacing_mut().item_spacing.y = 14.0;

                    for (idx, sc) in state.doc.scenes.iter().enumerate() {
                        if !sc.title.trim().is_empty() {
                            ui.label(
                                RichText::new(format!("{}. {}", idx + 1, sc.title.trim()))
                                    .font(font_semibold((px * 0.72).max(12.0)))
                                    .color(p.text_muted),
                            );
                        }
                        for sh in &sc.shots {
                            let kind_lbl = shot_kind_label(sh.kind, s);
                            let cue = if sh.note.trim().is_empty() {
                                format!("[{kind_lbl}]")
                            } else {
                                format!("[{kind_lbl}: {}]", sh.note.trim())
                            };
                            ui.label(
                                RichText::new(cue)
                                    .font(font_medium((px * 0.78).max(13.0)))
                                    .color(p.text_muted),
                            );
                        }
                        let speech = sc.speech.trim();
                        if !speech.is_empty() {
                            ui.label(
                                RichText::new(speech)
                                    .font(font_body(px))
                                    .color(p.text_primary),
                            );
                        }
                        ui.add_space(8.0);
                    }
                });
            });
            ui.add_space(36.0);
        });
}
