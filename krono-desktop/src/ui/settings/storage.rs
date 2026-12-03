use super::widgets::{section_intro, setting_row, settings_card, settings_group_heading};
use super::SettingsCtx;
use crate::i18n::strings;
use crate::storage::vault::AssetAuditEntry;
use crate::ui::components::{
    hairline_h, icon_button, primary_button, secondary_button, segmented_control, styled_text_input,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{font_body, font_medium, font_mono, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Layout, Margin, Rect, Sense, Stroke, Ui,
};

fn ru_plural(n: usize, one: &'static str, few: &'static str, many: &'static str) -> &'static str {
    let n100 = n % 100;
    let n10 = n % 10;
    if (11..=14).contains(&n100) {
        many
    } else if n10 == 1 {
        one
    } else if (2..=4).contains(&n10) {
        few
    } else {
        many
    }
}

pub(super) fn render_storage_tab(
    ui: &mut Ui,
    p: &ThemePalette,
    sctx: &mut SettingsCtx<'_>,
) {
    let cfg = &mut *sctx.cfg;
    let vault_draft = &mut *sctx.vault_draft;
    let counts = sctx.counts;
    let asset_audit = sctx.asset_audit;
    let asset_audit_only_unused = &mut *sctx.asset_audit_only_unused;
    let vault_dir = sctx.vault_dir;
    let image_cache = &mut *sctx.image_cache;
    let actions = &mut *sctx.actions;
    let lang = cfg.language;
    let s = strings(lang);
                    section_intro(ui, p, s.settings_tab_storage, s.settings_storage_desc);
                    ui.add_space(14.0);

                    settings_group_heading(ui, p, s.settings_grp_vault_loc);
                    settings_card(ui, p, |ui| {
                        ui.label(
                            egui::RichText::new(s.settings_vault_dir)
                                .font(font_medium(13.5))
                                .color(p.text_primary),
                        );
                        ui.add_space(2.0);
                        ui.label(
                            egui::RichText::new(s.settings_vault_dir_desc)
                                .font(font_body(12.0))
                                .color(p.text_muted),
                        );
                        ui.add_space(10.0);

                        styled_text_input(ui, p, vault_draft, "", false, f32::INFINITY);
                        ui.add_space(10.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                            if secondary_button(
                                ui,
                                p,
                                Some(Icon::ExternalLink),
                                s.settings_open_folder,
                            )
                            .clicked()
                            {
                                actions.push(UiAction::OpenVaultFolder);
                            }
                            if primary_button(ui, p, None, s.settings_apply_vault, false).clicked()
                            {
                                actions.push(UiAction::ApplyVaultDir(
                                    vault_draft.trim().to_string(),
                                ));
                            }
                        });
                    });

                    ui.add_space(14.0);
                    settings_group_heading(ui, p, s.settings_grp_security);
                    settings_card(ui, p, |ui| {
                        setting_row(
                            ui,
                            p,
                            s.settings_vault_autolock,
                            s.settings_vault_autolock_desc,
                            180.0,
                            |ui| {
                                let (m5, m10, m15) = if matches!(lang, crate::i18n::Lang::Ru) {
                                    ("5 мин", "10 мин", "15 мин")
                                } else {
                                    ("5m", "10m", "15m")
                                };
                                if segmented_control(
                                    ui,
                                    p,
                                    "settings_autolock_seg",
                                    &mut cfg.vault_autolock_minutes,
                                    &[
                                        (5u32, None, m5),
                                        (10u32, None, m10),
                                        (15u32, None, m15),
                                        (0u32, None, s.settings_autolock_off),
                                    ],
                                ) {
                                    actions.push(UiAction::ConfigChanged);
                                }
                            },
                        );
                    });

                    ui.add_space(14.0);
                    settings_group_heading(ui, p, s.settings_grp_maintenance);
                    settings_card(ui, p, |ui| {
                        ui.label(
                            egui::RichText::new(s.settings_index_heading)
                                .font(font_medium(13.5))
                                .color(p.text_primary),
                        );
                        ui.add_space(12.0);

                        let is_ru = matches!(lang, crate::i18n::Lang::Ru);
                        ui.columns(3, |cols| {
                            index_stat_tile(
                                &mut cols[0],
                                p,
                                counts.notes,
                                if is_ru {
                                    ru_plural(counts.notes, "Заметка", "Заметки", "Заметок")
                                } else {
                                    s.stat_notes_count
                                },
                            );
                            index_stat_tile(
                                &mut cols[1],
                                p,
                                counts.boards,
                                if is_ru {
                                    ru_plural(counts.boards, "Доска", "Доски", "Досок")
                                } else {
                                    s.stat_boards_count
                                },
                            );
                            index_stat_tile(
                                &mut cols[2],
                                p,
                                counts.tables,
                                if is_ru {
                                    ru_plural(counts.tables, "Таблица", "Таблицы", "Таблиц")
                                } else {
                                    s.stat_tables_count
                                },
                            );
                        });
                        ui.add_space(8.0);
                        ui.columns(3, |cols| {
                            index_stat_tile(
                                &mut cols[0],
                                p,
                                counts.canvases,
                                if is_ru {
                                    ru_plural(counts.canvases, "Канвас", "Канваса", "Канвасов")
                                } else {
                                    s.stat_canvases_count
                                },
                            );
                            index_stat_tile(
                                &mut cols[1],
                                p,
                                counts.tags,
                                if is_ru {
                                    ru_plural(counts.tags, "Тег", "Тега", "Тегов")
                                } else {
                                    s.stat_tags_count
                                },
                            );
                            index_stat_tile(
                                &mut cols[2],
                                p,
                                counts.links,
                                if is_ru {
                                    ru_plural(counts.links, "Связь", "Связи", "Связей")
                                } else {
                                    s.stat_links_count
                                },
                            );
                        });

                        ui.add_space(14.0);
                        hairline_h(ui, p);
                        ui.add_space(12.0);

                        setting_row(
                            ui,
                            p,
                            s.settings_rebuild_index,
                            s.settings_rebuild_index_desc,
                            180.0,
                            |ui| {
                                if secondary_button(
                                    ui,
                                    p,
                                    Some(Icon::RotateCcw),
                                    s.settings_rebuild_index,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::RebuildIndex);
                                }
                            },
                        );
                    });

                    ui.add_space(16.0);
                    settings_card(ui, p, |ui| {
                        let total_bytes: u64 = asset_audit.iter().map(|a| a.size).sum();
                        let unused_count = asset_audit.iter().filter(|a| a.ref_count == 0).count();

                        ui.horizontal(|ui| {
                            let (ir, _) = ui.allocate_exact_size(vec2(16.0, 18.0), Sense::hover());
                            draw_icon(ui.painter(), ir, Icon::Image, p.accent);
                            ui.label(
                                egui::RichText::new(s.assets_section_title)
                                    .font(font_medium(13.5))
                                    .color(p.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 6.0;
                                if unused_count > 0
                                    && primary_button(
                                        ui,
                                        p,
                                        Some(Icon::Trash),
                                        s.assets_clean_unused_btn,
                                        false,
                                    )
                                    .clicked()
                                {
                                    actions.push(UiAction::DeleteUnusedAssets);
                                }
                                if secondary_button(
                                    ui,
                                    p,
                                    Some(Icon::RotateCcw),
                                    s.assets_refresh_btn,
                                )
                                .clicked()
                                {
                                    actions.push(UiAction::RefreshAssetAudit);
                                }
                            });
                        });

                        ui.add_space(10.0);
                        ui.columns(3, |cols| {
                            index_stat_tile(&mut cols[0], p, asset_audit.len(), s.assets_total_count);
                            asset_size_tile(&mut cols[1], p, total_bytes, s.assets_total_size);
                            index_stat_tile(&mut cols[2], p, unused_count, s.assets_unused_count);
                        });

                        ui.add_space(12.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            if segmented_filter_btn(
                                ui,
                                p,
                                s.assets_filter_all,
                                !*asset_audit_only_unused,
                            )
                            .clicked()
                            {
                                *asset_audit_only_unused = false;
                            }
                            if segmented_filter_btn(
                                ui,
                                p,
                                &format!("{} ({})", s.assets_filter_unused, unused_count),
                                *asset_audit_only_unused,
                            )
                            .clicked()
                            {
                                *asset_audit_only_unused = true;
                            }
                        });

                        ui.add_space(10.0);
                        hairline_h(ui, p);
                        ui.add_space(8.0);

                        let filtered: Vec<&AssetAuditEntry> = asset_audit
                            .iter()
                            .filter(|a| !*asset_audit_only_unused || a.ref_count == 0)
                            .collect();
                        if filtered.is_empty() {
                            ui.label(
                                egui::RichText::new(s.assets_empty)
                                    .font(font_body(12.5))
                                    .color(p.text_muted),
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("settings_assets_scroll")
                                .max_height(260.0)
                                .show(ui, |ui| {
                                    for entry in filtered {
                                        let orphan = entry.ref_count == 0;
                                        egui::Frame::NONE
                                            .fill(p.bg_elevated)
                                            .stroke(Stroke::new(1.0_f32, p.border_hairline))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(8, 6))
                                            .show(ui, |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 8.0;
                                                    let (trect, tresp) = ui.allocate_exact_size(
                                                        vec2(36.0, 36.0),
                                                        Sense::click(),
                                                    );
                                                    ui.painter().rect_filled(
                                                        trect,
                                                        CornerRadius::same(5),
                                                        p.bg_input,
                                                    );
                                                    if let Some((tex_id, _)) =
                                                        image_cache.get_or_load_with_profile(
                                                            ui.ctx(),
                                                            vault_dir,
                                                            &entry.rel_path,
                                                            crate::ui::image_cache::ImageProfile::Thumb,
                                                        )
                                                    {
                                                        ui.painter().image(
                                                            tex_id,
                                                            trect,
                                                            Rect::from_min_max(
                                                                pos2(0.0, 0.0),
                                                                pos2(1.0, 1.0),
                                                            ),
                                                            egui::Color32::WHITE,
                                                        );
                                                    } else {
                                                        draw_icon(
                                                            ui.painter(),
                                                            Rect::from_center_size(
                                                                trect.center(),
                                                                vec2(16.0, 16.0),
                                                            ),
                                                            Icon::Image,
                                                            p.text_muted,
                                                        );
                                                    }
                                                    if tresp
                                                        .on_hover_cursor(CursorIcon::PointingHand)
                                                        .clicked()
                                                    {
                                                        actions.push(UiAction::OpenImageLightbox(
                                                            entry.rel_path.clone(),
                                                        ));
                                                    }

                                                    ui.vertical(|ui| {
                                                        ui.spacing_mut().item_spacing.y = 2.0;
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(&entry.rel_path)
                                                                    .font(font_medium(12.0))
                                                                    .color(p.text_primary),
                                                            )
                                                            .truncate(),
                                                        );
                                                        ui.label(
                                                            egui::RichText::new(format_bytes_short(
                                                                entry.size,
                                                            ))
                                                            .font(font_mono(11.0))
                                                            .color(p.text_muted),
                                                        );
                                                    });

                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            ui.spacing_mut().item_spacing.x = 6.0;
                                                            if icon_button(
                                                                ui,
                                                                p,
                                                                Icon::Trash,
                                                                s.delete_btn,
                                                                false,
                                                            )
                                                            .clicked()
                                                            {
                                                                actions.push(
                                                                    UiAction::DeleteSingleAsset(
                                                                        entry.rel_path.clone(),
                                                                    ),
                                                                );
                                                            }
                                                            let (bg, fg, lbl) = if orphan {
                                                                (
                                                                    p.danger_soft,
                                                                    p.danger,
                                                                    s.assets_unused_badge
                                                                        .to_string(),
                                                                )
                                                            } else {
                                                                (
                                                                    p.success_soft,
                                                                    p.success,
                                                                    format!(
                                                                        "{} {}",
                                                                        entry.ref_count,
                                                                        s.assets_used_badge
                                                                    ),
                                                                )
                                                            };
                                                            let g = ui.painter().layout_no_wrap(
                                                                lbl,
                                                                font_medium(11.0),
                                                                fg,
                                                            );
                                                            let (br, bresp) = ui.allocate_exact_size(
                                                                vec2(g.size().x + 12.0, 20.0),
                                                                Sense::hover(),
                                                            );
                                                            ui.painter().rect_filled(
                                                                br,
                                                                CornerRadius::same(5),
                                                                bg,
                                                            );
                                                            ui.painter().galley(
                                                                pos2(
                                                                    br.left() + 6.0,
                                                                    br.center().y - g.size().y * 0.5,
                                                                ),
                                                                g,
                                                                fg,
                                                            );
                                                            if !entry.referenced_by.is_empty() {
                                                                bresp.on_hover_text(
                                                                    entry.referenced_by.join("\n"),
                                                                );
                                                            }
                                                        },
                                                    );
                                                });
                                            });
                                        ui.add_space(5.0);
                                    }
                                });
                        }
                    });
}

