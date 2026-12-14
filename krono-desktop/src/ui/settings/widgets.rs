use crate::i18n::Strings;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::SettingsTab;
use eframe::egui::{self, Align, CornerRadius, Layout, Margin, Ui};

#[derive(Clone)]
struct Highlight {
    title: &'static str,
    start: f64,
    scrolled: bool,
    card: Option<usize>,
}

fn highlight_id() -> egui::Id {
    egui::Id::unique("settings_highlight")
}

pub(super) fn start_highlight(ui: &Ui, title: &'static str) {
    let start = ui.input(|i| i.time);
    ui.data_mut(|d| {
        d.insert_temp(
            highlight_id(),
            Highlight {
                title,
                start,
                scrolled: false,
                card: None,
            },
        )
    });
}

// Headings outside setting_row are anchored to their containing card.
pub(super) fn begin_tab(ui: &Ui, tab: SettingsTab, lang: crate::i18n::Lang) {
    let s = crate::i18n::strings(lang);
    let id = highlight_id();
    let now = ui.input(|i| i.time);
    ui.data_mut(|d| {
        let Some(mut h) = d.get_temp::<Highlight>(id) else {
            return;
        };
        if now - h.start >= 1.4 {
            d.remove::<Highlight>(id);
            return;
        }
        h.card = match tab {
            SettingsTab::Appearance => [
                s.settings_surface,
                s.settings_themes_heading,
                s.settings_bg_art_enabled,
            ]
            .iter()
            .position(|t| *t == h.title),
            SettingsTab::Editor if h.title == s.md_assist_heading => Some(1),
            SettingsTab::Editor if h.title == s.settings_daily_template => Some(2),
            SettingsTab::General if h.title == s.settings_sb_modules => Some(2),
            SettingsTab::Storage if h.title == s.settings_vault_dir => Some(0),
            SettingsTab::Storage if h.title == s.settings_index_heading => Some(2),
            SettingsTab::GitHub if h.title == s.tmdb_section_title => Some(4),
            SettingsTab::GitHub | SettingsTab::About | SettingsTab::Shortcuts => Some(0),
            _ => None,
        };
        d.insert_temp(id, h);
    });
}

fn highlight(ui: &Ui, p: &ThemePalette, title: Option<&str>, rect: egui::Rect) {
    let id = highlight_id();
    let Some(mut h) = ui.data(|d| d.get_temp::<Highlight>(id)) else {
        return;
    };
    let age = (ui.input(|i| i.time) - h.start) as f32;
    if age >= 1.4 {
        return;
    }
    if let Some(title) = title {
        if title != h.title {
            return;
        }
    } else if let Some(index) = h.card {
        h.card = index.checked_sub(1);
        ui.data_mut(|d| d.insert_temp(id, h.clone()));
        if index != 0 {
            return;
        }
    } else {
        return;
    }
    if !h.scrolled {
        ui.scroll_to_rect(rect, Some(Align::Min));
        h.scrolled = true;
        ui.data_mut(|d| d.insert_temp(id, h));
    }
    ui.painter().rect_stroke(
        rect.expand(2.0),
        8,
        egui::Stroke::new(1.5, p.accent.gamma_multiply(0.75 * (1.0 - age / 1.4))),
        egui::StrokeKind::Inside,
    );
    ui.ctx()
        .request_repaint_after(std::time::Duration::from_millis(32));
}

pub(super) fn section_intro(ui: &mut Ui, p: &ThemePalette, title: &str, desc: &str) {
    ui.label(
        egui::RichText::new(title)
            .font(font_semibold(20.0))
            .color(p.text_primary),
    );
    ui.add_space(3.0);
    ui.label(
        egui::RichText::new(desc)
            .font(font_body(13.0))
            .color(p.text_secondary),
    );
}

pub(super) fn settings_card(ui: &mut Ui, p: &ThemePalette, add_contents: impl FnOnce(&mut Ui)) {
    let pad_x = if ui.available_width() < 400.0 {
        12.0
    } else {
        18.0
    };
    let card = crate::ui::empty_state::glass_frame(
        ui,
        p,
        crate::ui::empty_state::GlassTier::Regular,
        CornerRadius::same(10),
        Margin::symmetric((pad_x as f32).round().clamp(-128.0, 127.0) as i8, 14),
        1.0,
        |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui);
        },
    );
    highlight(ui, p, None, card.response.rect);
}

