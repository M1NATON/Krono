use super::tmdb_rows::render_tmdb_result_row;
use super::{is_media_duplicate, TmdbRecsMode};
use crate::i18n::{strings, Lang};
use crate::storage::cover_cache::CoverCache;
use crate::sync::tmdb::{TmdbMediaKind, TMDB_GENRES};
use crate::ui::collection_view::CollectionEditorState;
use crate::ui::components::{focus_on_modal_open, primary_button, segmented_control};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::{CollectionAction, SettingsTab, ShellAction, UiAction};
use eframe::egui;
use eframe::egui::{
    vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Layout, Margin, Rect, Sense, Stroke, Ui,
};
use krono_core::collection::FieldValue;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_tmdb_recs_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CollectionEditorState,
    cover_cache: &mut CoverCache,
    has_tmdb_token: bool,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let screen = ctx.viewport_rect();
    let max_alpha = if p.is_dark { 135_u8 } else { 75_u8 };
    let mut close = false;

    egui::Area::new(egui::Id::unique("tmdb_recs_bg"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let r = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, max_alpha),
            );
            if r.clicked() {
                close = true;
            }
        });

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }

    egui::Area::new(egui::Id::unique("tmdb_recs_win"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 36.0))
        .show(ctx, |ui| {
            let modal_w = 640.0_f32.min((screen.width() - 32.0).max(300.0));
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(18))
                .show(ui, |ui| {
                    ui.set_width(modal_w);
                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(s.tmdb_recs_title)
                                .font(font_semibold(16.0))
                                .color(p.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::ui::components::icon_button(
                                ui,
                                p,
                                Icon::Close,
                                s.tooltip_close,
                                false,
                            )
                            .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(10.0);

                    if !has_tmdb_token {
                        render_no_tmdb_key_banner(ui, p, s, &mut close, actions);
                        return;
                    }

                    // Mode switcher: Favorites (8+) / Similar to / By genres
                    let mut mode = state.tmdb_ui.recs_mode;
                    if segmented_control(
                        ui,
                        p,
                        "tmdb_recs_mode_seg",
                        &mut mode,
                        &[
                            (
                                TmdbRecsMode::Favorites8Plus,
                                Some(Icon::Star),
                                s.tmdb_recs_mode_favs,
                            ),
                            (
                                TmdbRecsMode::SimilarTo,
                                Some(Icon::Sparkles),
                                s.tmdb_recs_mode_similar,
                            ),
                            (
                                TmdbRecsMode::ByGenres,
                                Some(Icon::Filter),
                                s.tmdb_recs_mode_genres,
                            ),
                        ],
                    ) {
                        state.tmdb_ui.recs_mode = mode;
                        state.tmdb_ui.recs_error = None;
                        if mode == TmdbRecsMode::Favorites8Plus {
                            actions.push(CollectionAction::RequestTmdbRecommendations.into());
                        }
                    }
                    ui.add_space(10.0);

                    match state.tmdb_ui.recs_mode {
                        TmdbRecsMode::Favorites8Plus => {}
                        TmdbRecsMode::SimilarTo => {
                            let tmdb_records: Vec<(String, String, TmdbMediaKind, String)> = state
                                .doc
                                .records
                                .iter()
                                .filter_map(|r| {
                                    let tid = r
                                        .values
                                        .get("tmdb_id")
                                        .map(FieldValue::as_text)
                                        .map(|t| t.trim().to_string())
                                        .filter(|t| !t.is_empty())?;
                                    let kind = r
                                        .values
                                        .get("media_type")
                                        .map(FieldValue::as_text)
                                        .and_then(|s| TmdbMediaKind::from_select_opt(&s))
                                        .unwrap_or(TmdbMediaKind::Movie);
                                    Some((r.id.clone(), r.title.clone(), kind, tid))
                                })
                                .collect();
                            if tmdb_records.is_empty() {
                                ui.label(
                                    egui::RichText::new(s.tmdb_recs_no_titles)
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                );
                            } else {
                                let selected_label = state
                                    .tmdb_ui
                                    .recs_similar_record_id
                                    .as_deref()
                                    .and_then(|sid| tmdb_records.iter().find(|(id, ..)| id == sid))
                                    .map(|(_, title, ..)| title.as_str())
                                    .unwrap_or(s.tmdb_recs_pick_title);
                                let mut picked: Option<(String, TmdbMediaKind, String)> = None;
                                egui::ComboBox::from_id_salt("tmdb_similar_picker")
                                    .width((modal_w - 40.0).max(200.0))
                                    .selected_text(selected_label)
                                    .show_ui(ui, |ui| {
                                        for (rid, title, kind, tid) in &tmdb_records {
                                            let is_sel =
                                                state.tmdb_ui.recs_similar_record_id.as_deref()
                                                    == Some(rid.as_str());
                                            if ui.selectable_label(is_sel, title).clicked() {
                                                picked = Some((rid.clone(), *kind, tid.clone()));
                                            }
                                        }
                                    });
                                if let Some((rid, kind, tid)) = picked {
                                    state.tmdb_ui.recs_similar_record_id = Some(rid);
                                    actions.push(
                                        CollectionAction::RequestTmdbSimilar { kind, tmdb_id: tid }
                                            .into(),
                                    );
                                }
                            }
                            ui.add_space(8.0);
                        }
                        TmdbRecsMode::ByGenres => {
                            ui.horizontal(|ui| {
                                segmented_control(
                                    ui,
                                    p,
                                    "tmdb_genre_kind_seg",
                                    &mut state.tmdb_ui.recs_genre_kind,
                                    &[
                                        (TmdbMediaKind::Movie, None, s.tmdb_kind_movie),
                                        (TmdbMediaKind::Tv, None, s.tmdb_kind_tv),
                                    ],
                                );
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if primary_button(
                                        ui,
                                        p,
                                        Some(Icon::Sparkles),
                                        s.tmdb_recs_find_btn,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        actions.push(
                                            CollectionAction::RequestTmdbByGenres {
                                                kind: state.tmdb_ui.recs_genre_kind,
                                                genre_keys: state
                                                    .tmdb_ui
                                                    .recs_selected_genres
                                                    .clone(),
                                            }
                                            .into(),
                                        );
                                    }
                                });
                            });
                            ui.add_space(6.0);
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                for g in TMDB_GENRES {
                                    let active = state.tmdb_ui.recs_selected_genres.contains(&g.id);
                                    let lbl = if lang == Lang::Ru {
                                        g.label_ru
                                    } else {
                                        g.label_en
                                    };
                                    let fill = if active { p.accent_soft } else { p.bg_sidebar };
                                    let stroke = if active { p.accent } else { p.border_hairline };
                                    let fg = if active {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    };
                                    let btn = egui::Button::new(
                                        egui::RichText::new(lbl).font(font_medium(11.5)).color(fg),
                                    )
                                    .fill(fill)
                                    .stroke(Stroke::new(1.0_f32, stroke))
                                    .corner_radius(CornerRadius::same(6));
                                    if ui.add(btn).clicked() {
                                        if active {
                                            state
                                                .tmdb_ui
                                                .recs_selected_genres
                                                .retain(|x| *x != g.id);
                                        } else {
                                            state.tmdb_ui.recs_selected_genres.push(g.id);
                                        }
                                    }
                                }
                            });
                            ui.add_space(8.0);
                        }
                    }

                    if state.tmdb_ui.recs_busy {
                        ui.label(
                            egui::RichText::new("TMDB...")
                                .font(font_body(12.5))
                                .color(p.text_muted),
                        );
                        ui.add_space(6.0);
                    }
                    if let Some(err) = &state.tmdb_ui.recs_error {
                        ui.label(
                            egui::RichText::new(err)
                                .font(font_body(12.5))
                                .color(p.danger),
                        );
                        ui.add_space(6.0);
                    }

                    if !state.tmdb_ui.recs_busy
                        && state.tmdb_ui.recs_error.is_none()
                        && state.tmdb_ui.recs_results.is_empty()
                    {
                        ui.label(
                            egui::RichText::new(s.tmdb_recs_empty)
                                .font(font_body(13.0))
                                .color(p.text_muted),
                        );
                    }

                    let results = state.tmdb_ui.recs_results.clone();
                    let mut remove_id: Option<String> = None;
                    let list_h = (screen.height() - 290.0).clamp(240.0, 440.0);
                    egui::ScrollArea::vertical()
                        .id_salt("tmdb_recs_scroll")
                        .auto_shrink([false, false])
                        .min_scrolled_height(260.0)
                        .max_height(list_h)
                        .show(ui, |ui| {
                            for item in results {
                                let is_dup = state.tmdb_ui.pending_add_keys.contains(&item.tmdb_id)
                                    || is_media_duplicate(
                                        &state.doc,
                                        &item.tmdb_id,
                                        &item.title,
                                        item.year,
                                    );
                                if let Some(status_opt) = render_tmdb_result_row(
                                    ctx,
                                    ui,
                                    p,
                                    lang,
                                    cover_cache,
                                    &item,
                                    is_dup,
                                ) {
                                    remove_id = Some(item.tmdb_id.clone());
                                    actions.push(
                                        CollectionAction::TmdbAddMedia {
                                            item,
                                            status_opt: status_opt.to_string(),
                                        }
                                        .into(),
                                    );
                                }
                                ui.add_space(8.0);
                            }
                        });
                    if let Some(rid) = remove_id {
                        state.tmdb_ui.recs_results.retain(|r| r.tmdb_id != rid);
                    }
                });
        });

    if close {
        state.tmdb_ui.recs_open = false;
    }
}

