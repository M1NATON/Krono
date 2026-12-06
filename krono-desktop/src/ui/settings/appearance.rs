use super::widgets::{section_intro, setting_row, settings_card, settings_group_heading};
use crate::config::{AccentPreset, AppConfig, BgArtFit, BgArtPreset, BgArtScope, ThemePreset};
use crate::i18n::{strings, Lang};
use crate::ui::bg_art::{custom_bg_error, get_or_load_preset_thumbnail};
use crate::ui::components::{
    hairline_h, primary_button, secondary_button, segmented_control, toggle_switch,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, ease_out_back, lerp_color, with_alpha};
use crate::ui::theme::{accent_swatch_color, font_body, font_medium, font_mono, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Layout, Rect, Sense, Stroke, Ui,
};

use crate::ui::ShellAction;

pub(super) fn render_appearance_tab(
    ui: &mut Ui,
    p: &ThemePalette,
    cfg: &mut AppConfig,
    actions: &mut Vec<UiAction>,
) {
    let lang = cfg.language;
    let s = strings(lang);
    section_intro(ui, p, s.settings_tab_appearance, s.settings_appearance_desc);
    ui.add_space(14.0);

    settings_card(ui, p, |ui| {
        ui.label(
            egui::RichText::new(s.settings_themes_heading)
                .font(font_medium(13.5))
                .color(p.text_primary),
        );
        ui.add_space(12.0);

        let theme_cols = if ui.available_width() < 420.0 { 2 } else { 3 };
        for row in ThemePreset::ALL.chunks(theme_cols) {
            ui.columns(theme_cols, |cols| {
                for (idx, &preset) in row.iter().enumerate() {
                    if theme_preview_card(
                        &mut cols[idx],
                        p,
                        lang,
                        preset,
                        cfg.accent,
                        cfg.theme == preset,
                    )
                    .clicked()
                    {
                        cfg.select_theme(preset);
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                }
            });
            ui.add_space(10.0);
        }
    });

    ui.add_space(14.0);

    settings_card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            s.settings_accent_heading,
            s.settings_accent_desc,
            170.0,
            |ui| {
                ui.allocate_ui_with_layout(
                    vec2(262.0, 26.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for acc in AccentPreset::ALL {
                            if accent_swatch_button(ui, p, lang, acc, cfg.accent == acc).clicked() {
                                cfg.accent = acc;
                                actions.push(ShellAction::ConfigChanged.into());
                            }
                        }
                    },
                );
            },
        );
    });

    ui.add_space(14.0);
    settings_group_heading(ui, p, s.settings_grp_background);
    settings_card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            s.settings_glass_ui,
            s.settings_glass_ui_desc,
            56.0,
            |ui| {
                if toggle_switch(ui, p, "sw_glass_ui", &mut cfg.glass_ui_enabled) {
                    actions.push(ShellAction::ConfigChanged.into());
                }
            },
        );

        if cfg.glass_ui_enabled {
            ui.add_space(12.0);
            hairline_h(ui, p);
            ui.add_space(12.0);

            let blur_id = egui::Id::unique("krono_glass_blur_draft");
            let mut draft_blur = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(blur_id))
                .unwrap_or(cfg.bg_art_blur_radius);
            setting_row(
                ui,
                p,
                s.settings_bg_art_blur_radius,
                s.settings_bg_art_blur_radius_desc,
                210.0,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().slider_width = 140.0;
                        let resp = ui.add(
                            egui::Slider::new(&mut draft_blur, 0.0..=14.0)
                                .step_by(0.5)
                                .show_value(false),
                        );
                        if resp.dragged() {
                            ui.ctx().data_mut(|d| d.insert_temp(blur_id, draft_blur));
                        } else if resp.drag_stopped()
                            || resp.lost_focus()
                            || (resp.changed() && !resp.dragged())
                        {
                            cfg.bg_art_blur_radius = draft_blur;
                            ui.ctx().data_mut(|d| d.remove::<f32>(blur_id));
                            actions.push(ShellAction::ConfigChanged.into());
                        } else if !resp.has_focus() {
                            ui.ctx().data_mut(|d| d.remove::<f32>(blur_id));
                        }
                        ui.label(
                            egui::RichText::new(format!("{:.1} px", draft_blur))
                                .font(font_mono(12.0))
                                .color(p.text_secondary),
                        );
                    });
                },
            );
        }

        ui.add_space(12.0);
        hairline_h(ui, p);
        ui.add_space(12.0);

        ui.label(
            egui::RichText::new(s.settings_bg_art_enabled)
                .font(font_medium(13.5))
                .color(p.text_primary),
        );
        ui.label(
            egui::RichText::new(s.settings_bg_art_enabled_desc)
                .font(font_body(12.0))
                .color(p.text_secondary),
        );
        ui.add_space(10.0);

        let active_preset = cfg.effective_bg_art_preset();
        for row in BgArtPreset::GALLERY.chunks(4) {
            ui.columns(4, |cols| {
                for (idx, &preset) in row.iter().enumerate() {
                    if bg_preset_tile(&mut cols[idx], p, lang, preset, active_preset == preset)
                        .clicked()
                    {
                        cfg.set_bg_art_preset(preset);
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                }
            });
            ui.add_space(8.0);
        }

        ui.add_space(4.0);
        let custom_selected = active_preset == BgArtPreset::Custom;
        let custom_file_name: String = cfg
            .bg_art_custom_path
            .as_deref()
            .and_then(|raw| std::path::Path::new(raw).file_name())
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_string();
        setting_row(
            ui,
            p,
            s.bg_custom_title,
            if custom_selected && !custom_file_name.is_empty() {
                &custom_file_name
            } else {
                s.bg_custom_desc
            },
            210.0,
            |ui| {
                ui.horizontal(|ui| {
                    let btn_label = if cfg.bg_art_custom_path.is_some() {
                        s.bg_custom_replace
                    } else {
                        s.bg_custom_choose
                    };
                    if secondary_button(ui, p, Some(Icon::Image), btn_label).clicked() {
                        if let Some(picked) = rfd::FileDialog::new()
                            .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
                            .pick_file()
                        {
                            cfg.bg_art_custom_path = Some(picked.to_string_lossy().into_owned());
                            cfg.set_bg_art_preset(BgArtPreset::Custom);
                            actions.push(ShellAction::ConfigChanged.into());
                        }
                    }
                    if custom_selected {
                        if secondary_button(ui, p, Some(Icon::Close), s.bg_custom_clear).clicked() {
                            cfg.bg_art_custom_path = None;
                            cfg.set_bg_art_preset(BgArtPreset::None);
                            actions.push(ShellAction::ConfigChanged.into());
                        }
                    } else if cfg.bg_art_custom_path.is_some()
                        && secondary_button(ui, p, None, s.bg_custom_title).clicked()
                    {
                        cfg.set_bg_art_preset(BgArtPreset::Custom);
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                });
            },
        );

        let bg_settings = cfg.bg_art_settings();
        if custom_bg_error(ui.ctx(), &bg_settings, p).is_some() {
            ui.add_space(6.0);
            ui.label(
                egui::RichText::new(s.bg_custom_missing)
                    .font(font_body(12.0))
                    .color(p.warning),
            );
        }

        if active_preset.is_active() {
            ui.add_space(12.0);
            hairline_h(ui, p);
            ui.add_space(12.0);

            setting_row(
                ui,
                p,
                s.settings_bg_art_scope,
                s.settings_bg_art_scope_desc,
                220.0,
                |ui| {
                    if segmented_control(
                        ui,
                        p,
                        "seg_bg_art_scope",
                        &mut cfg.bg_art_scope,
                        &[
                            (BgArtScope::Everywhere, None, s.bg_scope_everywhere),
                            (BgArtScope::EmptyOnly, None, s.bg_scope_empty_only),
                        ],
                    ) {
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                },
            );

            ui.add_space(12.0);
            hairline_h(ui, p);
            ui.add_space(12.0);

            setting_row(
                ui,
                p,
                s.settings_bg_art_opacity,
                s.settings_bg_art_opacity_desc,
                210.0,
                |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().slider_width = 140.0;
                        if ui
                            .add(
                                egui::Slider::new(&mut cfg.bg_art_opacity, 0.05..=1.00)
                                    .step_by(0.01)
                                    .show_value(false),
                            )
                            .changed()
                        {
                            actions.push(ShellAction::ConfigChanged.into());
                        }
                        let pct = (cfg.bg_art_opacity * 100.0).round() as i32;
                        ui.label(
                            egui::RichText::new(format!("{pct}%"))
                                .font(font_mono(12.0))
                                .color(p.text_secondary),
                        );
                    });
                },
            );

            if custom_selected {
                ui.add_space(12.0);
                hairline_h(ui, p);
                ui.add_space(12.0);

                let blur_id = egui::Id::unique("krono_custom_blur_draft");
                let mut draft_blur = ui
                    .ctx()
                    .data(|d| d.get_temp::<f32>(blur_id))
                    .unwrap_or(cfg.bg_art_custom_blur);
                setting_row(
                    ui,
                    p,
                    s.bg_custom_blur,
                    s.bg_custom_blur_desc,
                    210.0,
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().slider_width = 140.0;
                            let resp = ui.add(
                                egui::Slider::new(&mut draft_blur, 0.0..=20.0)
                                    .step_by(0.5)
                                    .show_value(false),
                            );
                            if resp.dragged() {
                                ui.ctx().data_mut(|d| d.insert_temp(blur_id, draft_blur));
                            } else if resp.drag_stopped()
                                || resp.lost_focus()
                                || (resp.changed() && !resp.dragged())
                            {
                                cfg.bg_art_custom_blur = draft_blur;
                                ui.ctx().data_mut(|d| d.remove::<f32>(blur_id));
                                actions.push(ShellAction::ConfigChanged.into());
                            } else if !resp.has_focus() {
                                ui.ctx().data_mut(|d| d.remove::<f32>(blur_id));
                            }
                            ui.label(
                                egui::RichText::new(format!("{:.1} px", draft_blur))
                                    .font(font_mono(12.0))
                                    .color(p.text_secondary),
                            );
                        });
                    },
                );

                ui.add_space(12.0);
                hairline_h(ui, p);
                ui.add_space(12.0);

                setting_row(ui, p, s.bg_custom_fit, s.bg_custom_fit_desc, 220.0, |ui| {
                    if segmented_control(
                        ui,
                        p,
                        "seg_bg_custom_fit",
                        &mut cfg.bg_art_custom_fit,
                        &[
                            (BgArtFit::Cover, None, s.bg_fit_cover),
                            (BgArtFit::Contain, None, s.bg_fit_contain),
                        ],
                    ) {
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                });

                ui.add_space(12.0);
                hairline_h(ui, p);
                ui.add_space(12.0);

                setting_row(ui, p, s.bg_custom_tint, s.bg_custom_tint_desc, 56.0, |ui| {
                    if toggle_switch(ui, p, "sw_bg_custom_tint", &mut cfg.bg_art_custom_tint) {
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                });
            }
        }
    });

    ui.add_space(14.0);
    settings_group_heading(ui, p, s.settings_grp_window);
    settings_card(ui, p, |ui| {
        setting_row(
            ui,
            p,
            s.settings_ui_zoom,
            s.settings_ui_zoom_desc,
            210.0,
            |ui| {
                ui.horizontal(|ui| {
                    if secondary_button(ui, p, None, "−").clicked() {
                        cfg.ui_zoom = crate::config::AppConfig::clamp_ui_zoom(cfg.ui_zoom - 0.10);
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                    let pct = (cfg.ui_zoom * 100.0).round() as i32;
                    ui.label(
                        egui::RichText::new(format!("{pct}%"))
                            .font(font_mono(12.5))
                            .color(p.text_primary),
                    );
                    if secondary_button(ui, p, None, "+").clicked() {
                        cfg.ui_zoom = crate::config::AppConfig::clamp_ui_zoom(cfg.ui_zoom + 0.10);
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                    if secondary_button(ui, p, None, s.settings_ui_zoom_reset).clicked() {
                        cfg.ui_zoom = 1.0;
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                });
            },
        );

        ui.add_space(12.0);
        hairline_h(ui, p);
        ui.add_space(12.0);

        setting_row(
            ui,
            p,
            s.settings_custom_titlebar,
            s.settings_custom_titlebar_desc,
            56.0,
            |ui| {
                if toggle_switch(ui, p, "sw_custom_titlebar", &mut cfg.custom_titlebar) {
                    actions.push(ShellAction::ConfigChanged.into());
                }
            },
        );

        ui.add_space(12.0);
        hairline_h(ui, p);
        ui.add_space(12.0);

        let (fps_title, fps_desc) = match lang {
            Lang::Ru => (
                "Частота кадров (FPS)",
                "144/240 Гц и Uncapped отключают VSync (требуется перезапуск)",
            ),
            Lang::En => (
                "Frame Rate Mode",
                "144/240 Hz and Uncapped disable VSync (restart required)",
            ),
        };
        setting_row(ui, p, fps_title, fps_desc, 250.0, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (mode, label) in [
                    (crate::config::FrameRateMode::AutoVsync, "VSync"),
                    (crate::config::FrameRateMode::Hz144, "144 Hz"),
                    (crate::config::FrameRateMode::Hz240, "240 Hz"),
                    (crate::config::FrameRateMode::Uncapped, "Uncapped"),
                ] {
                    let active = cfg.frame_rate_mode == mode;
                    let btn = if active {
                        primary_button(ui, p, None, label, false)
                    } else {
                        secondary_button(ui, p, None, label)
                    };
                    if btn.on_hover_text(fps_desc).clicked() && !active {
                        cfg.frame_rate_mode = mode;
                        actions.push(ShellAction::ConfigChanged.into());
                    }
                }
            });
        });

        ui.add_space(12.0);
        hairline_h(ui, p);
        ui.add_space(12.0);

        let (ov_title, ov_desc) = match lang {
            Lang::Ru => (
                "Счётчик FPS",
                "Показывать компактный FPS и время кадра в углу окна",
            ),
            Lang::En => (
                "FPS Overlay",
                "Show compact FPS and frame CPU time in the corner",
            ),
        };
        setting_row(ui, p, ov_title, ov_desc, 56.0, |ui| {
            if toggle_switch(ui, p, "sw_show_fps_overlay", &mut cfg.show_fps_overlay) {
                actions.push(ShellAction::ConfigChanged.into());
            }
        });

        ui.add_space(12.0);
        hairline_h(ui, p);
        ui.add_space(12.0);

        setting_row(
            ui,
            p,
            s.settings_show_footer,
            s.settings_show_footer_desc,
            56.0,
            |ui| {
                if toggle_switch(ui, p, "sw_show_footer", &mut cfg.show_editor_footer) {
                    actions.push(ShellAction::ConfigChanged.into());
                }
            },
        );

        ui.add_space(12.0);
        hairline_h(ui, p);
        ui.add_space(12.0);

        setting_row(
            ui,
            p,
            s.settings_show_inspector,
            s.settings_show_inspector_desc,
            56.0,
            |ui| {
                if toggle_switch(ui, p, "sw_show_inspector", &mut cfg.inspector_open) {
                    actions.push(ShellAction::ConfigChanged.into());
                }
            },
        );
    });
}