pub(super) fn setting_row(
    ui: &mut Ui,
    p: &ThemePalette,
    title: &str,
    desc: &str,
    right_reserve: f32,
    add_control: impl FnOnce(&mut Ui),
) {
    let total_w = ui.available_width();
    let id = ui.make_persistent_id(("control_width", title));
    let used = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(right_reserve);
    let reserve = used.max(right_reserve);
    let labels = |ui: &mut Ui| {
        ui.label(
            egui::RichText::new(title)
                .font(font_medium(13.5))
                .color(p.text_primary),
        );
        if !desc.is_empty() {
            ui.add_space(2.0);
            ui.add(
                egui::Label::new(
                    egui::RichText::new(desc)
                        .font(font_body(12.0))
                        .color(p.text_secondary),
                )
                .wrap(),
            );
        }
    };
    let layout = Layout::left_to_right(Align::Center);
    let row = if total_w < reserve + 180.0 {
        ui.vertical(|ui| {
            labels(ui);
            ui.add_space(8.0);
            ui.horizontal_wrapped(add_control);
        })
    } else {
        ui.horizontal(|ui| {
            let right = ui.max_rect().right();
            ui.vertical(|ui| {
                ui.set_width(total_w - reserve - 16.0);
                labels(ui);
            });
            ui.add_space((right - used - ui.next_widget_position().x).max(0.0));
            let control = ui.allocate_ui_with_layout(egui::vec2(used, 30.0), layout, add_control);
            let measured = control.response.rect.width();
            if (measured - used).abs() > 1.0 {
                ui.data_mut(|d| d.insert_temp(id, measured));
                ui.ctx().request_discard("align settings controls");
            }
        })
    };
    highlight(ui, p, Some(title), row.response.rect);
}

pub(super) fn settings_group_heading(ui: &mut Ui, p: &ThemePalette, label: &str) {
    ui.label(
        egui::RichText::new(label)
            .font(font_semibold(10.5))
            .color(p.text_muted),
    );
    ui.add_space(4.0);
}

pub(super) struct SettingsSearchEntry {
    pub(super) title: &'static str,
    pub(super) keywords: &'static str,
    pub(super) tab: SettingsTab,
    pub(super) tab_label: &'static str,
}

