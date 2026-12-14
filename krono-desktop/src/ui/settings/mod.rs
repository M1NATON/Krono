use crate::config::AppConfig;
use crate::i18n::strings;
use crate::storage::vault::{AssetAuditEntry, CustomTemplateInfo};
use crate::sync::updater::{AvailableUpdate, CURRENT_APP_VERSION};
use crate::ui::components::{
    hairline_h, icon_button, paint_badge_dot, segmented_control, styled_text_input,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::motion::{anim_bool_eased, anim_value_smooth, lerp_color, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::{SettingsTab, UiAction, VaultCounts};
use eframe::egui::{self, pos2, vec2, CornerRadius, CursorIcon, Rect, Sense, Ui};
use std::path::Path;

use widgets::filter_settings_catalog;
use widgets::settings_search_catalog;

mod appearance;
mod editor;
mod general;
mod github;
mod help;
pub use help::render_markdown_cheatsheet_modal;

fn search_jump(
    ui: &Ui,
    entry: &widgets::SettingsSearchEntry,
    tab: &mut SettingsTab,
    actions: &mut Vec<UiAction>,
) {
    if entry.tab == SettingsTab::MarkdownHelp {
        actions.push(crate::ui::ShellAction::OpenMarkdownHelp.into());
    } else {
        *tab = entry.tab;
        widgets::start_highlight(ui, entry.title);
    }
}
mod shortcuts;
mod storage;
mod widgets;

pub(super) struct SettingsCtx<'a> {
    pub(super) cfg: &'a mut AppConfig,
    pub(super) vault_draft: &'a mut String,
    pub(super) has_saved_token: bool,
    pub(super) token_replace_mode: &'a mut bool,
    pub(super) token_draft: &'a mut String,
    pub(super) has_saved_tmdb_token: bool,
    pub(super) tmdb_token_replace_mode: &'a mut bool,
    pub(super) tmdb_token_draft: &'a mut String,
    pub(super) test_feedback: &'a Option<(bool, String)>,
    pub(super) last_sync_info: Option<&'a str>,
    pub(super) sync_busy: bool,
    pub(super) counts: VaultCounts,
    pub(super) snippet_trigger: &'a mut String,
    pub(super) snippet_label: &'a mut String,
    pub(super) snippet_content: &'a mut String,
    pub(super) asset_audit: &'a [AssetAuditEntry],
    pub(super) asset_audit_only_unused: &'a mut bool,
    pub(super) vault_dir: &'a Path,
    pub(super) custom_templates: &'a [CustomTemplateInfo],
    pub(super) image_cache: &'a mut ImageTextureCache,
    pub(super) recording_shortcut: &'a mut Option<crate::keybindings::ShortcutAction>,
    pub(super) update_ui: UpdateUiState<'a>,
    pub(super) actions: &'a mut Vec<UiAction>,
}

#[derive(Clone, Copy)]
pub struct UpdateUiState<'a> {
    pub checking: bool,
    pub installing: bool,
    pub available: Option<&'a AvailableUpdate>,
    pub status_msg: Option<&'a str>,
}

