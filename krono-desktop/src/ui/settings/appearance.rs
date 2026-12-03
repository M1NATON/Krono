use super::widgets::{section_intro, setting_row, settings_card, settings_group_heading};
use crate::config::{AccentPreset, AppConfig, BgArtScope, ThemePreset};
use crate::i18n::{strings, Lang};
use crate::ui::components::{
    hairline_h, primary_button, secondary_button, segmented_control, toggle_switch,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, ease_out_back, lerp_color, with_alpha};
use crate::ui::theme::{accent_swatch_color, font_body, font_medium, font_mono, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{self, pos2, vec2, Align, CornerRadius, CursorIcon, Layout, Rect, Sense, Stroke, Ui};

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
                                        actions.push(UiAction::ConfigChanged);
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
                                    vec2(162.0, 26.0),
                                    Layout::left_to_right(Align::Center),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        for acc in AccentPreset::ALL {
                                            if accent_swatch_button(
                                                ui,
                                                p,
                                                lang,
                                                acc,
                                                cfg.accent == acc,
                                            )
                                            .clicked()
                                            {
                                                cfg.accent = acc;
                                                actions.push(UiAction::ConfigChanged);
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
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_glass_ui",
                                    &mut cfg.glass_ui_enabled,
                                ) {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );

                        if cfg.glass_ui_enabled {
                            ui.add_space(12.0);
                            hairline_h(ui, p);
                            ui.add_space(12.0);

                            setting_row(
                                ui,
                                p,
                                s.settings_bg_art_blur_radius,
                                s.settings_bg_art_blur_radius_desc,
                                210.0,
                                |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().slider_width = 140.0;
                                        if ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut cfg.bg_art_blur_radius,
                                                    1.0..=14.0,
                                                )
                                                .step_by(0.5)
                                                .show_value(false),
                                            )
                                            .changed()
                                        {
                                            actions.push(UiAction::ConfigChanged);
                                        }
                                        ui.label(
                                            egui::RichText::new(format!(
                                                "{:.1} px",
                                                cfg.bg_art_blur_radius
                                            ))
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

                        setting_row(
                            ui,
                            p,
                            s.settings_bg_art_enabled,
                            s.settings_bg_art_enabled_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_bg_art_enabled",
                                    &mut cfg.bg_art_enabled,
                                ) {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );

                        if cfg.bg_art_enabled {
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
                                s.settings_bg_art_opacity,
                                s.settings_bg_art_opacity_desc,
                                210.0,
                                |ui| {
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().slider_width = 140.0;
                                        if ui
                                            .add(
                                                egui::Slider::new(
                                                    &mut cfg.bg_art_opacity,
                                                    0.05..=0.60,
                                                )
                                                .step_by(0.01)
                                                .show_value(false),
                                            )
                                            .changed()
                                        {
                                            actions.push(UiAction::ConfigChanged);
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
                                        cfg.ui_zoom = crate::config::AppConfig::clamp_ui_zoom(
                                            cfg.ui_zoom - 0.10,
                                        );
                                        actions.push(UiAction::ConfigChanged);
                                    }
                                    let pct = (cfg.ui_zoom * 100.0).round() as i32;
                                    ui.label(
                                        egui::RichText::new(format!("{pct}%"))
                                            .font(font_mono(12.5))
                                            .color(p.text_primary),
                                    );
                                    if secondary_button(ui, p, None, "+").clicked() {
                                        cfg.ui_zoom = crate::config::AppConfig::clamp_ui_zoom(
                                            cfg.ui_zoom + 0.10,
                                        );
                                        actions.push(UiAction::ConfigChanged);
                                    }
                                    if secondary_button(ui, p, None, s.settings_ui_zoom_reset).clicked() {
                                        cfg.ui_zoom = 1.0;
                                        actions.push(UiAction::ConfigChanged);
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
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_custom_titlebar",
                                    &mut cfg.custom_titlebar,
                                ) {
                                    actions.push(UiAction::ConfigChanged);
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
                                        actions.push(UiAction::ConfigChanged);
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
                            if toggle_switch(
                                ui,
                                p,
                                "sw_show_fps_overlay",
                                &mut cfg.show_fps_overlay,
                            ) {
                                actions.push(UiAction::ConfigChanged);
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
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_show_footer",
                                    &mut cfg.show_editor_footer,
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
                            s.settings_show_inspector,
                            s.settings_show_inspector_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_show_inspector",
                                    &mut cfg.inspector_open,
                                ) {
                                    actions.push(UiAction::ConfigChanged);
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
        ThemePreset::Paper => s.theme_paper,
        ThemePreset::EditorialSand => s.theme_sand,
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
    }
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
        Stroke::new(border_w, border_col), egui::StrokeKind::Inside);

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
        [pos2(div_x, preview_rect.top()), pos2(div_x, preview_rect.bottom())],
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
        Stroke::new(1.0_f32, tp.border_subtle), egui::StrokeKind::Inside);

    // Bottom label & animated check indicator
    let label_y = preview_rect.bottom() + 16.0;
    let label_col = lerp_color(ui_p.text_secondary, ui_p.text_primary, sel_t.max(hov_t * 0.6));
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
    let sel_t = anim_bool_eased(
        ui.ctx(),
        resp.id.with("sel"),
        selected,
        0.16,
    );
    let hov_t = anim_bool_eased(
        ui.ctx(),
        resp.id.with("hov"),
        resp.hovered(),
        0.10,
    );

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
