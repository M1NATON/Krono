use super::widgets::{section_intro, setting_row, settings_card};
use super::UpdateUiState;
use crate::config::AppConfig;
use crate::i18n::{strings, Lang};
use crate::sync::updater::CURRENT_APP_VERSION;
use crate::ui::components::{
    hairline_h, icon_button, primary_button, secondary_button, toggle_switch,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{
    font_body, font_bold, font_medium, font_mono, font_semibold, font_serif_bold, ThemePalette,
};
use crate::ui::UiAction;
use eframe::egui::{self, vec2, Align, CornerRadius, Layout, Margin, Sense, Stroke, Ui};

use crate::ui::ShellAction;
use crate::ui::SyncAction;

pub(super) fn render_about_tab(
    ui: &mut Ui,
    p: &ThemePalette,
    cfg: &mut AppConfig,
    update_ui: UpdateUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    let lang = cfg.language;
    let s = strings(lang);
    section_intro(ui, p, s.settings_tab_about, s.settings_about_desc);
    ui.add_space(14.0);
    settings_card(ui, p, |ui| {
        ui.horizontal(|ui| {
            let (ir, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
            draw_icon(ui.painter(), ir, Icon::Sparkles, p.accent);
            ui.label(
                egui::RichText::new(s.update_section_title)
                    .font(font_medium(13.5))
                    .color(p.text_primary),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_enabled_ui(!update_ui.checking && !update_ui.installing, |ui| {
                    let check_lbl = if update_ui.checking {
                        s.update_checking
                    } else {
                        s.update_check_btn
                    };
                    if secondary_button(ui, p, Some(Icon::RotateCcw), check_lbl).clicked() {
                        actions.push(SyncAction::CheckForUpdates.into());
                    }
                });
            });
        });

        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.label(
                egui::RichText::new(format!(
                    "{}: v{}",
                    s.update_current_ver, CURRENT_APP_VERSION
                ))
                .font(font_mono(12.0))
                .color(p.text_secondary),
            );
            if let Some(msg) = update_ui.status_msg {
                ui.label(
                    egui::RichText::new(format!("· {}", msg))
                        .font(font_body(12.0))
                        .color(p.text_muted),
                );
            }
        });

        if let Some(upd) = update_ui.available {
            ui.add_space(10.0);
            egui::Frame::NONE
                .fill(p.accent_soft)
                .stroke(Stroke::new(1.0_f32, p.accent))
                .corner_radius(CornerRadius::same(8))
                .inner_margin(Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                egui::RichText::new(format!(
                                    "{}: {}",
                                    s.update_available_badge, upd.tag_name
                                ))
                                .font(font_semibold(13.0))
                                .color(p.accent),
                            );
                            ui.label(
                                egui::RichText::new(&upd.asset_name)
                                    .font(font_mono(11.5))
                                    .color(p.text_secondary),
                            );
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.add_enabled_ui(!update_ui.installing, |ui| {
                                let inst_lbl = if update_ui.installing {
                                    s.update_installing
                                } else {
                                    s.update_install_btn
                                };
                                if primary_button(ui, p, Some(Icon::Sparkles), inst_lbl, false)
                                    .clicked()
                                {
                                    actions.push(SyncAction::InstallUpdate.into());
                                }
                            });
                        });
                    });
                });
        }

        ui.add_space(12.0);
        hairline_h(ui, p);
        ui.add_space(12.0);

        setting_row(
            ui,
            p,
            s.update_auto_check,
            s.update_auto_check_desc,
            56.0,
            |ui| {
                if toggle_switch(ui, p, "sw_auto_check_updates", &mut cfg.auto_check_updates) {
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
            s.update_prerelease,
            s.update_prerelease_desc,
            56.0,
            |ui| {
                if toggle_switch(
                    ui,
                    p,
                    "sw_include_prerelease_updates",
                    &mut cfg.include_prerelease_updates,
                ) {
                    actions.push(ShellAction::ConfigChanged.into());
                }
            },
        );
    });
}

pub fn render_markdown_cheatsheet_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    cfg: &AppConfig,
    open: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    if !*open {
        return;
    }
    let s = strings(cfg.language);
    let viewport = ctx.viewport_rect();
    let modal = egui::Modal::new(egui::Id::unique("markdown_cheatsheet"))
        .frame(egui::Frame::NONE)
        .show(ctx, |ui| {
            crate::ui::empty_state::glass_frame(
                ui,
                p,
                crate::ui::empty_state::GlassTier::Thick,
                CornerRadius::same(14),
                Margin::same(18),
                1.0,
                |ui| {
                    ui.set_width((viewport.width() - 64.0).clamp(180.0, 680.0));
                    ui.horizontal(|ui| {
                        ui.heading(s.settings_tab_md_help);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::Close, s.tooltip_close, false).clicked() {
                                *open = false;
                            }
                        });
                    });
                    ui.add_space(8.0);
                    egui::ScrollArea::vertical()
                        .max_height((viewport.height() - 128.0).clamp(80.0, 640.0))
                        .show(ui, |ui| render_markdown_cheatsheet_tab(ui, p, cfg, actions));
                },
            );
        });
    if modal.should_close() {
        *open = false;
    }
}

