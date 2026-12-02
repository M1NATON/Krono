use super::widgets::{section_intro, settings_card};
use crate::config::AppConfig;
use crate::i18n::strings;
use crate::ui::components::{hairline_h, icon_button, secondary_button};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{self, vec2, Align, CornerRadius, CursorIcon, Layout, Margin, Sense, Stroke, Ui};

pub(super) fn render_shortcuts_tab(
    ui: &mut Ui,
    p: &ThemePalette,
    cfg: &mut AppConfig,
    recording_shortcut: &mut Option<crate::keybindings::ShortcutAction>,
    actions: &mut Vec<UiAction>,
) {
    let lang = cfg.language;
    let s = strings(lang);
                    use crate::keybindings::{
                        capture_pressed_combo, find_conflicts, ShortcutAction, ShortcutCategory,
                    };

                    if let Some(rec_action) = *recording_shortcut {
                        if ui.ctx().input(|i| i.key_pressed(egui::Key::Escape)) {
                            *recording_shortcut = None;
                        } else if let Some(combo) = ui.ctx().input(capture_pressed_combo) {
                            cfg.keybindings.set(rec_action, combo);
                            *recording_shortcut = None;
                            actions.push(UiAction::ConfigChanged);
                        }
                    }

                    let conflicts = find_conflicts(&cfg.keybindings);

                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            section_intro(ui, p, s.settings_tab_shortcuts, s.settings_shortcuts_desc);
                        });
                        if cfg.keybindings.has_any_overrides() {
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if secondary_button(ui, p, Some(Icon::RotateCcw), s.sc_reset_all)
                                    .clicked()
                                {
                                    cfg.keybindings.reset_all();
                                    *recording_shortcut = None;
                                    actions.push(UiAction::ConfigChanged);
                                }
                            });
                        }
                    });
                    ui.add_space(12.0);

                    if !conflicts.is_empty() {
                        egui::Frame::NONE
                            .fill(with_alpha(p.danger, 0.12))
                            .stroke(Stroke::new(1.2_f32, p.danger))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 10))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let (ir, _) =
                                        ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                                    draw_icon(ui.painter(), ir, Icon::Alert, p.danger);
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "{} {}",
                                            s.sc_conflict_banner,
                                            conflicts.len()
                                        ))
                                        .font(font_semibold(13.0))
                                        .color(p.danger),
                                    );
                                });
                            });
                        ui.add_space(12.0);
                    }

                    for cat in ShortcutCategory::ALL {
                        let cat_title = match cat {
                            ShortcutCategory::TabsNav => s.sc_cat_tabs,
                            ShortcutCategory::FocusZones => s.sc_cat_focus,
                            ShortcutCategory::SearchCreate => s.sc_cat_search,
                            ShortcutCategory::EditorView => s.sc_cat_editor,
                        };
                        ui.label(
                            egui::RichText::new(cat_title)
                                .font(font_semibold(13.5))
                                .color(p.text_secondary),
                        );
                        ui.add_space(6.0);

                        let cat_actions: Vec<ShortcutAction> = ShortcutAction::ALL
                            .iter()
                            .copied()
                            .filter(|a| a.category() == *cat)
                            .collect();

                        settings_card(ui, p, |ui| {
                            for (idx, action) in cat_actions.iter().copied().enumerate() {
                                if idx > 0 {
                                    ui.add_space(6.0);
                                    hairline_h(ui, p);
                                    ui.add_space(6.0);
                                }
                                let conflict_others = conflicts.get(&action);
                                let is_conflict = conflict_others.is_some();
                                let is_rec = *recording_shortcut == Some(action);
                                let customized = cfg.keybindings.is_customized(action);
                                let combo = cfg.keybindings.combo_for(action);

                                let row_frame = if is_conflict {
                                    egui::Frame::NONE
                                        .fill(with_alpha(p.danger, 0.08))
                                        .stroke(Stroke::new(1.2_f32, p.danger))
                                        .corner_radius(CornerRadius::same(7))
                                        .inner_margin(Margin::symmetric(8, 6))
                                } else {
                                    egui::Frame::NONE
                                        .inner_margin(Margin::symmetric(2, 2))
                                };

                                row_frame.show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    let left_w = (ui.available_width() - 210.0).max(120.0);
                                    ui.horizontal(|ui| {
                                        ui.vertical(|ui| {
                                            ui.set_width(left_w);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(action.label(lang))
                                                        .font(font_body(13.0))
                                                        .color(if is_conflict {
                                                            p.danger
                                                        } else {
                                                            p.text_primary
                                                        }),
                                                )
                                                .wrap(),
                                            );
                                            if let Some(others) = conflict_others {
                                                let names: Vec<&str> = others
                                                    .iter()
                                                    .map(|o| o.label(lang))
                                                    .collect();
                                                ui.horizontal(|ui| {
                                                    let (ir, _) = ui.allocate_exact_size(
                                                        vec2(12.0, 12.0),
                                                        Sense::hover(),
                                                    );
                                                    draw_icon(
                                                        ui.painter(),
                                                        ir,
                                                        Icon::Alert,
                                                        p.danger,
                                                    );
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(format!(
                                                                "{} {}",
                                                                s.sc_conflict_with,
                                                                names.join(", ")
                                                            ))
                                                            .font(font_medium(11.5))
                                                            .color(p.danger),
                                                        )
                                                        .wrap(),
                                                    );
                                                });
                                            }
                                        });

                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            let btn_text = if is_rec {
                                                s.sc_recording_prompt.to_string()
                                            } else {
                                                combo.format_display()
                                            };
                                            let btn_fill = if is_rec {
                                                p.accent_soft
                                            } else if is_conflict {
                                                with_alpha(p.danger, 0.14)
                                            } else {
                                                p.bg_input
                                            };
                                            let btn_stroke = if is_rec {
                                                Stroke::new(1.5_f32, p.accent)
                                            } else if is_conflict {
                                                Stroke::new(1.2_f32, p.danger)
                                            } else {
                                                Stroke::new(1.0_f32, p.border_subtle)
                                            };
                                            let btn_fg = if is_rec {
                                                p.accent_text
                                            } else if is_conflict {
                                                p.danger
                                            } else {
                                                p.text_primary
                                            };
                                            let key_btn = ui.add(
                                                egui::Button::new(
                                                    egui::RichText::new(btn_text)
                                                        .font(font_mono(12.0))
                                                        .color(btn_fg),
                                                )
                                                .fill(btn_fill)
                                                .stroke(btn_stroke)
                                                .corner_radius(CornerRadius::same(6))
                                                .min_size(vec2(96.0, 26.0)),
                                            );
                                            if key_btn
                                                .on_hover_cursor(CursorIcon::PointingHand)
                                                .clicked()
                                            {
                                                *recording_shortcut = if is_rec {
                                                    None
                                                } else {
                                                    Some(action)
                                                };
                                            }
                                            if customized
                                                && icon_button(
                                                    ui,
                                                    p,
                                                    Icon::RotateCcw,
                                                    s.sc_reset_one,
                                                    false,
                                                )
                                                .clicked()
                                            {
                                                cfg.keybindings.reset(action);
                                                if is_rec {
                                                    *recording_shortcut = None;
                                                }
                                                actions.push(UiAction::ConfigChanged);
                                            }
                                        });
                                    });
                                });
                            }
                        });
                        ui.add_space(12.0);
                    }

                    ui.label(
                        egui::RichText::new(s.sc_fixed_note)
                            .font(font_body(11.5))
                            .color(p.text_muted),
                    );
}