#[allow(clippy::too_many_arguments)]
pub fn render_settings_view(
    ui: &mut Ui,
    p: &ThemePalette,
    cfg: &mut AppConfig,
    tab: &mut SettingsTab,
    tab_anim_t: f32,
    vault_draft: &mut String,
    has_saved_token: bool,
    token_replace_mode: &mut bool,
    token_draft: &mut String,
    has_saved_tmdb_token: bool,
    tmdb_token_replace_mode: &mut bool,
    tmdb_token_draft: &mut String,
    test_feedback: &Option<(bool, String)>,
    last_sync_info: Option<&str>,
    sync_busy: bool,
    counts: VaultCounts,
    snippet_trigger: &mut String,
    snippet_label: &mut String,
    snippet_content: &mut String,
    asset_audit: &[AssetAuditEntry],
    asset_audit_only_unused: &mut bool,
    vault_dir: &Path,
    custom_templates: &[CustomTemplateInfo],
    image_cache: &mut ImageTextureCache,
    recording_shortcut: &mut Option<crate::keybindings::ShortcutAction>,
    update_ui: UpdateUiState<'_>,
) -> Vec<UiAction> {
    let lang = cfg.language;
    let s = strings(lang);
    let mut actions = Vec::new();
    if *tab != SettingsTab::Shortcuts {
        *recording_shortcut = None;
    }

    let avail = ui.available_width();
    let max_w = 880.0_f32.min((avail - 8.0).max(260.0));
    let side_pad = ((avail - max_w) * 0.5).max(4.0);
    let compact_tabs = max_w < 640.0;

    ui.horizontal_top(|ui| {
        ui.add_space(side_pad);
        ui.vertical(|ui| {
            ui.set_width(max_w);
            ui.add_space(6.0);

            if compact_tabs {
                let search_id = egui::Id::unique("settings_search_query");
                let mut search_q = ui
                    .ctx()
                    .data(|d| d.get_temp::<String>(search_id))
                    .unwrap_or_default();
                let row_w = ui.available_width().max(200.0);
                ui.horizontal(|ui| {
                    let inp_w = if search_q.trim().is_empty() {
                        row_w
                    } else {
                        (row_w - 28.0).max(140.0)
                    };
                    styled_text_input(ui, p, &mut search_q, s.settings_search_hint, false, inp_w);
                    if !search_q.trim().is_empty()
                        && icon_button(ui, p, Icon::Close, s.col_clear_filters, false).clicked()
                    {
                        search_q.clear();
                    }
                });
                ui.add_space(6.0);
                if !search_q.trim().is_empty() {
                    let catalog = settings_search_catalog(s);
                    let matches = filter_settings_catalog(&catalog, &search_q);
                    if matches.is_empty() {
                        ui.label(
                            egui::RichText::new(s.settings_search_empty)
                                .font(font_body(12.0))
                                .color(p.text_muted),
                        );
                    } else {
                        for idx in matches.into_iter().take(8) {
                            let entry = &catalog[idx];
                            let (rect, resp) =
                                ui.allocate_exact_size(vec2(row_w, 38.0), Sense::click());
                            if resp.hovered() {
                                ui.painter()
                                    .rect_filled(rect, CornerRadius::same(7), p.bg_hover);
                            }
                            let tg = ui.painter().layout_no_wrap(
                                entry.title.to_string(),
                                font_medium(12.5),
                                p.text_primary,
                            );
                            let sg = ui.painter().layout_no_wrap(
                                entry.tab_label.to_string(),
                                font_body(10.5),
                                p.text_muted,
                            );
                            ui.painter().galley(
                                pos2(rect.left() + 10.0, rect.top() + 4.0),
                                tg,
                                p.text_primary,
                            );
                            ui.painter().galley(
                                pos2(rect.left() + 10.0, rect.top() + 20.0),
                                sg,
                                p.text_muted,
                            );
                            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                search_jump(ui, entry, tab, &mut actions);
                                search_q.clear();
                            }
                        }
                    }
                    ui.add_space(6.0);
                }
                ui.ctx().data_mut(|d| d.insert_temp(search_id, search_q));

                let nav_items = [
                    (
                        SettingsTab::Appearance,
                        Some(Icon::Palette),
                        s.settings_tab_appearance,
                    ),
                    (SettingsTab::Editor, Some(Icon::Type), s.settings_tab_editor),
                    (
                        SettingsTab::General,
                        Some(Icon::Settings),
                        s.settings_tab_general,
                    ),
                    (
                        SettingsTab::Shortcuts,
                        Some(Icon::Keyboard),
                        s.settings_tab_shortcuts,
                    ),
                    (
                        SettingsTab::Storage,
                        Some(Icon::HardDrive),
                        s.settings_tab_storage,
                    ),
                    (
                        SettingsTab::GitHub,
                        Some(Icon::GitHub),
                        s.settings_tab_github,
                    ),
                ];
                egui::ScrollArea::horizontal()
                    .id_salt("settings_top_tabs")
                    .show(ui, |ui| {
                        segmented_control(ui, p, "settings_top_tabs_seg", tab, &nav_items);
                    });
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .small_button(format!("? {}", s.settings_tab_md_help))
                        .clicked()
                    {
                        actions.push(crate::ui::ShellAction::OpenMarkdownHelp.into());
                    }
                    if ui
                        .small_button(format!("Krono v{CURRENT_APP_VERSION}"))
                        .clicked()
                    {
                        *tab = SettingsTab::About;
                    }
                });
                ui.add_space(16.0);
                let mut sctx = SettingsCtx {
                    cfg,
                    vault_draft,
                    has_saved_token,
                    token_replace_mode,
                    token_draft,
                    has_saved_tmdb_token,
                    tmdb_token_replace_mode,
                    tmdb_token_draft,
                    test_feedback,
                    last_sync_info,
                    sync_busy,
                    counts,
                    snippet_trigger,
                    snippet_label,
                    snippet_content,
                    asset_audit,
                    asset_audit_only_unused,
                    vault_dir,
                    custom_templates,
                    image_cache,
                    recording_shortcut,
                    update_ui,
                    actions: &mut actions,
                };
                render_tab_scroll(ui, p, *tab, tab_anim_t, &mut sctx);
            } else {
                let nav_w = 210.0;
                let content_w = (max_w - nav_w - 28.0).max(320.0);

                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(nav_w);
                        ui.spacing_mut().item_spacing.y = 3.0;

                        let search_id = egui::Id::unique("settings_search_query");
                        let mut search_q = ui
                            .ctx()
                            .data(|d| d.get_temp::<String>(search_id))
                            .unwrap_or_default();
                        ui.horizontal(|ui| {
                            let inp_w = if search_q.trim().is_empty() {
                                nav_w
                            } else {
                                (nav_w - 28.0).max(120.0)
                            };
                            styled_text_input(
                                ui,
                                p,
                                &mut search_q,
                                s.settings_search_hint,
                                false,
                                inp_w,
                            );
                            if !search_q.trim().is_empty()
                                && icon_button(ui, p, Icon::Close, s.col_clear_filters, false)
                                    .clicked()
                            {
                                search_q.clear();
                            }
                        });
                        ui.add_space(8.0);

                        if !search_q.trim().is_empty() {
                            let catalog = settings_search_catalog(s);
                            let matches = filter_settings_catalog(&catalog, &search_q);
                            if matches.is_empty() {
                                ui.label(
                                    egui::RichText::new(s.settings_search_empty)
                                        .font(font_body(12.0))
                                        .color(p.text_muted),
                                );
                            } else {
                                for idx in matches.into_iter().take(12) {
                                    let entry = &catalog[idx];
                                    let (rect, resp) =
                                        ui.allocate_exact_size(vec2(nav_w, 40.0), Sense::click());
                                    if resp.hovered() {
                                        ui.painter().rect_filled(
                                            rect,
                                            CornerRadius::same(7),
                                            p.bg_hover,
                                        );
                                    }
                                    let tg = ui.painter().layout_no_wrap(
                                        entry.title.to_string(),
                                        font_medium(12.5),
                                        p.text_primary,
                                    );
                                    let sg = ui.painter().layout_no_wrap(
                                        entry.tab_label.to_string(),
                                        font_body(10.5),
                                        p.text_muted,
                                    );
                                    ui.painter().galley(
                                        pos2(rect.left() + 10.0, rect.top() + 5.0),
                                        tg,
                                        p.text_primary,
                                    );
                                    ui.painter().galley(
                                        pos2(rect.left() + 10.0, rect.top() + 21.0),
                                        sg,
                                        p.text_muted,
                                    );
                                    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                        search_jump(ui, entry, tab, &mut actions);
                                        search_q.clear();
                                    }
                                }
                            }
                        } else {
                            enum NavRow {
                                Header(&'static str),
                                Divider,
                                Item(SettingsTab, Icon, &'static str),
                            }
                            let nav_rows = [
                                NavRow::Header(s.settings_nav_group_app),
                                NavRow::Item(
                                    SettingsTab::Appearance,
                                    Icon::Palette,
                                    s.settings_tab_appearance,
                                ),
                                NavRow::Item(
                                    SettingsTab::Editor,
                                    Icon::Type,
                                    s.settings_tab_editor,
                                ),
                                NavRow::Item(
                                    SettingsTab::General,
                                    Icon::Settings,
                                    s.settings_tab_general,
                                ),
                                NavRow::Item(
                                    SettingsTab::Shortcuts,
                                    Icon::Keyboard,
                                    s.settings_tab_shortcuts,
                                ),
                                NavRow::Header(s.settings_nav_group_data),
                                NavRow::Item(
                                    SettingsTab::Storage,
                                    Icon::HardDrive,
                                    s.settings_tab_storage,
                                ),
                                NavRow::Item(
                                    SettingsTab::GitHub,
                                    Icon::GitHub,
                                    s.settings_tab_github,
                                ),
                                NavRow::Divider,
                                NavRow::Item(
                                    SettingsTab::MarkdownHelp,
                                    Icon::CircleHelp,
                                    s.settings_tab_md_help,
                                ),
                                NavRow::Item(SettingsTab::About, Icon::Sync, "Krono"),
                            ];

                            struct NavSlot {
                                tab: SettingsTab,
                                icon: Icon,
                                label: &'static str,
                                rect: Rect,
                                resp: egui::Response,
                                active: bool,
                            }

                            let mut slots = Vec::new();
                            let mut active_rect: Option<Rect> = None;
                            for (row_i, row) in nav_rows.into_iter().enumerate() {
                                match row {
                                    NavRow::Divider => {
                                        ui.add_space(6.0);
                                        hairline_h(ui, p);
                                        ui.add_space(4.0);
                                    }
                                    NavRow::Header(title) => {
                                        if row_i > 0 {
                                            ui.add_space(8.0);
                                        }
                                        let (hrect, _) = ui
                                            .allocate_exact_size(vec2(nav_w, 18.0), Sense::hover());
                                        let hg = ui.painter().layout_no_wrap(
                                            title.to_string(),
                                            font_semibold(10.0),
                                            p.text_muted,
                                        );
                                        ui.painter().galley(
                                            pos2(
                                                hrect.left() + 10.0,
                                                hrect.center().y - hg.size().y * 0.5,
                                            ),
                                            hg,
                                            p.text_muted,
                                        );
                                    }
                                    NavRow::Item(t_val, icon, label) => {
                                        let (rect, resp) = ui
                                            .allocate_exact_size(vec2(nav_w, 33.0), Sense::click());
                                        let active = *tab == t_val;
                                        if active {
                                            active_rect = Some(rect);
                                        }
                                        slots.push(NavSlot {
                                            tab: t_val,
                                            icon,
                                            label,
                                            rect,
                                            resp,
                                            active,
                                        });
                                    }
                                }
                            }

                            if let Some(target) = active_rect {
                                let pill_y = anim_value_smooth(
                                    ui.ctx(),
                                    egui::Id::unique("settings_nav_pill_y"),
                                    target.top(),
                                    0.16,
                                );
                                let pill_r =
                                    Rect::from_min_size(pos2(target.left(), pill_y), target.size());
                                ui.painter().rect_filled(
                                    pill_r,
                                    CornerRadius::same(7),
                                    p.bg_selected,
                                );
                                let bar_r = Rect::from_center_size(
                                    pos2(pill_r.left() + 3.0, pill_r.center().y),
                                    vec2(2.5, 16.0),
                                );
                                ui.painter()
                                    .rect_filled(bar_r, CornerRadius::same(2), p.accent);
                            }

                            for slot in slots {
                                let hov_t = anim_bool_eased(
                                    ui.ctx(),
                                    ui.make_persistent_id(("settings_nav", slot.label)),
                                    slot.resp.hovered(),
                                    0.07,
                                );
                                if !slot.active && hov_t > 0.01 {
                                    ui.painter().rect_filled(
                                        slot.rect,
                                        CornerRadius::same(7),
                                        with_alpha(p.bg_hover, hov_t * 0.85),
                                    );
                                }
                                let icon_col = if slot.active {
                                    p.accent_text
                                } else {
                                    lerp_color(p.text_muted, p.text_secondary, hov_t)
                                };
                                let text_col = if slot.active {
                                    p.text_primary
                                } else {
                                    lerp_color(p.text_secondary, p.text_primary, hov_t)
                                };
                                let ir = Rect::from_center_size(
                                    pos2(slot.rect.left() + 17.0, slot.rect.center().y),
                                    vec2(15.0, 15.0),
                                );
                                draw_icon(ui.painter(), ir, slot.icon, icon_col);
                                let g = ui.painter().layout_no_wrap(
                                    slot.label.to_string(),
                                    if slot.active {
                                        font_medium(13.0)
                                    } else {
                                        font_body(13.0)
                                    },
                                    text_col,
                                );
                                ui.painter().galley(
                                    pos2(
                                        slot.rect.left() + 34.0,
                                        slot.rect.center().y - g.size().y * 0.5,
                                    ),
                                    g,
                                    text_col,
                                );
                                if slot.tab == SettingsTab::About {
                                    let ver_txt = format!("v{CURRENT_APP_VERSION}");
                                    let vg = ui.painter().layout_no_wrap(
                                        ver_txt,
                                        font_mono(10.5),
                                        p.text_muted,
                                    );
                                    let right_pad = if update_ui.available.is_some() {
                                        18.0
                                    } else {
                                        8.0
                                    };
                                    ui.painter().galley(
                                        pos2(
                                            slot.rect.right() - right_pad - vg.size().x,
                                            slot.rect.center().y - vg.size().y * 0.5,
                                        ),
                                        vg,
                                        p.text_muted,
                                    );
                                    if update_ui.available.is_some() {
                                        paint_badge_dot(
                                            ui.painter(),
                                            pos2(slot.rect.right() - 10.0, slot.rect.center().y),
                                            p.accent,
                                        );
                                    }
                                }
                                if slot
                                    .resp
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                {
                                    if slot.tab == SettingsTab::MarkdownHelp {
                                        actions
                                            .push(crate::ui::ShellAction::OpenMarkdownHelp.into());
                                    } else {
                                        *tab = slot.tab;
                                    }
                                }
                            }
                        }

                        ui.ctx().data_mut(|d| d.insert_temp(search_id, search_q));
                    });

                    ui.add_space(28.0);

                    ui.vertical(|ui| {
                        ui.set_width(content_w);
                        let mut sctx = SettingsCtx {
                            cfg,
                            vault_draft,
                            has_saved_token,
                            token_replace_mode,
                            token_draft,
                            has_saved_tmdb_token,
                            tmdb_token_replace_mode,
                            tmdb_token_draft,
                            test_feedback,
                            last_sync_info,
                            sync_busy,
                            counts,
                            snippet_trigger,
                            snippet_label,
                            snippet_content,
                            asset_audit,
                            asset_audit_only_unused,
                            vault_dir,
                            custom_templates,
                            image_cache,
                            recording_shortcut,
                            update_ui,
                            actions: &mut actions,
                        };
                        render_tab_scroll(ui, p, *tab, tab_anim_t, &mut sctx);
                    });
                });
            }
        });
    });

    actions
}