fn stat_tile_str(ui: &mut Ui, p: &ThemePalette, value: &str, label: &str) {
    egui::Frame::NONE
        .fill(p.bg_input)
        .stroke(Stroke::new(1.0_f32, p.border_hairline))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                egui::RichText::new(value)
                    .font(font_mono(20.0))
                    .color(p.text_primary),
            );
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(label)
                    .font(font_body(12.0))
                    .color(p.text_muted),
            );
        });
}

fn index_stat_tile(ui: &mut Ui, p: &ThemePalette, value: usize, label: &str) {
    stat_tile_str(ui, p, &value.to_string(), label);
}

fn asset_size_tile(ui: &mut Ui, p: &ThemePalette, bytes: u64, label: &str) {
    stat_tile_str(ui, p, &format_bytes_short(bytes), label);
}

fn format_bytes_short(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else {
        format!("{:.2} MB", bytes as f64 / (1024.0 * 1024.0))
    }
}

fn segmented_filter_btn(
    ui: &mut Ui,
    p: &ThemePalette,
    label: &str,
    active: bool,
) -> egui::Response {
    let fg = if active { p.accent_text } else { p.text_secondary };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(12.0), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 18.0, 26.0), Sense::click());
    let bg = if active {
        p.accent_soft
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_input
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, if active { p.accent } else { p.border_hairline }), egui::StrokeKind::Inside);
    ui.painter().galley(
        pos2(rect.left() + 9.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
