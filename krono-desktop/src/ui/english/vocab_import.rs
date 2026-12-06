use super::state::EnglishHubState;
use crate::i18n::{strings, Lang};
use crate::ui::components::{hairline_h, icon_button};
use crate::ui::icons::Icon;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::{EnglishAction, UiAction};
use eframe::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Layout, Margin, RichText, Sense,
    Stroke, Vec2,
};
use krono_core::english::parse_bulk_import;
use std::collections::HashSet;

pub(super) fn render_import_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
    actions: &mut Vec<UiAction>,
) {
    if !state.import_open {
        return;
    }
    let s = strings(lang);
    let existing: HashSet<String> = state
        .doc
        .entries
        .iter()
        .map(|e| e.en.trim().to_lowercase())
        .collect();
    let parsed = parse_bulk_import(&state.import_text);
    let new_count = parsed
        .iter()
        .filter(|r| !existing.contains(&r.en.to_lowercase()))
        .count();
    let dup_count = parsed.len().saturating_sub(new_count);

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.import_open = false;
        return;
    }

    let screen = ctx.viewport_rect();
    let mut close = false;

    egui::Area::new(egui::Id::unique("eng_import_backdrop"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let resp = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, if p.is_dark { 145 } else { 80 }),
            );
            if resp.clicked() {
                close = true;
            }
        });

    let modal_w = (screen.width() * 0.85).clamp(300.0, 540.0);
    let max_h = (screen.height() * 0.82 - 140.0).clamp(140.0, 320.0);

    egui::Area::new(egui::Id::unique("eng_import_modal"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(18))
                .show(ui, |ui| {
                    ui.set_width(modal_w);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(s.eng_import_title)
                                .font(font_semibold(16.0))
                                .color(p.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::Close, s.cancel_btn, false).clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(6.0);
                    hairline_h(ui, p);
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(s.eng_import_hint)
                            .font(font_body(12.0))
                            .color(p.text_secondary),
                    );
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .max_height(max_h)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut state.import_text)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(9)
                                    .hint_text("focus | фокус | Keep focus. | Держи фокус."),
                            );
                        });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let preview = if lang == Lang::Ru {
                            format!("Новых: {new_count} · пропущено дублей: {dup_count}")
                        } else {
                            format!("New: {new_count} · skipped duplicates: {dup_count}")
                        };
                        ui.label(
                            RichText::new(preview)
                                .font(font_medium(12.0))
                                .color(p.text_secondary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let btn = egui::Button::new(
                                RichText::new(s.eng_import_confirm)
                                    .font(font_medium(12.5))
                                    .color(Color32::WHITE),
                            )
                            .fill(if new_count > 0 { p.accent } else { p.bg_hover })
                            .corner_radius(CornerRadius::same(7))
                            .min_size(vec2(120.0, 30.0));
                            if ui
                                .add_enabled(new_count > 0, btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                let raw = std::mem::take(&mut state.import_text);
                                state.import_open = false;
                                actions.push(EnglishAction::BulkImport(raw).into());
                            }
                        });
                    });
                });
        });

    if close {
        state.import_open = false;
    }
}