fn render_tab_scroll(
    ui: &mut Ui,
    p: &ThemePalette,
    tab: SettingsTab,
    tab_anim_t: f32,
    sctx: &mut SettingsCtx<'_>,
) {
    egui::ScrollArea::vertical()
        .id_salt(("settings_scroll", tab as u8))
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let content_w = ui.available_width();
            ui.set_width(content_w);
            if tab_anim_t < 0.99 {
                ui.add_space((1.0 - tab_anim_t) * 7.0);
            }

            widgets::begin_tab(ui, tab, sctx.cfg.language);
            match tab {
                SettingsTab::General => general::render_general_tab(ui, p, sctx.cfg, sctx.actions),
                SettingsTab::Appearance => {
                    appearance::render_appearance_tab(ui, p, sctx.cfg, sctx.actions)
                }
                SettingsTab::Editor => editor::render_editor_tab(ui, p, sctx),
                SettingsTab::MarkdownHelp => {
                    help::render_markdown_cheatsheet_tab(ui, p, sctx.cfg, sctx.actions)
                }
                SettingsTab::Storage => storage::render_storage_tab(ui, p, sctx),
                SettingsTab::About => {
                    help::render_about_tab(ui, p, sctx.cfg, sctx.update_ui, sctx.actions)
                }
                SettingsTab::GitHub => github::render_github_tab(ui, p, sctx),
                SettingsTab::Shortcuts => shortcuts::render_shortcuts_tab(
                    ui,
                    p,
                    sctx.cfg,
                    sctx.recording_shortcut,
                    sctx.actions,
                ),
            }

            ui.add_space(56.0);
        });
}
