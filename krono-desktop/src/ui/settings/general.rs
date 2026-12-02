use super::widgets::{section_intro, setting_row, settings_card, settings_group_heading};
use crate::config::{AppConfig, StartupMode};
use crate::i18n::{strings, Lang};
use crate::ui::components::{hairline_h, segmented_control, styled_text_input, toggle_switch};
use crate::ui::theme::{font_body, font_medium, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{self, vec2, Align, CornerRadius, Layout, Stroke, Ui};

pub(super) fn render_general_tab(
    ui: &mut Ui,
    p: &ThemePalette,
    cfg: &mut AppConfig,
    actions: &mut Vec<UiAction>,
) {
    let lang = cfg.language;
    let s = strings(lang);
                    section_intro(ui, p, s.settings_tab_general, s.settings_general_desc);
                    ui.add_space(14.0);

                    settings_group_heading(ui, p, s.settings_grp_lang_startup);
                    settings_card(ui, p, |ui| {
                        setting_row(
                            ui,
                            p,
                            s.settings_language,
                            s.settings_language_desc,
                            210.0,
                            |ui| {
                                let mut chosen = cfg.language;
                                if segmented_control(
                                    ui,
                                    p,
                                    "settings_lang_seg",
                                    &mut chosen,
                                    &[(Lang::Ru, None, "Русский"), (Lang::En, None, "English")],
                                ) {
                                    cfg.language = chosen;
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );

                        ui.add_space(12.0);
                        hairline_h(ui, p);
                        ui.add_space(12.0);

                        setting_row(
                            ui,
                            p,
                            s.settings_startup_mode,
                            s.settings_startup_mode_desc,
                            240.0,
                            |ui| {
                                if segmented_control(
                                    ui,
                                    p,
                                    "seg_startup_mode",
                                    &mut cfg.startup_mode,
                                    &[
                                        (StartupMode::EmptyScreen, None, s.settings_startup_empty),
                                        (
                                            StartupMode::RestoreTabs,
                                            None,
                                            s.settings_startup_restore,
                                        ),
                                    ],
                                ) {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );
                    });

                    ui.add_space(14.0);
                    settings_group_heading(ui, p, s.settings_grp_behavior);
                    settings_card(ui, p, |ui| {
                        setting_row(
                            ui,
                            p,
                            s.settings_auto_save,
                            s.settings_auto_save_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_auto_save",
                                    &mut cfg.auto_save_enabled,
                                ) {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );

                        ui.add_space(12.0);
                        hairline_h(ui, p);
                        ui.add_space(12.0);

                        setting_row(
                            ui,
                            p,
                            s.settings_task_notifications,
                            s.settings_task_notifications_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_task_notifications",
                                    &mut cfg.task_notifications,
                                ) {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );
                    });

                    ui.add_space(14.0);
                    settings_group_heading(ui, p, s.settings_grp_sidebar);
                    settings_card(ui, p, |ui| {
                        let nav_hdr = if lang == Lang::Ru {
                            "Пункты боковой панели"
                        } else {
                            "Sidebar Navigation Items"
                        };
                        ui.label(
                            egui::RichText::new(nav_hdr)
                                .font(font_medium(13.5))
                                .color(p.text_primary),
                        );
                        ui.add_space(8.0);
                        for (id, lbl, val) in [
                            ("sw_nav_tasks", s.nav_tasks, &mut cfg.nav_show_tasks),
                            ("sw_nav_table", s.nav_table, &mut cfg.nav_show_table),
                            ("sw_nav_board", s.nav_board, &mut cfg.nav_show_board),
                            ("sw_nav_graph", s.nav_graph, &mut cfg.nav_show_graph),
                            ("sw_nav_overview", s.nav_overview, &mut cfg.nav_show_overview),
                        ] {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(lbl)
                                        .font(font_body(13.0))
                                        .color(p.text_secondary),
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if toggle_switch(ui, p, id, val) {
                                        actions.push(UiAction::ConfigChanged);
                                    }
                                });
                            });
                            ui.add_space(4.0);
                        }

                        ui.add_space(10.0);
                        hairline_h(ui, p);
                        ui.add_space(10.0);

                        ui.label(
                            egui::RichText::new(s.settings_sb_modules)
                                .font(font_medium(13.5))
                                .color(p.text_primary),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(s.settings_sb_modules_desc)
                                .font(font_body(12.5))
                                .color(p.text_secondary),
                        );
                        ui.add_space(10.0);
                        setting_row(ui, p, s.settings_sb_show_block, "", 56.0, |ui| {
                            if toggle_switch(
                                ui,
                                p,
                                "sw_sb_modules",
                                &mut cfg.show_sidebar_modules,
                            ) {
                                actions.push(UiAction::ConfigChanged);
                            }
                        });
                        if cfg.show_sidebar_modules {
                            ui.add_space(8.0);
                            hairline_h(ui, p);
                            ui.add_space(8.0);
                            setting_row(ui, p, s.settings_sb_show_media, "", 56.0, |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_sb_mod_media",
                                    &mut cfg.show_module_media_library,
                                ) {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            });
                            ui.add_space(8.0);
                            setting_row(ui, p, s.settings_sb_show_english, "", 56.0, |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_sb_mod_english",
                                    &mut cfg.show_module_english,
                                ) {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            });
                            if cfg.show_module_english {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(s.settings_study_lang_label)
                                        .font(font_body(12.5))
                                        .color(p.text_secondary),
                                );
                                ui.add_space(4.0);
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                                    for (id, ru, en) in crate::config::STUDY_LANGUAGE_PRESETS {
                                        let lbl = if lang == Lang::Ru { *ru } else { *en };
                                        let active = cfg.study_language.eq_ignore_ascii_case(id)
                                            || cfg.study_language.eq_ignore_ascii_case(ru);
                                        let btn = egui::Button::new(
                                            egui::RichText::new(lbl)
                                                .font(font_medium(11.5))
                                                .color(if active { p.accent_text } else { p.text_secondary }),
                                        )
                                        .fill(if active { p.accent_soft } else { p.bg_sidebar })
                                        .stroke(Stroke::new(
                                            1.0_f32,
                                            if active { p.accent } else { p.border_hairline },
                                        ))
                                        .corner_radius(CornerRadius::same(6));
                                        if ui.add(btn).clicked() {
                                            cfg.study_language = (*id).to_string();
                                            actions.push(UiAction::ConfigChanged);
                                        }
                                    }
                                });
                                ui.add_space(6.0);
                                if styled_text_input(
                                    ui,
                                    p,
                                    &mut cfg.study_language,
                                    s.settings_study_lang_hint,
                                    false,
                                    240.0,
                                )
                                .changed()
                                {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            }
                        }
                    });
}