#[test]
fn cheatsheet_closes_on_escape() {
    let ctx = egui::Context::default();
    crate::ui::theme::setup_fonts(&ctx);
    let cfg = AppConfig::default();
    let p = ThemePalette::for_preset(cfg.theme, cfg.accent);
    let mut open = true;
    for escape in [false, true] {
        let mut raw = egui::RawInput::default();
        if escape {
            raw.events.push(egui::Event::Key {
                key: egui::Key::Escape,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: egui::Modifiers::NONE,
            });
        }
        let mut output = ctx.run_ui(raw, |ui| {
            render_markdown_cheatsheet_modal(ui.ctx(), &p, &cfg, &mut open, &mut Vec::new())
        });
        output.textures_delta.clear();
        assert_eq!(open, !escape);
        assert!(!output.shapes.is_empty());
    }
}

pub(super) fn render_markdown_cheatsheet_tab(
    ui: &mut Ui,
    p: &ThemePalette,
    cfg: &AppConfig,
    actions: &mut Vec<UiAction>,
) {
    let lang = cfg.language;
    let s = strings(lang);
    ui.label(s.md_help_desc);
    ui.add_space(10.0);

    egui::Frame::NONE
        .fill(p.accent_soft)
        .stroke(Stroke::new(1.0_f32, p.accent))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                draw_icon(ui.painter(), ir, Icon::Sparkles, p.accent_text);
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.md_help_tip)
                            .font(font_body(12.5))
                            .color(p.accent_text),
                    )
                    .wrap(),
                );
            });
        });

    ui.add_space(14.0);

    let items: &[(&str, &str, &str)] = match lang {
        Lang::Ru => &[
            (
                "Заголовки (H1–H3)",
                "# Заголовок 1\n## Подзаголовок 2\n### Секция 3",
                "heading",
            ),
            (
                "Акценты в тексте",
                "**Жирный**  *Курсив*  ~~Зачёркнутый~~  `код`",
                "inline",
            ),
            (
                "Чек-лист задач",
                "- [ ] Сделать сегодня\n- [x] Уже готово",
                "task",
            ),
            ("Списки", "- Пункт списка\n1. Первый шаг", "list"),
            (
                "Цитата / Выноска",
                "> Важная мысль или напоминание",
                "quote",
            ),
            (
                "Блок кода",
                "```rust\nprintln!(\"Krono\");\n```",
                "codeblock",
            ),
            (
                "Ссылки между заметками",
                "[[Architecture]] и [[roadmap|План]]\n[GitHub](https://github.com)",
                "link",
            ),
            (
                "Таблица",
                "| Колонка 1 | Колонка 2 |\n| --- | --- |\n| Данные | Значение |",
                "table",
            ),
            ("Разделитель", "---", "hr"),
        ],
        Lang::En => &[
            (
                "Headings (H1–H3)",
                "# Heading 1\n## Heading 2\n### Heading 3",
                "heading",
            ),
            (
                "Inline Formatting",
                "**Bold**  *Italic*  ~~Strike~~  `code`",
                "inline",
            ),
            (
                "Task Checklist",
                "- [ ] Open task\n- [x] Completed item",
                "task",
            ),
            ("Lists", "- Bullet point\n1. Numbered step", "list"),
            (
                "Blockquote",
                "> Highlight an insight or key takeaway",
                "quote",
            ),
            (
                "Code Block",
                "```rust\nprintln!(\"Krono\");\n```",
                "codeblock",
            ),
            (
                "Links & Wikilinks",
                "[[Architecture]] and [[roadmap|Plan]]\n[GitHub](https://github.com)",
                "link",
            ),
            (
                "Markdown Table",
                "| Column 1 | Column 2 |\n| --- | --- |\n| Item | Status |",
                "table",
            ),
            ("Horizontal Rule", "---", "hr"),
        ],
    };

    let commands = [(s.md_time, "/time", "time"), (s.md_now, "/now", "now")];
    for &(title, syntax, kind) in items.iter().chain(&commands) {
        settings_card(ui, p, |ui| {
            let narrow = ui.available_width() < 460.0;
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .font(font_medium(13.0))
                        .color(p.text_primary),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, p, Icon::Copy, s.copy_btn, false).clicked() {
                        actions.push(ShellAction::CopyText(syntax.to_string()).into());
                    }
                });
            });
            ui.add_space(8.0);

            if narrow {
                cheat_syntax_box(ui, p, s.md_help_col_syntax, syntax, ui.available_width());
                ui.add_space(8.0);
                cheat_preview_box(
                    ui,
                    p,
                    lang,
                    cfg.heading_serif,
                    s.md_help_col_result,
                    kind,
                    ui.available_width(),
                );
            } else {
                let col_w = ((ui.available_width() - 12.0) * 0.5).max(160.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(col_w);
                        cheat_syntax_box(ui, p, s.md_help_col_syntax, syntax, col_w);
                    });
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.set_width(col_w);
                        cheat_preview_box(
                            ui,
                            p,
                            lang,
                            cfg.heading_serif,
                            s.md_help_col_result,
                            kind,
                            col_w,
                        );
                    });
                });
            }
        });
        ui.add_space(10.0);
    }
}

