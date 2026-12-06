use super::packs_data::built_in_packs;
use super::state::EnglishHubState;
use crate::i18n::{strings, Lang};
use crate::ui::components::{hairline_h, icon_button};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::{EnglishAction, UiAction};
use eframe::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Layout, Margin, RichText, Sense,
    Stroke, Vec2,
};
use std::collections::HashSet;

pub(super) fn render_packs_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
    actions: &mut Vec<UiAction>,
) {
    if !state.packs_open {
        return;
    }
    let s = strings(lang);
    let known_keys: HashSet<String> = state
        .doc
        .entries
        .iter()
        .map(|e| e.en.trim().to_lowercase())
        .collect();

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.packs_open = false;
        return;
    }

    let screen = ctx.viewport_rect();
    let mut close = false;

    egui::Area::new(egui::Id::unique("eng_packs_backdrop"))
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

    let modal_w = (screen.width() * 0.85).clamp(300.0, 600.0);
    let scroll_max_h = (screen.height() * 0.82 - 84.0).clamp(180.0, 520.0);

    egui::Area::new(egui::Id::unique("eng_packs_modal"))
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
                            RichText::new(s.eng_packs_title)
                                .font(font_semibold(16.0))
                                .color(p.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::Close, s.cancel_btn, false).clicked() {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    hairline_h(ui, p);
                    ui.add_space(10.0);

                    egui::ScrollArea::vertical()
                        .max_height(scroll_max_h)
                        .auto_shrink([false, true])
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing.y = 10.0;
                            for pack in built_in_packs() {
                                let total = pack.words.len();
                                let added = pack
                                    .words
                                    .iter()
                                    .filter(|w| known_keys.contains(&w.en.trim().to_lowercase()))
                                    .count();
                                let remaining = total.saturating_sub(added);
                                let frac = if total > 0 {
                                    (added as f32 / total as f32).clamp(0.0, 1.0)
                                } else {
                                    0.0
                                };
                                let title = if lang == Lang::Ru {
                                    pack.title_ru
                                } else {
                                    pack.title_en
                                };
                                let desc = if lang == Lang::Ru {
                                    pack.desc_ru
                                } else {
                                    pack.desc_en
                                };

                                egui::Frame::NONE
                                    .fill(p.bg_canvas)
                                    .stroke(Stroke::new(1.0, p.border_subtle))
                                    .corner_radius(CornerRadius::same(10))
                                    .inner_margin(Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.vertical(|ui| {
                                                ui.set_max_width(
                                                    (ui.available_width() - 180.0).max(160.0),
                                                );
                                                ui.label(
                                                    RichText::new(title)
                                                        .font(font_semibold(14.0))
                                                        .color(p.text_primary),
                                                );
                                                ui.label(
                                                    RichText::new(desc)
                                                        .font(font_body(12.0))
                                                        .color(p.text_secondary),
                                                );
                                            });
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    if remaining == 0 {
                                                        ui.horizontal(|ui| {
                                                            let (ir, _) = ui.allocate_exact_size(
                                                                vec2(14.0, 14.0),
                                                                Sense::hover(),
                                                            );
                                                            draw_icon(
                                                                ui.painter(),
                                                                ir,
                                                                Icon::Check,
                                                                p.success,
                                                            );
                                                            ui.label(
                                                                RichText::new(s.eng_packs_done)
                                                                    .font(font_medium(12.0))
                                                                    .color(p.success),
                                                            );
                                                        });
                                                    } else {
                                                        for count in [10usize, 5] {
                                                            let lbl = if count == 10 {
                                                                s.eng_packs_take_10
                                                            } else {
                                                                s.eng_packs_take_5
                                                            };
                                                            let btn = egui::Button::new(
                                                                RichText::new(lbl)
                                                                    .font(font_medium(12.0))
                                                                    .color(if count == 10 {
                                                                        Color32::WHITE
                                                                    } else {
                                                                        p.text_primary
                                                                    }),
                                                            )
                                                            .fill(if count == 10 {
                                                                p.accent
                                                            } else {
                                                                p.bg_elevated
                                                            })
                                                            .stroke(if count == 10 {
                                                                Stroke::NONE
                                                            } else {
                                                                Stroke::new(1.0, p.border_subtle)
                                                            })
                                                            .corner_radius(CornerRadius::same(7))
                                                            .min_size(vec2(76.0, 28.0));
                                                            if ui
                                                                .add(btn)
                                                                .on_hover_cursor(
                                                                    CursorIcon::PointingHand,
                                                                )
                                                                .clicked()
                                                            {
                                                                actions.push(
                                                                    EnglishAction::TakeFromPack {
                                                                        pack_id: pack
                                                                            .id
                                                                            .to_string(),
                                                                        count,
                                                                    }
                                                                    .into(),
                                                                );
                                                            }
                                                        }
                                                    }
                                                },
                                            );
                                        });

                                        ui.add_space(8.0);
                                        hairline_h(ui, p);
                                        ui.add_space(6.0);
                                        let is_expanded =
                                            state.expanded_pack_id.as_deref() == Some(pack.id);
                                        ui.horizontal(|ui| {
                                            let bar_w = (ui.available_width() - 160.0).max(80.0);
                                            let (bar_r, _) = ui.allocate_exact_size(
                                                vec2(bar_w, 6.0),
                                                Sense::hover(),
                                            );
                                            ui.painter().rect_filled(
                                                bar_r,
                                                CornerRadius::same(3),
                                                p.bg_elevated,
                                            );
                                            if frac > 0.0 {
                                                let fill_r = egui::Rect::from_min_size(
                                                    bar_r.min,
                                                    vec2(
                                                        (bar_r.width() * frac).max(6.0),
                                                        bar_r.height(),
                                                    ),
                                                );
                                                ui.painter().rect_filled(
                                                    fill_r,
                                                    CornerRadius::same(3),
                                                    p.accent,
                                                );
                                            }
                                            ui.with_layout(
                                                Layout::right_to_left(Align::Center),
                                                |ui| {
                                                    ui.spacing_mut().item_spacing.x = 8.0;
                                                    let toggle_lbl = if is_expanded {
                                                        s.eng_packs_preview_hide
                                                    } else {
                                                        s.eng_packs_preview_show
                                                    };
                                                    let toggle_btn = egui::Button::new(
                                                        RichText::new(toggle_lbl)
                                                            .font(font_medium(11.0))
                                                            .color(p.accent_text),
                                                    )
                                                    .fill(Color32::TRANSPARENT)
                                                    .stroke(Stroke::NONE)
                                                    .min_size(vec2(0.0, 20.0));
                                                    if ui
                                                        .add(toggle_btn)
                                                        .on_hover_cursor(CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        state.expanded_pack_id = if is_expanded {
                                                            None
                                                        } else {
                                                            Some(pack.id.to_string())
                                                        };
                                                    }
                                                    ui.label(
                                                        RichText::new(format!("{added} / {total}"))
                                                            .font(font_medium(11.5))
                                                            .color(p.text_muted),
                                                    );
                                                },
                                            );
                                        });

                                        if is_expanded {
                                            ui.add_space(6.0);
                                            hairline_h(ui, p);
                                            ui.add_space(6.0);
                                            let mut preview_words: Vec<_> = pack
                                                .words
                                                .iter()
                                                .map(|w| {
                                                    let in_vocab = known_keys
                                                        .contains(&w.en.trim().to_lowercase());
                                                    (w, in_vocab)
                                                })
                                                .collect();
                                            preview_words.sort_by_key(|(_, in_v)| *in_v);
                                            egui::ScrollArea::vertical()
                                                .id_salt(("pack_preview", pack.id))
                                                .max_height(150.0)
                                                .show(ui, |ui| {
                                                    ui.spacing_mut().item_spacing.y = 3.0;
                                                    for (w, in_vocab) in
                                                        preview_words.into_iter().take(25)
                                                    {
                                                        ui.horizontal(|ui| {
                                                            ui.label(
                                                                RichText::new(&w.en)
                                                                    .font(font_medium(12.0))
                                                                    .color(if in_vocab {
                                                                        p.text_muted
                                                                    } else {
                                                                        p.text_primary
                                                                    }),
                                                            );
                                                            ui.label(
                                                                RichText::new("—")
                                                                    .font(font_body(11.5))
                                                                    .color(p.text_muted),
                                                            );
                                                            ui.label(
                                                                RichText::new(&w.ru)
                                                                    .font(font_body(12.0))
                                                                    .color(p.text_secondary),
                                                            );
                                                            if in_vocab {
                                                                ui.with_layout(
                                                                    Layout::right_to_left(
                                                                        Align::Center,
                                                                    ),
                                                                    |ui| {
                                                                        ui.label(
                                                                            RichText::new(
                                                                                s.eng_packs_in_vocab,
                                                                            )
                                                                            .font(font_medium(10.5))
                                                                            .color(p.success),
                                                                        );
                                                                    },
                                                                );
                                                            }
                                                        });
                                                    }
                                                });
                                        }
                                    });
                            }
                        });
                });
        });

    if close {
        state.packs_open = false;
    }
}