fn theme_name(lang: Lang, preset: ThemePreset) -> &'static str {
    let s = strings(lang);
    match preset {
        ThemePreset::Graphite => s.theme_graphite,
        ThemePreset::ObsidianOled => s.theme_obsidian,
        ThemePreset::Everforest => s.theme_everforest,
        ThemePreset::WarmEspresso => s.theme_espresso,
        ThemePreset::Chronos => s.theme_chronos,
        ThemePreset::NordicNight => s.theme_nordic_night,
        ThemePreset::MonochromeInk => s.theme_monochrome_ink,
        ThemePreset::Paper => s.theme_paper,
        ThemePreset::EditorialSand => s.theme_sand,
        ThemePreset::NordicMist => s.theme_nordic_mist,
        ThemePreset::SagePaper => s.theme_sage_paper,
        ThemePreset::AthenaMarble => s.theme_athena_marble,
    }
}

fn accent_name(lang: Lang, accent: AccentPreset) -> &'static str {
    let s = strings(lang);
    match accent {
        AccentPreset::SteelBlue => s.accent_steel_blue,
        AccentPreset::Sage => s.accent_sage,
        AccentPreset::Amber => s.accent_amber,
        AccentPreset::Terracotta => s.accent_terracotta,
        AccentPreset::GraphiteMono => s.accent_mono,
        AccentPreset::AntiqueBronze => s.accent_bronze,
        AccentPreset::SlateBlue => s.accent_slate_blue,
        AccentPreset::WarmClay => s.accent_warm_clay,
    }
}