pub(super) fn render_no_tmdb_key_banner(
    ui: &mut Ui,
    p: &ThemePalette,
    s: &crate::i18n::Strings,
    close: &mut bool,
    actions: &mut Vec<UiAction>,
) {
    ui.add(
        egui::Label::new(
            egui::RichText::new(s.tmdb_no_key_msg)
                .font(font_body(13.0))
                .color(p.text_secondary),
        )
        .wrap(),
    );
    ui.add_space(10.0);
    if primary_button(ui, p, Some(Icon::Settings), s.tmdb_open_settings_btn, false).clicked() {
        *close = true;
        actions.push(ShellAction::OpenSettings(SettingsTab::GitHub).into());
    }
}

pub(super) fn render_spotlight_search_input(
    ui: &mut Ui,
    p: &ThemePalette,
    query: &mut String,
    hint: &str,
    total_w: f32,
    clear_tip: &str,
) -> (egui::Response, bool) {
    let mut cleared = false;
    let has_q = !query.is_empty();
    let frame_id = ui.make_persistent_id(("spotlight_search_box", hint));
    let had_focus = ui.ctx().memory(|m| m.has_focus(frame_id));
    let border = if had_focus { p.accent } else { p.border_subtle };

    let text_resp = egui::Frame::NONE
        .fill(p.bg_canvas)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_width((total_w - 20.0).max(160.0));
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                draw_icon(
                    ui.painter(),
                    ir,
                    Icon::Search,
                    if had_focus {
                        p.accent_text
                    } else {
                        p.text_muted
                    },
                );
                let clear_space = if has_q { 24.0 } else { 0.0 };
                let ed_w = (ui.available_width() - clear_space).max(80.0);
                let r = ui.add(
                    egui::TextEdit::singleline(query)
                        .id(frame_id)
                        .frame(egui::Frame::NONE)
                        .hint_text(
                            egui::RichText::new(hint)
                                .font(font_body(13.5))
                                .color(p.text_muted),
                        )
                        .font(font_body(13.5))
                        .text_color(p.text_primary)
                        .desired_width(ed_w),
                );
                focus_on_modal_open(ui.ctx(), frame_id.with("modal_focus_gate"), r.id);
                if has_q {
                    let (cr, cresp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    if cresp.hovered() {
                        ui.painter()
                            .rect_filled(cr, CornerRadius::same(4), p.bg_hover);
                    }
                    draw_icon(
                        ui.painter(),
                        Rect::from_center_size(cr.center(), vec2(11.0, 11.0)),
                        Icon::Close,
                        if cresp.hovered() {
                            p.text_primary
                        } else {
                            p.text_muted
                        },
                    );
                    if cresp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(clear_tip)
                        .clicked()
                    {
                        query.clear();
                        cleared = true;
                    }
                }
                r
            })
            .inner
        })
        .inner;
    (text_resp, cleared)
}
