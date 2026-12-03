use super::widgets::{section_intro, setting_row, settings_card, settings_group_heading};
use super::SettingsCtx;
use crate::config::{CustomSlashSnippet, EditorWidth, SlashTrigger};
use crate::i18n::strings;
use crate::storage::vault::list_custom_templates;
use crate::ui::components::{
    hairline_h, icon_button, keycap_badge, primary_button, segmented_control, styled_text_input,
    toggle_switch,
};
use crate::ui::icons::Icon;
use crate::ui::theme::{font_body, font_medium, font_mono, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{self, vec2, Align, CornerRadius, Layout, Margin, Stroke, Ui};

pub(super) fn render_editor_tab(
    ui: &mut Ui,
    p: &ThemePalette,
    sctx: &mut SettingsCtx<'_>,
) {
    let cfg = &mut *sctx.cfg;
    let snippet_trigger = &mut *sctx.snippet_trigger;
    let snippet_label = &mut *sctx.snippet_label;
    let snippet_content = &mut *sctx.snippet_content;
    let vault_dir = sctx.vault_dir;
    let actions = &mut *sctx.actions;
    let lang = cfg.language;
    let s = strings(lang);
                    section_intro(ui, p, s.settings_tab_editor, s.settings_editor_desc);
                    ui.add_space(14.0);

                    settings_group_heading(ui, p, s.settings_grp_typography);
                    settings_card(ui, p, |ui| {
                        setting_row(
                            ui,
                            p,
                            s.settings_font_size,
                            s.settings_font_size_desc,
                            230.0,
                            |ui| {
                                let mut sz = cfg.editor_font_size.round() as i32;
                                if segmented_control(
                                    ui,
                                    p,
                                    "settings_fontsize_seg",
                                    &mut sz,
                                    &[
                                        (14, None, "14"),
                                        (15, None, "15"),
                                        (16, None, "16"),
                                        (17, None, "17"),
                                        (18, None, "18"),
                                    ],
                                ) {
                                    cfg.editor_font_size = sz as f32;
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
                            s.settings_heading_style,
                            s.settings_heading_style_desc,
                            180.0,
                            |ui| {
                                let mut serif = cfg.heading_serif;
                                if segmented_control(
                                    ui,
                                    p,
                                    "settings_heading_style_seg",
                                    &mut serif,
                                    &[
                                        (true, None, s.heading_serif),
                                        (false, None, s.heading_sans),
                                    ],
                                ) {
                                    cfg.heading_serif = serif;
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
                            s.settings_column_width,
                            s.settings_column_width_desc,
                            250.0,
                            |ui| {
                                let mut width = cfg.editor_width;
                                if segmented_control(
                                    ui,
                                    p,
                                    "settings_width_seg",
                                    &mut width,
                                    &[
                                        (EditorWidth::Compact, None, s.width_compact),
                                        (EditorWidth::Normal, None, s.width_normal),
                                        (EditorWidth::Wide, None, s.width_wide),
                                    ],
                                ) {
                                    cfg.editor_width = width;
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );
                    });

                    ui.add_space(14.0);
                    settings_group_heading(ui, p, s.settings_grp_smart_input);

                    // Markdown Assist toggles & trigger config
                    settings_card(ui, p, |ui| {
                        ui.label(
                            egui::RichText::new(s.md_assist_heading)
                                .font(font_medium(14.0))
                                .color(p.text_primary),
                        );
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(s.md_assist_desc)
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(12.0);
                        hairline_h(ui, p);
                        ui.add_space(12.0);

                        setting_row(
                            ui,
                            p,
                            s.md_slash_menu,
                            s.md_slash_menu_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(ui, p, "sw_md_slash", &mut cfg.md_slash_menu) {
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
                            s.md_wikilink_ac,
                            s.md_wikilink_ac_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_md_wiki",
                                    &mut cfg.md_wikilink_autocomplete,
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
                            s.md_auto_lists,
                            s.md_auto_lists_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(ui, p, "sw_md_lists", &mut cfg.md_auto_lists) {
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
                            s.md_auto_pairs,
                            s.md_auto_pairs_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(ui, p, "sw_md_pairs", &mut cfg.md_auto_pairs) {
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
                            s.editor_spellcheck,
                            s.editor_spellcheck_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(
                                    ui,
                                    p,
                                    "sw_editor_spellcheck",
                                    &mut cfg.editor_spellcheck,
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
                            s.settings_zen_goal,
                            s.settings_zen_goal_desc,
                            210.0,
                            |ui| {
                                ui.horizontal(|ui| {
                                    if ui
                                        .add(
                                            egui::DragValue::new(&mut cfg.zen_daily_word_goal)
                                                .range(0..=20000)
                                                .speed(25.0),
                                        )
                                        .changed()
                                    {
                                        actions.push(UiAction::ConfigChanged);
                                    }
                                    for preset in [300usize, 500, 1000] {
                                        let label = format!("{preset}");
                                        if ui.small_button(&label).clicked() {
                                            cfg.zen_daily_word_goal = preset;
                                            actions.push(UiAction::ConfigChanged);
                                        }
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
                            s.md_show_toolbar,
                            s.md_show_toolbar_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(ui, p, "sw_md_toolbar", &mut cfg.md_show_toolbar) {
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
                            s.md_show_minimap,
                            s.md_show_minimap_desc,
                            56.0,
                            |ui| {
                                if toggle_switch(ui, p, "sw_md_minimap", &mut cfg.md_show_minimap) {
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
                            s.md_slash_trigger,
                            s.md_slash_trigger_desc,
                            120.0,
                            |ui| {
                                let mut trig = cfg.md_slash_trigger;
                                if segmented_control(
                                    ui,
                                    p,
                                    "settings_slash_trig_seg",
                                    &mut trig,
                                    &[
                                        (SlashTrigger::Slash, None, "/"),
                                        (SlashTrigger::Backslash, None, "\\"),
                                    ],
                                ) {
                                    cfg.md_slash_trigger = trig;
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );
                    });

                    ui.add_space(14.0);
                    settings_group_heading(ui, p, s.settings_grp_templates);

                    // Daily Note Template selector (.krono/templates/*.md)
                    settings_card(ui, p, |ui| {
                        ui.label(
                            egui::RichText::new(s.settings_daily_template)
                                .font(font_medium(14.0))
                                .color(p.text_primary),
                        );
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(s.settings_daily_template_desc)
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(8.0);
                        let custom_tpls = list_custom_templates(vault_dir);
                        let current_label = if cfg.daily_template.is_empty() {
                            s.settings_daily_template_builtin.to_string()
                        } else {
                            custom_tpls
                                .iter()
                                .find(|t| t.id == cfg.daily_template)
                                .map(|t| t.name.clone())
                                .unwrap_or_else(|| cfg.daily_template.clone())
                        };
                        egui::ComboBox::from_id_salt("settings_daily_template_combo")
                            .selected_text(current_label)
                            .show_ui(ui, |ui| {
                                if ui
                                    .selectable_label(
                                        cfg.daily_template.is_empty(),
                                        s.settings_daily_template_builtin,
                                    )
                                    .clicked()
                                {
                                    cfg.daily_template.clear();
                                    actions.push(UiAction::ConfigChanged);
                                }
                                for tpl in &custom_tpls {
                                    let active = cfg.daily_template == tpl.id;
                                    if ui.selectable_label(active, &tpl.name).clicked() {
                                        cfg.daily_template = tpl.id.clone();
                                        actions.push(UiAction::ConfigChanged);
                                    }
                                }
                            });
                    });

                    ui.add_space(14.0);

                    // Custom Slash Commands / Snippets editor
                    settings_card(ui, p, |ui| {
                        egui::CollapsingHeader::new(
                            egui::RichText::new(s.md_snippets_heading)
                                .font(font_medium(14.0))
                                .color(p.text_primary),
                        )
                        .default_open(!cfg.custom_slash_snippets.is_empty())
                        .show(ui, |ui| {
                        ui.add_space(2.0);
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(s.md_snippets_desc)
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                            )
                            .wrap(),
                        );
                        ui.add_space(10.0);

                        if cfg.custom_slash_snippets.is_empty() {
                            ui.label(
                                egui::RichText::new(s.md_snippet_empty)
                                    .font(font_body(12.0))
                                    .color(p.text_muted),
                            );
                        } else {
                            let mut remove_idx = None;
                            let trig_ch = cfg.md_slash_trigger.as_char();
                            for (idx, snip) in cfg.custom_slash_snippets.iter().enumerate() {
                                if idx > 0 {
                                    ui.add_space(6.0);
                                    hairline_h(ui, p);
                                    ui.add_space(6.0);
                                }
                                ui.horizontal(|ui| {
                                    keycap_badge(ui, p, &format!("{trig_ch}{}", snip.trigger));
                                    ui.add_space(4.0);
                                    ui.label(
                                        egui::RichText::new(&snip.label)
                                            .font(font_medium(12.5))
                                            .color(p.text_primary),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if icon_button(ui, p, Icon::Trash, s.delete_btn, false)
                                            .clicked()
                                        {
                                            remove_idx = Some(idx);
                                        }
                                    });
                                });
                            }
                            if let Some(i) = remove_idx {
                                cfg.custom_slash_snippets.remove(i);
                                actions.push(UiAction::ConfigChanged);
                            }
                        }

                        ui.add_space(10.0);
                        hairline_h(ui, p);
                        ui.add_space(10.0);

                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                            let half_w = ((ui.available_width() - 12.0) * 0.5).max(120.0);
                            styled_text_input(
                                ui,
                                p,
                                snippet_trigger,
                                s.md_snippet_trigger_hint,
                                false,
                                half_w.min(180.0),
                            );
                            styled_text_input(
                                ui,
                                p,
                                snippet_label,
                                s.md_snippet_label_hint,
                                false,
                                half_w,
                            );
                        });
                        ui.add_space(6.0);
                        egui::Frame::NONE
                            .fill(p.bg_input)
                            .stroke(Stroke::new(1.0_f32, p.border_subtle))
                            .corner_radius(CornerRadius::same(7))
                            .inner_margin(Margin::symmetric(10, 6))
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(snippet_content)
                                        .hint_text(s.md_snippet_content_hint)
                                        .frame(egui::Frame::NONE)
                                        .font(font_mono(12.0))
                                        .desired_rows(3)
                                        .desired_width(f32::INFINITY),
                                );
                            });
                        ui.add_space(8.0);
                        if primary_button(ui, p, Some(Icon::Plus), s.md_snippet_add_btn, false)
                            .clicked()
                        {
                            let trig = snippet_trigger
                                .trim()
                                .trim_start_matches('/')
                                .trim_start_matches('\\')
                                .to_string();
                            let content = snippet_content.clone();
                            if !trig.is_empty() && !content.trim().is_empty() {
                                let label = if snippet_label.trim().is_empty() {
                                    trig.clone()
                                } else {
                                    snippet_label.trim().to_string()
                                };
                                cfg.custom_slash_snippets.push(CustomSlashSnippet {
                                    trigger: trig,
                                    label,
                                    content,
                                });
                                snippet_trigger.clear();
                                snippet_label.clear();
                                snippet_content.clear();
                                actions.push(UiAction::ConfigChanged);
                            }
                        }
                        });
                    });
}