fn bg_preset_name(lang: Lang, preset: BgArtPreset) -> &'static str {
    let s = strings(lang);
    match preset {
        BgArtPreset::None => s.bg_preset_none,
        BgArtPreset::Chronos => s.bg_preset_chronos,
        BgArtPreset::Astrolabe => s.bg_preset_astrolabe,
        BgArtPreset::Alexandria => s.bg_preset_alexandria,
        BgArtPreset::Atlas => s.bg_preset_atlas,
        BgArtPreset::Herbarium => s.bg_preset_herbarium,
        BgArtPreset::Mountains => s.bg_preset_mountains,
        BgArtPreset::Nightsky => s.bg_preset_nightsky,
        BgArtPreset::Custom => s.bg_custom_title,
    }
}

fn bg_preset_tile(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    preset: BgArtPreset,
    selected: bool,
) -> egui::Response {
    let w = ui.available_width().max(84.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 66.0), Sense::click());
    let hovered = ui.rect_contains_pointer(rect);
    let bg = if selected {
        p.bg_elevated
    } else if hovered {
        p.bg_hover
    } else {
        p.bg_input
    };
    let border = if selected {
        Stroke::new(1.5, p.accent)
    } else if hovered {
        Stroke::new(1.0, p.border_strong)
    } else {
        Stroke::new(1.0, p.border_subtle)
    };
    ui.painter().rect(
        rect,
        CornerRadius::same(8),
        bg,
        border,
        egui::StrokeKind::Inside,
    );

    let preview_rect = Rect::from_min_max(
        rect.min + vec2(4.0, 4.0),
        pos2(rect.right() - 4.0, rect.bottom() - 20.0),
    );
    ui.painter()
        .rect_filled(preview_rect, CornerRadius::same(5), p.bg_canvas);
    if preset == BgArtPreset::None {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(preview_rect.center(), vec2(14.0, 14.0)),
            Icon::EyeOff,
            p.text_muted,
        );
    } else if let Some(tex) = get_or_load_preset_thumbnail(ui.ctx(), preset) {
        let tint = if p.is_dark {
            lerp_color(p.text_secondary, p.accent_text, 0.25)
        } else {
            lerp_color(p.text_primary, p.text_muted, 0.35)
        };
        let alpha = if p.is_dark { 0.65 } else { 0.45 };
        ui.painter().with_clip_rect(preview_rect).image(
            tex.id(),
            preview_rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            with_alpha(tint, alpha),
        );
    } else {
        ui.painter()
            .rect_filled(preview_rect, CornerRadius::same(5), p.bg_elevated);
    }

    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 10.0),
        egui::Align2::CENTER_CENTER,
        bg_preset_name(lang, preset),
        font_body(10.5),
        if selected {
            p.text_primary
        } else {
            p.text_secondary
        },
    );

    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn theme_preview_card(
    ui: &mut Ui,
    ui_p: &ThemePalette,
    lang: Lang,
    preset: ThemePreset,
    accent: AccentPreset,
    selected: bool,
) -> egui::Response {
    let tp = ThemePalette::for_preset(preset, accent);
    let card_w = ui.available_width().max(120.0);
    let (slot_rect, resp) = ui.allocate_exact_size(vec2(card_w, 118.0), Sense::click());
    let rest_rect = slot_rect.shrink2(vec2(0.0, 2.0));
    let sel_t = anim_bool_eased(
        ui.ctx(),
        ui.make_persistent_id(("theme_card_sel", preset as u8)),
        selected,
        0.16,
    );
    let hov_t = anim_bool_eased(
        ui.ctx(),
        ui.make_persistent_id(("theme_card", preset as u8)),
        resp.hovered(),
        0.08,
    );
    let rect = rest_rect;

    let outer_bg = lerp_color(
        lerp_color(ui_p.bg_input, ui_p.bg_hover, hov_t),
        ui_p.bg_elevated,
        sel_t,
    );
    let border_col = lerp_color(
        lerp_color(ui_p.border_subtle, ui_p.border_strong, hov_t),
        ui_p.accent,
        sel_t,
    );
    let border_w = 1.0 + 0.8 * sel_t;

    ui.painter()
        .rect_filled(rect, CornerRadius::same(9), outer_bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(9),
        Stroke::new(border_w, border_col),
        egui::StrokeKind::Inside,
    );

    // Miniature Krono UI window preview inside 6px padding
    let preview_rect = Rect::from_min_max(
        pos2(rect.left() + 6.0, rect.top() + 6.0),
        pos2(rect.right() - 6.0, rect.bottom() - 32.0),
    );
    ui.painter()
        .rect_filled(preview_rect, CornerRadius::same(6), tp.bg_canvas);

    let sb_w = (preview_rect.width() * 0.29).max(24.0);
    let sb_rect = Rect::from_min_max(
        preview_rect.min,
        pos2(preview_rect.left() + sb_w, preview_rect.bottom()),
    );
    ui.painter().rect_filled(
        sb_rect,
        CornerRadius {
            nw: 6,
            ne: 0,
            sw: 6,
            se: 0,
        },
        tp.bg_sidebar,
    );
    let div_x = sb_rect.right().round();
    ui.painter().line_segment(
        [
            pos2(div_x, preview_rect.top()),
            pos2(div_x, preview_rect.bottom()),
        ],
        Stroke::new(1.0_f32, tp.border_hairline),
    );

    // Sidebar skeleton rows
    for (row_i, fill) in [tp.text_muted, tp.bg_selected, tp.text_muted]
        .into_iter()
        .enumerate()
    {
        let y = sb_rect.top() + 12.0 + (row_i as f32) * 11.0;
        let row_r = Rect::from_min_size(
            pos2(sb_rect.left() + 6.0, y),
            vec2((sb_w - 12.0).max(8.0), 5.0),
        );
        ui.painter().rect_filled(row_r, CornerRadius::same(2), fill);
    }

    // Canvas skeleton content (title bar, accent pill, 2 lines)
    let cx = sb_rect.right() + 10.0;
    let cw = (preview_rect.right() - 10.0 - cx).max(20.0);
    let title_r = Rect::from_min_size(pos2(cx, preview_rect.top() + 12.0), vec2(cw * 0.56, 6.0));
    ui.painter()
        .rect_filled(title_r, CornerRadius::same(2), tp.text_primary);

    let pill_r = Rect::from_min_size(pos2(cx, preview_rect.top() + 24.0), vec2(cw * 0.30, 8.0));
    ui.painter()
        .rect_filled(pill_r, CornerRadius::same(4), tp.accent_soft);
    ui.painter()
        .circle_filled(pos2(pill_r.left() + 4.5, pill_r.center().y), 2.0, tp.accent);

    let line1_r = Rect::from_min_size(pos2(cx, preview_rect.top() + 40.0), vec2(cw * 0.88, 3.5));
    let line2_r = Rect::from_min_size(pos2(cx, preview_rect.top() + 48.0), vec2(cw * 0.68, 3.5));
    ui.painter()
        .rect_filled(line1_r, CornerRadius::same(2), tp.text_secondary);
    ui.painter()
        .rect_filled(line2_r, CornerRadius::same(2), tp.text_muted);

    ui.painter().rect_stroke(
        preview_rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, tp.border_subtle),
        egui::StrokeKind::Inside,
    );

    // Bottom label & animated check indicator
    let label_y = preview_rect.bottom() + 16.0;
    let label_col = lerp_color(
        ui_p.text_secondary,
        ui_p.text_primary,
        sel_t.max(hov_t * 0.6),
    );
    let g = ui.painter().layout_no_wrap(
        theme_name(lang, preset).to_string(),
        if selected {
            font_medium(12.5)
        } else {
            font_body(12.5)
        },
        label_col,
    );
    ui.painter().galley(
        pos2(rect.left() + 10.0, label_y - g.size().y * 0.5),
        g,
        label_col,
    );

    if sel_t > 0.02 {
        let chk_c = pos2(rect.right() - 16.0, label_y);
        let pop = ease_out_back(sel_t).max(0.0);
        ui.painter()
            .circle_filled(chk_c, 7.5 * pop, with_alpha(ui_p.accent, sel_t));
        draw_icon(
            ui.painter(),
            Rect::from_center_size(chk_c, vec2(10.0 * pop, 10.0 * pop)),
            Icon::Check,
            with_alpha(ui_p.accent_on_fill, sel_t),
        );
    }

    resp.on_hover_cursor(CursorIcon::PointingHand)
}