fn cheat_syntax_box(ui: &mut Ui, p: &ThemePalette, hdr: &str, syntax: &str, width: f32) {
    ui.label(
        egui::RichText::new(hdr)
            .font(font_body(11.0))
            .color(p.text_muted),
    );
    ui.add_space(4.0);
    egui::Frame::NONE
        .fill(p.bg_code)
        .stroke(Stroke::new(1.0_f32, p.border_hairline))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(80.0));
            ui.add(
                egui::Label::new(
                    egui::RichText::new(syntax)
                        .font(font_mono(11.5))
                        .color(p.text_secondary),
                )
                .wrap(),
            );
        });
}

fn cheat_preview_box(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    heading_serif: bool,
    hdr: &str,
    kind: &str,
    width: f32,
) {
    ui.label(
        egui::RichText::new(hdr)
            .font(font_body(11.0))
            .color(p.text_muted),
    );
    ui.add_space(4.0);
    egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0_f32, p.border_hairline))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.set_width((width - 20.0).max(80.0));
            match kind {
                "heading" => {
                    ui.label(
                        egui::RichText::new(if lang == Lang::Ru {
                            "Заголовок 1"
                        } else {
                            "Heading 1"
                        })
                        .font(if heading_serif {
                            font_serif_bold(17.0)
                        } else {
                            font_bold(16.5)
                        })
                        .color(p.text_primary),
                    );
                    ui.label(
                        egui::RichText::new(if lang == Lang::Ru {
                            "Подзаголовок 2"
                        } else {
                            "Heading 2"
                        })
                        .font(font_semibold(14.0))
                        .color(p.text_primary),
                    );
                }
                "inline" => {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        ui.label(
                            egui::RichText::new("Bold")
                                .font(font_bold(12.5))
                                .color(p.text_primary),
                        );
                        ui.label(
                            egui::RichText::new("Italic")
                                .font(font_body(12.5))
                                .italics()
                                .color(p.text_primary),
                        );
                        ui.label(
                            egui::RichText::new("Strike")
                                .font(font_body(12.5))
                                .strikethrough()
                                .color(p.text_muted),
                        );
                        egui::Frame::NONE
                            .fill(p.bg_code)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(5, 1))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new("code")
                                        .font(font_mono(11.5))
                                        .color(p.accent_text),
                                );
                            });
                    });
                }
                "task" => {
                    ui.label(
                        egui::RichText::new(if lang == Lang::Ru {
                            "☐  Сделать сегодня"
                        } else {
                            "☐  Open task"
                        })
                        .font(font_body(12.5))
                        .color(p.text_primary),
                    );
                    ui.label(
                        egui::RichText::new(if lang == Lang::Ru {
                            "☑  Уже готово"
                        } else {
                            "☑  Completed item"
                        })
                        .font(font_body(12.5))
                        .strikethrough()
                        .color(p.text_muted),
                    );
                }
                "list" => {
                    ui.label(
                        egui::RichText::new(if lang == Lang::Ru {
                            "•  Пункт списка\n1.  Первый шаг"
                        } else {
                            "•  Bullet point\n1.  Numbered step"
                        })
                        .font(font_body(12.5))
                        .color(p.text_primary),
                    );
                }
                "quote" => {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(3.0, 20.0), Sense::hover());
                        ui.painter().rect_filled(r, CornerRadius::same(2), p.accent);
                        ui.label(
                            egui::RichText::new(if lang == Lang::Ru {
                                "Важная мысль"
                            } else {
                                "Highlighted note"
                            })
                            .font(font_body(12.5))
                            .italics()
                            .color(p.text_secondary),
                        );
                    });
                }
                "codeblock" => {
                    ui.label(
                        egui::RichText::new("println!(\"Krono\");")
                            .font(font_mono(11.5))
                            .color(p.accent_text),
                    );
                }
                "link" => {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        egui::Frame::NONE
                            .fill(p.accent_soft)
                            .corner_radius(CornerRadius::same(4))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    egui::RichText::new("Architecture")
                                        .font(font_medium(12.0))
                                        .color(p.accent_text),
                                );
                            });
                        ui.label(
                            egui::RichText::new("GitHub ↗")
                                .font(font_body(12.0))
                                .underline()
                                .color(p.accent_text),
                        );
                    });
                }
                "time" | "now" => {
                    ui.monospace(if kind == "time" {
                        "14:35"
                    } else {
                        "2026-06-15 14:35"
                    });
                }
                "table" => {
                    ui.label(
                        egui::RichText::new(if lang == Lang::Ru {
                            "Колонка 1  |  Колонка 2\nДанные      |  Значение"
                        } else {
                            "Column 1   |  Column 2\nItem         |  Status"
                        })
                        .font(font_mono(11.0))
                        .color(p.text_primary),
                    );
                }
                _ => {
                    ui.add_space(6.0);
                    hairline_h(ui, p);
                    ui.add_space(6.0);
                }
            }
        });
}