pub(super) fn settings_search_catalog(s: &Strings) -> Vec<SettingsSearchEntry> {
    vec![
        SettingsSearchEntry {
            title:s.settings_surface, keywords:"стиль surface liquid glass matte ink paper матовый чернила бумага",tab:SettingsTab::Appearance,tab_label:s.settings_tab_appearance,
        },
        SettingsSearchEntry {title:s.settings_switcher,keywords:"режим вид switcher topbar",tab:SettingsTab::Appearance,tab_label:s.settings_tab_appearance},
        SettingsSearchEntry {title:s.md_show_toolbar,keywords:"всплывающая floating toolbar панель",tab:SettingsTab::Editor,tab_label:s.settings_tab_editor},
        SettingsSearchEntry {title:s.settings_space_folders,keywords:"папки пространства system folders кинотека сценарии",tab:SettingsTab::General,tab_label:s.settings_tab_general},
        SettingsSearchEntry {
            title: s.settings_language,
            keywords: "language интерфейс язык русский english",
            tab: SettingsTab::General,
            tab_label: s.settings_tab_general,
        },
        SettingsSearchEntry {
            title: s.settings_startup_mode,
            keywords: "startup запуск вкладки старт",
            tab: SettingsTab::General,
            tab_label: s.settings_tab_general,
        },
        SettingsSearchEntry {
            title: s.settings_task_notifications,
            keywords: "notifications уведомления задачи",
            tab: SettingsTab::General,
            tab_label: s.settings_tab_general,
        },
        SettingsSearchEntry {
            title: s.settings_sb_modules,
            keywords: "sidebar modules кинотека английский язык модули",
            tab: SettingsTab::General,
            tab_label: s.settings_tab_general,
        },
        SettingsSearchEntry {
            title: s.settings_themes_heading,
            keywords: "theme тема оформление graphite oled everforest chronos paper nordic sage athena monochrome",
            tab: SettingsTab::Appearance,
            tab_label: s.settings_tab_appearance,
        },
        SettingsSearchEntry {
            title: s.settings_bg_art_enabled,
            keywords:
                "background фон гравюра размытие blur chronos sidebar glass стекло liquid apple astrolabe alexandria atlas herbarium mountains nightsky custom",
            tab: SettingsTab::Appearance,
            tab_label: s.settings_tab_appearance,
        },
        SettingsSearchEntry {
            title: s.settings_accent_heading,
            keywords: "accent color акцент цвет",
            tab: SettingsTab::Appearance,
            tab_label: s.settings_tab_appearance,
        },
        SettingsSearchEntry {
            title: s.settings_ui_zoom,
            keywords: "zoom масштаб размер окна",
            tab: SettingsTab::Appearance,
            tab_label: s.settings_tab_appearance,
        },
        SettingsSearchEntry {
            title: s.settings_custom_titlebar,
            keywords: "titlebar заголовок рамка окно",
            tab: SettingsTab::Appearance,
            tab_label: s.settings_tab_appearance,
        },
        SettingsSearchEntry {
            title: s.settings_show_footer,
            keywords: "footer подвал статистика слова",
            tab: SettingsTab::Appearance,
            tab_label: s.settings_tab_appearance,
        },
        SettingsSearchEntry {
            title: s.settings_show_inspector,
            keywords: "inspector инспектор правая панель",
            tab: SettingsTab::Appearance,
            tab_label: s.settings_tab_appearance,
        },
        SettingsSearchEntry {
            title: s.settings_font_size,
            keywords: "font шрифт размер типографика",
            tab: SettingsTab::Editor,
            tab_label: s.settings_tab_editor,
        },
        SettingsSearchEntry {
            title: s.md_assist_heading,
            keywords: "slash викиссылки автосписки автопары орфография zen",
            tab: SettingsTab::Editor,
            tab_label: s.settings_tab_editor,
        },
        SettingsSearchEntry {
            title: s.settings_daily_template,
            keywords: "template шаблон дневник сниппеты snippets",
            tab: SettingsTab::Editor,
            tab_label: s.settings_tab_editor,
        },
        SettingsSearchEntry {
            title: s.settings_tab_shortcuts,
            keywords: "shortcuts hotkeys клавиши хоткеи",
            tab: SettingsTab::Shortcuts,
            tab_label: s.settings_tab_shortcuts,
        },
        SettingsSearchEntry {
            title: s.settings_vault_dir,
            keywords: "vault папка хранилище путь",
            tab: SettingsTab::Storage,
            tab_label: s.settings_tab_storage,
        },
        SettingsSearchEntry {
            title: s.settings_vault_autolock,
            keywords: "autolock security пароль шифрование автоблокировка",
            tab: SettingsTab::Storage,
            tab_label: s.settings_tab_storage,
        },
        SettingsSearchEntry {
            title: s.settings_index_heading,
            keywords: "index fts5 индекс вложения assets",
            tab: SettingsTab::Storage,
            tab_label: s.settings_tab_storage,
        },
        SettingsSearchEntry {
            title: s.settings_tab_github,
            keywords: "github sync token репозиторий токен синк",
            tab: SettingsTab::GitHub,
            tab_label: s.settings_tab_github,
        },
        SettingsSearchEntry {
            title: s.tmdb_section_title,
            keywords: "tmdb кинотека постеры api ключ",
            tab: SettingsTab::GitHub,
            tab_label: s.settings_tab_github,
        },
        SettingsSearchEntry {
            title: s.update_section_title,
            keywords: "update version обновления версия бета",
            tab: SettingsTab::About,
            tab_label: s.settings_tab_about,
        },
        SettingsSearchEntry {
            title: s.settings_tab_md_help,
            keywords: "markdown шпаргалка синтаксис",
            tab: SettingsTab::MarkdownHelp,
            tab_label: s.settings_tab_md_help,
        },
    ]
}