fn accent_swatch_button(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    accent: AccentPreset,
    selected: bool,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::click());
    let fill = accent_swatch_color(accent, p.is_dark);
    let sel_t = anim_bool_eased(ui.ctx(), resp.id.with("sel"), selected, 0.16);
    let hov_t = anim_bool_eased(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.10);

    let ring_alpha = sel_t.max(hov_t * 0.75);
    if ring_alpha > 0.02 {
        let ring_col = lerp_color(
            with_alpha(p.border_strong, hov_t),
            with_alpha(p.text_primary, sel_t),
            sel_t,
        );
        ui.painter().circle_stroke(
            rect.center(),
            12.0,
            Stroke::new(1.2 + 0.4 * sel_t, ring_col),
        );
    }

    ui.painter()
        .circle_filled(rect.center(), 9.0 + hov_t * 1.1, fill);
    if sel_t > 0.05 {
        let on_sw = if p.is_dark && accent == AccentPreset::GraphiteMono {
            egui::Color32::from_rgb(22, 22, 20)
        } else {
            egui::Color32::WHITE
        };
        let pop = ease_out_back(sel_t).max(0.1);
        draw_icon(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(10.0 * pop, 10.0 * pop)),
            Icon::Check,
            with_alpha(on_sw, sel_t),
        );
    }

    resp.on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(accent_name(lang, accent))
}
