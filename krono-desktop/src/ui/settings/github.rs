use super::widgets::{section_intro, setting_row, settings_card};
use super::SettingsCtx;
use crate::i18n::strings;
use crate::ui::components::{
    hairline_h, paint_badge_dot, primary_button, secondary_button, segmented_control,
    styled_text_input, toggle_switch,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{self, vec2, Align, CornerRadius, Layout, Margin, Sense, Ui};

pub(super) fn render_github_tab(
    ui: &mut Ui,
    p: &ThemePalette,
    sctx: &mut SettingsCtx<'_>,
) {
    let cfg = &mut *sctx.cfg;
    let has_saved_token = sctx.has_saved_token;
    let token_replace_mode = &mut *sctx.token_replace_mode;
    let token_draft = &mut *sctx.token_draft;
    let has_saved_tmdb_token = sctx.has_saved_tmdb_token;
    let tmdb_token_replace_mode = &mut *sctx.tmdb_token_replace_mode;
    let tmdb_token_draft = &mut *sctx.tmdb_token_draft;
    let test_feedback = sctx.test_feedback;
    let last_sync_info = sctx.last_sync_info;
    let sync_busy = sctx.sync_busy;
    let actions = &mut *sctx.actions;
    let lang = cfg.language;
    let s = strings(lang);
                    section_intro(ui, p, s.settings_tab_github, s.settings_github_desc);
                    ui.add_space(14.0);

                    // Connection summary card
                    let configured = cfg.is_github_configured(has_saved_token);
                    settings_card(ui, p, |ui| {
                        let narrow = ui.available_width() < 440.0;
                        let sync_text = format!(
                            "{} {}",
                            s.gh_last_sync,
                            last_sync_info.unwrap_or(s.gh_never_synced)
                        );
                        if narrow {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                                let (dot_r, _) =
                                    ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
                                paint_badge_dot(
                                    ui.painter(),
                                    dot_r.center(),
                                    if configured { p.success } else { p.text_muted },
                                );
                                ui.label(
                                    egui::RichText::new(if configured {
                                        s.gh_status_connected
                                    } else {
                                        s.gh_status_disconnected
                                    })
                                    .font(font_medium(13.5))
                                    .color(p.text_primary),
                                );
                                if configured {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "· {} ({})",
                                            cfg.github_repo.trim(),
                                            cfg.github_branch.trim()
                                        ))
                                        .font(font_mono(12.0))
                                        .color(p.text_secondary),
                                    );
                                }
                            });
                            ui.add_space(4.0);
                            ui.label(
                                egui::RichText::new(sync_text)
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                            );
                        } else {
                            ui.horizontal(|ui| {
                                let (dot_r, _) =
                                    ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
                                paint_badge_dot(
                                    ui.painter(),
                                    dot_r.center(),
                                    if configured { p.success } else { p.text_muted },
                                );
                                ui.label(
                                    egui::RichText::new(if configured {
                                        s.gh_status_connected
                                    } else {
                                        s.gh_status_disconnected
                                    })
                                    .font(font_medium(13.5))
                                    .color(p.text_primary),
                                );
                                if configured {
                                    ui.label(
                                        egui::RichText::new(format!(
                                            "· {} ({})",
                                            cfg.github_repo.trim(),
                                            cfg.github_branch.trim()
                                        ))
                                        .font(font_mono(12.0))
                                        .color(p.text_secondary),
                                    );
                                }
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    ui.label(
                                        egui::RichText::new(sync_text)
                                            .font(font_body(12.0))
                                            .color(p.text_muted),
                                    );
                                });
                            });
                        }
                    });

                    ui.add_space(14.0);

                    settings_card(ui, p, |ui| {
                        ui.label(
                            egui::RichText::new(s.gh_repo_label)
                                .font(font_medium(12.5))
                                .color(p.text_secondary),
                        );
                        ui.add_space(5.0);
                        if styled_text_input(
                            ui,
                            p,
                            &mut cfg.github_repo,
                            s.gh_repo_hint,
                            false,
                            f32::INFINITY,
                        )
                        .changed()
                        {
                            actions.push(UiAction::ConfigChanged);
                        }

                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(s.gh_branch_label)
                                .font(font_medium(12.5))
                                .color(p.text_secondary),
                        );
                        ui.add_space(5.0);
                        if styled_text_input(
                            ui,
                            p,
                            &mut cfg.github_branch,
                            "main",
                            false,
                            190.0,
                        )
                        .changed()
                        {
                            actions.push(UiAction::ConfigChanged);
                        }

                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(s.gh_token_label)
                                .font(font_medium(12.5))
                                .color(p.text_secondary),
                        );
                        ui.add_space(5.0);
                        if has_saved_token && !*token_replace_mode {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                egui::Frame::NONE
                                    .fill(p.success_soft)
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::symmetric(10, 5))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 6.0;
                                            let (ir, _) = ui.allocate_exact_size(
                                                vec2(12.0, 12.0),
                                                Sense::hover(),
                                            );
                                            draw_icon(ui.painter(), ir, Icon::Check, p.success);
                                            ui.label(
                                                egui::RichText::new(s.gh_token_saved)
                                                    .font(font_medium(12.0))
                                                    .color(p.success),
                                            );
                                        });
                                    });
                                if secondary_button(ui, p, Some(Icon::Edit), s.gh_token_replace)
                                    .clicked()
                                {
                                    token_draft.clear();
                                    *token_replace_mode = true;
                                }
                                if secondary_button(ui, p, Some(Icon::Trash), s.gh_token_delete)
                                    .clicked()
                                {
                                    actions.push(UiAction::DeleteGitHubToken);
                                }
                            });
                        } else {
                            if !has_saved_token {
                                ui.label(
                                    egui::RichText::new(s.gh_token_missing)
                                        .font(font_body(12.0))
                                        .color(p.text_muted),
                                );
                                ui.add_space(4.0);
                            }
                            let tok_w = (ui.available_width() - 180.0).max(160.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                styled_text_input(
                                    ui,
                                    p,
                                    token_draft,
                                    s.gh_token_hint,
                                    true,
                                    tok_w,
                                );
                                ui.add_enabled_ui(!token_draft.trim().is_empty(), |ui| {
                                    if primary_button(
                                        ui,
                                        p,
                                        Some(Icon::Check),
                                        s.gh_token_save,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::SaveGitHubToken);
                                    }
                                });
                                if *token_replace_mode
                                    && secondary_button(ui, p, Some(Icon::Close), s.cancel_btn)
                                        .clicked()
                                {
                                    token_draft.clear();
                                    *token_replace_mode = false;
                                }
                            });
                        }

                        ui.add_space(14.0);
                        ui.add_enabled_ui(!sync_busy, |ui| {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                if secondary_button(ui, p, Some(Icon::GitHub), s.gh_test_btn)
                                    .clicked()
                                {
                                    actions.push(UiAction::TestGitHubConnection);
                                }
                                if primary_button(
                                    ui,
                                    p,
                                    Some(Icon::Sync),
                                    if sync_busy {
                                        s.syncing_label
                                    } else {
                                        s.gh_sync_now_btn
                                    },
                                    false,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::SyncNow);
                                }
                            });
                        });

                        if let Some((ok, msg)) = test_feedback {
                            ui.add_space(12.0);
                            egui::Frame::NONE
                                .fill(if *ok { p.success_soft } else { p.danger_soft })
                                .corner_radius(CornerRadius::same(7))
                                .inner_margin(Margin::symmetric(12, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui
                                            .allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                        draw_icon(
                                            ui.painter(),
                                            ir,
                                            if *ok { Icon::Check } else { Icon::Alert },
                                            if *ok { p.success } else { p.danger },
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(msg)
                                                    .font(font_medium(12.5))
                                                    .color(if *ok { p.success } else { p.danger }),
                                            )
                                            .wrap(),
                                        );
                                    });
                                });
                        }
                    });

                    ui.add_space(14.0);

                    settings_card(ui, p, |ui| {
                        setting_row(
                            ui,
                            p,
                            s.settings_auto_sync,
                            s.settings_auto_sync_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_auto_sync_start",
                                    &mut cfg.auto_sync_on_start,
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
                            s.settings_auto_sync_after_save,
                            s.settings_auto_sync_after_save_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_auto_sync_after_save",
                                    &mut cfg.auto_sync_after_save,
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
                            s.settings_sync_interval,
                            s.settings_sync_interval_desc,
                            210.0,
                            |ui| {
                                let mut interval = cfg.auto_sync_interval_mins;
                                if segmented_control(
                                    ui,
                                    p,
                                    "settings_sync_interval_seg",
                                    &mut interval,
                                    &[
                                        (0u32, None, s.sync_interval_off),
                                        (5u32, None, s.sync_interval_5m),
                                        (15u32, None, s.sync_interval_15m),
                                    ],
                                ) {
                                    cfg.auto_sync_interval_mins = interval;
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );
                    });

                    ui.add_space(14.0);

                    settings_card(ui, p, |ui| {
                        egui::CollapsingHeader::new(
                            egui::RichText::new(s.gh_guide_title)
                                .font(font_medium(13.0))
                                .color(p.accent_text),
                        )
                        .show(ui, |ui| {
                            ui.add_space(4.0);
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(s.gh_guide_body)
                                        .font(font_body(12.5))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                        });
                    });

                    ui.add_space(14.0);
                    settings_card(ui, p, |ui| {
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                            let (dot_r, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
                            paint_badge_dot(
                                ui.painter(),
                                dot_r.center(),
                                if has_saved_tmdb_token { p.success } else { p.text_muted },
                            );
                            ui.label(
                                egui::RichText::new(s.tmdb_section_title)
                                    .font(font_semibold(14.0))
                                    .color(p.text_primary),
                            );
                            ui.label(
                                egui::RichText::new(if has_saved_tmdb_token {
                                    s.tmdb_token_saved
                                } else {
                                    s.tmdb_token_missing
                                })
                                .font(font_body(12.0))
                                .color(if has_saved_tmdb_token { p.success } else { p.text_muted }),
                            );
                        });
                        ui.add_space(6.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(s.tmdb_section_desc)
                                    .font(font_body(12.5))
                                    .color(p.text_secondary),
                            )
                            .wrap(),
                        );
                        ui.add_space(10.0);

                        if has_saved_tmdb_token && !*tmdb_token_replace_mode {
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                if secondary_button(ui, p, Some(Icon::Edit), s.gh_token_replace)
                                    .clicked()
                                {
                                    tmdb_token_draft.clear();
                                    *tmdb_token_replace_mode = true;
                                }
                                if secondary_button(ui, p, Some(Icon::Trash), s.gh_token_delete)
                                    .clicked()
                                {
                                    actions.push(UiAction::DeleteTmdbToken);
                                }
                            });
                        } else {
                            let tok_w = (ui.available_width() - 180.0).max(160.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                                styled_text_input(
                                    ui,
                                    p,
                                    tmdb_token_draft,
                                    s.tmdb_token_hint,
                                    true,
                                    tok_w,
                                );
                                ui.add_enabled_ui(!tmdb_token_draft.trim().is_empty(), |ui| {
                                    if primary_button(
                                        ui,
                                        p,
                                        Some(Icon::Check),
                                        s.gh_token_save,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        actions.push(UiAction::SaveTmdbToken);
                                    }
                                });
                                if *tmdb_token_replace_mode
                                    && secondary_button(ui, p, Some(Icon::Close), s.cancel_btn)
                                        .clicked()
                                {
                                    tmdb_token_draft.clear();
                                    *tmdb_token_replace_mode = false;
                                }
                            });
                        }

                        ui.add_space(12.0);
                        hairline_h(ui, p);
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                            ui.label(
                                egui::RichText::new(s.tmdb_lang_label)
                                    .font(font_body(12.5))
                                    .color(p.text_secondary),
                            );
                            let mut cur_lang = match cfg.tmdb_language.trim() {
                                "ru-RU" => "ru-RU",
                                "en-US" => "en-US",
                                _ => "",
                            };
                            if segmented_control(
                                ui,
                                p,
                                "tmdb_lang_seg",
                                &mut cur_lang,
                                &[
                                    ("", None, s.tmdb_lang_auto),
                                    ("ru-RU", None, "RU"),
                                    ("en-US", None, "EN"),
                                ],
                            ) {
                                cfg.tmdb_language = cur_lang.to_string();
                                actions.push(UiAction::ConfigChanged);
                            }
                        });
                    });
}