pub(super) fn filter_settings_catalog(entries: &[SettingsSearchEntry], query: &str) -> Vec<usize> {
    let q = query.trim().to_lowercase();
    if q.is_empty() {
        return Vec::new();
    }
    entries
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.title.to_lowercase().contains(&q)
                || e.tab_label.to_lowercase().contains(&q)
                || e.keywords.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::{strings, Lang};

    #[test]
    fn settings_controls_are_ltr_and_fit() {
        use crate::config::AccentPreset;
        use crate::ui::components::{primary_button, secondary_button};
        use crate::ui::icons::Icon;
        for lang in [Lang::Ru, Lang::En] {
            let s = strings(lang);
            let ctx = egui::Context::default();
            crate::ui::theme::setup_fonts(&ctx);
            let cfg = crate::config::AppConfig::default();
            let p = ThemePalette::for_preset(cfg.theme, cfg.accent);
            for width in [760.0, 360.0] {
                for clear in [false, true, true] {
                    let mut rows = Vec::new();
                    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                        rows.clear();
                        ui.set_width(width);
                        let right = ui.max_rect().right();
                        for (title, labels, reserve) in [
                            (
                                s.settings_ui_zoom,
                                vec!["−", "100%", "+", s.settings_ui_zoom_reset],
                                210.0,
                            ),
                            ("FPS", vec!["VSync", "144 Hz", "240 Hz", "Uncapped"], 300.0),
                            (
                                s.settings_bg_art_blur_radius,
                                vec!["slider", "7.0 px"],
                                210.0,
                            ),
                            (s.bg_custom_blur, vec!["slider", "5.0 px"], 210.0),
                            (s.settings_bg_art_opacity, vec!["slider", "50%"], 210.0),
                            (
                                s.settings_zen_goal,
                                vec!["drag", "300", "500", "1000"],
                                210.0,
                            ),
                            (s.settings_accent_heading, vec!["swatch"; 9], 280.0),
                            (
                                s.bg_custom_title,
                                if clear {
                                    vec![s.bg_custom_replace, s.bg_custom_clear]
                                } else {
                                    vec![s.bg_custom_choose]
                                },
                                210.0,
                            ),
                        ] {
                            let mut rects = Vec::new();
                            setting_row(ui, &p, title, s.settings_accent_desc, reserve, |ui| {
                                ui.spacing_mut().item_spacing.x =
                                    if title == "FPS" { 4.0 } else { 6.0 };
                                ui.spacing_mut().slider_width = 140.0;
                                let mut value = 500;
                                for label in labels {
                                    let resp = match label {
                                        "slider" => ui.add(
                                            egui::Slider::new(&mut value, 0..=1000)
                                                .show_value(false),
                                        ),
                                        "drag" => ui.add(egui::DragValue::new(&mut value)),
                                        "swatch" => super::super::appearance::accent_swatch_button(
                                            ui,
                                            &p,
                                            lang,
                                            AccentPreset::ALL[rects.len()],
                                            rects.is_empty(),
                                        ),
                                        "100%" | "50%" | "7.0 px" | "5.0 px" => ui.label(label),
                                        "300" | "500" | "1000" => ui.small_button(label),
                                        "VSync" => primary_button(ui, &p, None, label, false),
                                        _ if title == s.bg_custom_title => secondary_button(
                                            ui,
                                            &p,
                                            Some(if label == s.bg_custom_clear {
                                                Icon::Close
                                            } else {
                                                Icon::Image
                                            }),
                                            label,
                                        ),
                                        _ => secondary_button(ui, &p, None, label),
                                    };
                                    rects.push(resp.rect);
                                }
                            });
                            rows.push((title, rects, right, reserve));
                        }
                    });
                    output.textures_delta.clear();
                    for (title, rects, right, reserve) in rows {
                        assert!(
                            rects.iter().all(|r| r.right() <= right + 1.0),
                            "{title}: {rects:?}"
                        );
                        for pair in rects.windows(2) {
                            let (a, b) = (pair[0], pair[1]);
                            if b.top() >= a.bottom() {
                                assert!(width == 360.0 && b.top() > a.top(), "{title}: {rects:?}");
                            } else {
                                assert!(
                                    b.left() > a.left() && b.left() >= a.right(),
                                    "{title}: {rects:?}"
                                );
                            }
                        }
                        let end = rects.last().unwrap().right();
                        assert!(end <= right + 1.0, "{title}: {end} > {right}");
                        if width > 500.0 {
                            assert!(end >= right - 2.0, "{title}: {end} < {right}");
                            assert!(rects[0].left() >= right - reserve - 1.0);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn settings_search_finds_ru_and_en_entries() {
        for lang in [Lang::Ru, Lang::En] {
            let catalog = settings_search_catalog(strings(lang));
            for query in [
                "liquid glass",
                "стиль",
                "всплывающая",
                "пространства",
                "switcher",
            ] {
                assert!(!filter_settings_catalog(&catalog, query).is_empty());
            }
        }
        let ru = strings(Lang::Ru);
        let cat_ru = settings_search_catalog(ru);
        let hits_ru = filter_settings_catalog(&cat_ru, "шифр");
        assert!(!hits_ru.is_empty());
        assert_eq!(cat_ru[hits_ru[0]].tab, SettingsTab::Storage);

        let en = strings(Lang::En);
        let cat_en = settings_search_catalog(en);
        let hits_en = filter_settings_catalog(&cat_en, "update");
        assert!(!hits_en.is_empty());
        assert_eq!(cat_en[hits_en[0]].tab, SettingsTab::About);
    }
}
