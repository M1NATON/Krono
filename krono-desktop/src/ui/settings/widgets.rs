use crate::i18n::Strings;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::SettingsTab;
use eframe::egui::{self, Align, CornerRadius, Layout, Margin, Ui};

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
    crate::ui::empty_state::glass_frame(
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
    if total_w < right_reserve + 180.0 {
        ui.vertical(|ui| {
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
                            .color(p.text_muted),
                    )
                    .wrap(),
                );
            }
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                add_control(ui);
            });
        });
        return;
    }

    let left_w = (total_w - right_reserve - 16.0).max(120.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(left_w);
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
                            .color(p.text_muted),
                    )
                    .wrap(),
                );
            }
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            add_control(ui);
        });
    });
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
            title: s.settings_auto_save,
            keywords: "autosave автосохранение сохранение",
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
    fn settings_search_finds_ru_and_en_entries() {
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
