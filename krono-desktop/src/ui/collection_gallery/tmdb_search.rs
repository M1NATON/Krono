use super::media::{ensure_media_type_option, media_creator_label};
use super::tmdb_recs::{
    render_no_tmdb_key_banner, render_spotlight_search_input, render_tmdb_recs_modal,
};
use super::tmdb_rows::{
    render_book_result_row, render_spotlight_action_btn, render_tmdb_result_row,
};
use super::widgets::render_poster_box;
use super::{is_media_duplicate, MediaAddTab};
use crate::i18n::{strings, Lang};
use crate::storage::cover_cache::CoverCache;
use crate::ui::collection_view::CollectionEditorState;
use crate::ui::components::{hairline_h, segmented_control, styled_text_input};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{font_body, font_medium, ThemePalette};
use crate::ui::{CollectionAction, UiAction};
use eframe::egui;
use eframe::egui::{vec2, Align, Align2, Color32, CornerRadius, Layout, Margin, Sense, Stroke};
use krono_core::collection::FieldValue;
use std::time::{Duration, Instant};

#[allow(clippy::too_many_arguments)]
pub fn render_tmdb_modals(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CollectionEditorState,
    cover_cache: &mut CoverCache,
    has_tmdb_token: bool,
    actions: &mut Vec<UiAction>,
) {
    if state.tmdb_ui.search_open {
        render_tmdb_search_modal(ctx, p, lang, state, cover_cache, has_tmdb_token, actions);
    } else if state.tmdb_ui.recs_open {
        render_tmdb_recs_modal(ctx, p, lang, state, cover_cache, has_tmdb_token, actions);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_tmdb_search_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CollectionEditorState,
    cover_cache: &mut CoverCache,
    has_tmdb_token: bool,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let is_ru = lang == Lang::Ru;
    let screen = ctx.viewport_rect();
    let max_alpha = if p.is_dark { 135_u8 } else { 75_u8 };
    let mut close = false;

    egui::Area::new(egui::Id::unique("tmdb_search_bg"))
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

    egui::Area::new(egui::Id::unique("tmdb_search_win"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, 44.0))
        .show(ctx, |ui| {
            let modal_w = 700.0_f32.min((screen.width() - 32.0).max(320.0));
            crate::ui::empty_state::glass_frame(
                ui,
                p,
                crate::ui::empty_state::GlassTier::Thick,
                CornerRadius::same(12),
                Margin::same(16),
                1.0,
                |ui| {
                    ui.set_width(modal_w);
                    ui.horizontal(|ui| {
                        let tab_changed = segmented_control(
                            ui,
                            p,
                            "spotlight_media_tabs",
                            &mut state.tmdb_ui.active_tab,
                            &[
                                (MediaAddTab::MoviesTv, None, s.media_tab_movies_tv),
                                (MediaAddTab::Books, None, s.media_tab_books),
                                (MediaAddTab::Manual, None, s.media_tab_manual),
                            ],
                        );
                        if tab_changed {
                            state.tmdb_ui.search_focus_requested = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if crate::ui::components::icon_button(ui, p, Icon::Close, s.tooltip_close, false)
                                .clicked()
                            {
                                close = true;
                            }
                        });
                    });
                    ui.add_space(10.0);

                    match state.tmdb_ui.active_tab {
                        MediaAddTab::MoviesTv => {
                            if !has_tmdb_token {
                                render_no_tmdb_key_banner(ui, p, s, &mut close, actions);
                                return;
                            }

                            let (resp, cleared) = render_spotlight_search_input(
                                ui,
                                p,
                                &mut state.tmdb_ui.search_query,
                                s.tmdb_search_hint,
                                modal_w,
                                s.tooltip_close,
                            );
                            if cleared {
                                state.tmdb_ui.last_dispatched_query.clear();
                                state.tmdb_ui.last_input_at = None;
                                state.tmdb_ui.search_error = None;
                                state.tmdb_ui.search_results.clear();
                                state.tmdb_ui.search_focus_requested = true;
                            }
                            if state.tmdb_ui.search_focus_requested {
                                resp.request_focus();
                                state.tmdb_ui.search_focus_requested = false;
                            }
                            if resp.changed() {
                                if state.tmdb_ui.search_query.trim().is_empty() {
                                    state.tmdb_ui.last_dispatched_query.clear();
                                    state.tmdb_ui.last_input_at = None;
                                    state.tmdb_ui.search_error = None;
                                    state.tmdb_ui.search_results.clear();
                                } else {
                                    state.tmdb_ui.last_input_at = Some(Instant::now());
                                }
                            }
                            let enter = (resp.has_focus() || resp.lost_focus())
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if enter && !state.tmdb_ui.search_query.trim().is_empty() {
                                let q = state.tmdb_ui.search_query.trim().to_string();
                                state.tmdb_ui.last_dispatched_query = q.clone();
                                state.tmdb_ui.last_input_at = None;
                                actions.push(CollectionAction::TmdbSearch(q).into());
                            }

                            if let Some(t) = state.tmdb_ui.last_input_at {
                                let q = state.tmdb_ui.search_query.trim().to_string();
                                if q.chars().count() >= 2 && q != state.tmdb_ui.last_dispatched_query {
                                    if t.elapsed() >= Duration::from_millis(400) {
                                        state.tmdb_ui.last_dispatched_query = q.clone();
                                        state.tmdb_ui.last_input_at = None;
                                        actions.push(CollectionAction::TmdbSearch(q).into());
                                    } else {
                                        ctx.request_repaint_after(Duration::from_millis(100));
                                    }
                                }
                            }

                            if state.tmdb_ui.search_busy {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("TMDB...")
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                );
                            }
                            if let Some(err) = &state.tmdb_ui.search_error {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(err)
                                        .font(font_body(12.5))
                                        .color(p.danger),
                                );
                            }

                            let results = state.tmdb_ui.search_results.clone();
                            if !results.is_empty() {
                                ui.add_space(10.0);
                                hairline_h(ui, p);
                                ui.add_space(4.0);
                                let list_h = (screen.height() - 210.0).clamp(260.0, 500.0);
                                let desired_h = ((results.len() as f32) * 90.0).clamp(96.0, list_h);
                                let count = results.len();
                                egui::ScrollArea::vertical()
                                    .id_salt("tmdb_search_scroll")
                                    .auto_shrink([false, false])
                                    .min_scrolled_height(desired_h)
                                    .max_height(list_h)
                                    .show(ui, |ui| {
                                        for (idx, item) in results.into_iter().enumerate() {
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
                                                state.tmdb_ui.pending_add_keys.insert(item.tmdb_id.clone());
                                                actions.push(CollectionAction::TmdbAddMedia {
                                                    item,
                                                    status_opt: status_opt.to_string(),
                                                }.into());
                                            }
                                            if idx + 1 < count {
                                                ui.add_space(2.0);
                                                hairline_h(ui, p);
                                                ui.add_space(2.0);
                                            }
                                        }
                                    });
                            } else if !state.tmdb_ui.search_busy
                                && state.tmdb_ui.search_error.is_none()
                                && !state.tmdb_ui.last_dispatched_query.is_empty()
                                && state.tmdb_ui.last_dispatched_query == state.tmdb_ui.search_query.trim()
                            {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(s.media_no_results)
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                );
                            } else if !state.tmdb_ui.search_busy
                                && state.tmdb_ui.search_error.is_none()
                                && state.tmdb_ui.search_query.trim().is_empty()
                            {
                                ui.add_space(14.0);
                                ui.horizontal(|ui| {
                                    let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    draw_icon(ui.painter(), ir, Icon::Search, p.text_muted);
                                    ui.label(
                                        egui::RichText::new(if is_ru {
                                            "Введите название фильма или сериала — поиск запустится автоматически"
                                        } else {
                                            "Type a movie or TV show title to search automatically"
                                        })
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                    );
                                });
                            }
                        }
                        MediaAddTab::Books => {
                            let (resp, cleared) = render_spotlight_search_input(
                                ui,
                                p,
                                &mut state.tmdb_ui.book_query,
                                s.media_book_search_hint,
                                modal_w,
                                s.tooltip_close,
                            );
                            if cleared {
                                state.tmdb_ui.last_dispatched_book_query.clear();
                                state.tmdb_ui.book_last_input_at = None;
                                state.tmdb_ui.book_search_error = None;
                                state.tmdb_ui.book_search_results.clear();
                                state.tmdb_ui.search_focus_requested = true;
                            }
                            if state.tmdb_ui.search_focus_requested {
                                resp.request_focus();
                                state.tmdb_ui.search_focus_requested = false;
                            }
                            if resp.changed() {
                                if state.tmdb_ui.book_query.trim().is_empty() {
                                    state.tmdb_ui.last_dispatched_book_query.clear();
                                    state.tmdb_ui.book_last_input_at = None;
                                    state.tmdb_ui.book_search_error = None;
                                    state.tmdb_ui.book_search_results.clear();
                                } else {
                                    state.tmdb_ui.book_last_input_at = Some(Instant::now());
                                }
                            }
                            let enter = (resp.has_focus() || resp.lost_focus())
                                && ui.input(|i| i.key_pressed(egui::Key::Enter));
                            if enter && !state.tmdb_ui.book_query.trim().is_empty() {
                                let q = state.tmdb_ui.book_query.trim().to_string();
                                state.tmdb_ui.last_dispatched_book_query = q.clone();
                                state.tmdb_ui.book_last_input_at = None;
                                actions.push(CollectionAction::BookSearch(q).into());
                            }

                            if let Some(t) = state.tmdb_ui.book_last_input_at {
                                let q = state.tmdb_ui.book_query.trim().to_string();
                                if q.chars().count() >= 2 && q != state.tmdb_ui.last_dispatched_book_query {
                                    if t.elapsed() >= Duration::from_millis(400) {
                                        state.tmdb_ui.last_dispatched_book_query = q.clone();
                                        state.tmdb_ui.book_last_input_at = None;
                                        actions.push(CollectionAction::BookSearch(q).into());
                                    } else {
                                        ctx.request_repaint_after(Duration::from_millis(100));
                                    }
                                }
                            }

                            if state.tmdb_ui.book_search_busy {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("OpenLibrary...")
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                );
                            }
                            if let Some(err) = &state.tmdb_ui.book_search_error {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(err)
                                        .font(font_body(12.5))
                                        .color(p.danger),
                                );
                            }

                            let books = state.tmdb_ui.book_search_results.clone();
                            if !books.is_empty() {
                                ui.add_space(10.0);
                                hairline_h(ui, p);
                                ui.add_space(4.0);
                                let list_h = (screen.height() - 210.0).clamp(260.0, 500.0);
                                let desired_h = ((books.len() as f32) * 90.0).clamp(96.0, list_h);
                                let count = books.len();
                                egui::ScrollArea::vertical()
                                    .id_salt("openlib_search_scroll")
                                    .auto_shrink([false, false])
                                    .min_scrolled_height(desired_h)
                                    .max_height(list_h)
                                    .show(ui, |ui| {
                                        for (idx, item) in books.into_iter().enumerate() {
                                            let is_dup = state.tmdb_ui.pending_add_keys.contains(&item.external_id)
                                                || is_media_duplicate(
                                                    &state.doc,
                                                    &item.external_id,
                                                    &item.title,
                                                    item.year,
                                                );
                                            if let Some(status_opt) = render_book_result_row(
                                                ctx,
                                                ui,
                                                p,
                                                s,
                                                cover_cache,
                                                &item,
                                                is_dup,
                                            ) {
                                                state.tmdb_ui.pending_add_keys.insert(item.external_id.clone());
                                                actions.push(CollectionAction::AddBookMedia {
                                                    item,
                                                    status_opt: status_opt.to_string(),
                                                }.into());
                                            }
                                            if idx + 1 < count {
                                                ui.add_space(2.0);
                                                hairline_h(ui, p);
                                                ui.add_space(2.0);
                                            }
                                        }
                                    });
                            } else if !state.tmdb_ui.book_search_busy
                                && state.tmdb_ui.book_search_error.is_none()
                                && !state.tmdb_ui.last_dispatched_book_query.is_empty()
                                && state.tmdb_ui.last_dispatched_book_query == state.tmdb_ui.book_query.trim()
                            {
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new(s.media_no_results)
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                );
                            } else if !state.tmdb_ui.book_search_busy
                                && state.tmdb_ui.book_search_error.is_none()
                                && state.tmdb_ui.book_query.trim().is_empty()
                            {
                                ui.add_space(14.0);
                                ui.horizontal(|ui| {
                                    let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                                    draw_icon(ui.painter(), ir, Icon::Search, p.text_muted);
                                    ui.label(
                                        egui::RichText::new(if is_ru {
                                            "Введите название книги или автора — поиск запустится автоматически"
                                        } else {
                                            "Type a book title or author to search automatically"
                                        })
                                        .font(font_body(12.5))
                                        .color(p.text_muted),
                                    );
                                });
                            }
                        }
                        MediaAddTab::Manual => {
                            let types = [
                                ("movie", s.media_cat_movies),
                                ("tv", s.media_cat_tv),
                                ("book", s.media_cat_books),
                                ("game", if is_ru { "Игра" } else { "Game" }),
                                ("course", if is_ru { "Курс" } else { "Course" }),
                                ("other", s.media_cat_other),
                            ];
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
                                for (tid, lbl) in types {
                                    let active = state.tmdb_ui.manual_type == tid;
                                    let btn = egui::Button::new(
                                        egui::RichText::new(lbl)
                                            .font(font_medium(11.5))
                                            .color(if active { p.accent_text } else { p.text_secondary }),
                                    )
                                    .fill(if active { p.accent_soft } else { p.bg_sidebar })
                                    .stroke(Stroke::new(1.0_f32, if active { p.accent } else { p.border_hairline }))
                                    .corner_radius(CornerRadius::same(12));
                                    if ui.add(btn).clicked() {
                                        state.tmdb_ui.manual_type = tid.to_string();
                                    }
                                }
                            });
                            ui.add_space(10.0);

                            let creator_lbl = media_creator_label(&state.tmdb_ui.manual_type, s);
                            let cover_preview_url = state.tmdb_ui.manual_cover_url.trim().to_string();
                            ui.horizontal_top(|ui| {
                                let left_w = (modal_w - 110.0).max(200.0);
                                ui.allocate_ui_with_layout(
                                    vec2(left_w, 136.0),
                                    Layout::top_down(Align::LEFT),
                                    |ui| {
                                        ui.spacing_mut().item_spacing.y = 8.0;
                                        let r_title = styled_text_input(
                                            ui,
                                            p,
                                            &mut state.tmdb_ui.manual_title,
                                            s.media_manual_title,
                                            false,
                                            left_w,
                                        );
                                        if state.tmdb_ui.search_focus_requested {
                                            r_title.request_focus();
                                            state.tmdb_ui.search_focus_requested = false;
                                        }
                                        ui.horizontal(|ui| {
                                            styled_text_input(
                                                ui,
                                                p,
                                                &mut state.tmdb_ui.manual_year,
                                                s.media_manual_year,
                                                false,
                                                88.0,
                                            );
                                            styled_text_input(
                                                ui,
                                                p,
                                                &mut state.tmdb_ui.manual_creator,
                                                creator_lbl,
                                                false,
                                                (left_w - 96.0).max(100.0),
                                            );
                                        });
                                        styled_text_input(
                                            ui,
                                            p,
                                            &mut state.tmdb_ui.manual_cover_url,
                                            s.media_manual_cover_url,
                                            false,
                                            left_w,
                                        );
                                    },
                                );
                                ui.add_space(12.0);
                                render_poster_box(ctx, ui, p, cover_cache, &cover_preview_url, vec2(92.0, 138.0), 8.0);
                            });

                            ui.add_space(12.0);
                            let can_add = !state.tmdb_ui.manual_title.trim().is_empty();
                            let mut add_status: Option<&str> = None;
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 8.0;
                                ui.add_enabled_ui(can_add, |ui| {
                                    if render_spotlight_action_btn(
                                        ui,
                                        p,
                                        Icon::Plus,
                                        s.media_btn_watchlist,
                                        true,
                                    )
                                    .clicked()
                                    {
                                        add_status = Some("watchlist");
                                    }
                                    if render_spotlight_action_btn(
                                        ui,
                                        p,
                                        Icon::Check,
                                        s.media_btn_watched,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        add_status = Some("watched");
                                    }
                                });
                            });
                            if let Some(status_opt) = add_status {
                                let title = state.tmdb_ui.manual_title.trim().to_string();
                                let mt = state.tmdb_ui.manual_type.clone();
                                ensure_media_type_option(&mut state.doc, &mt, is_ru);
                                let rec_id = state.doc.add_record(
                                    &title,
                                    Some(("status", status_opt)),
                                    chrono::Utc::now().timestamp(),
                                );
                                if let Some(rec) = state.doc.records.iter_mut().find(|r| r.id == rec_id) {
                                    rec.values.insert("media_type".into(), FieldValue::Text(mt));
                                    if let Ok(y) = state.tmdb_ui.manual_year.trim().parse::<f64>() {
                                        if y > 0.0 {
                                            rec.values.insert("year".into(), FieldValue::Number(y));
                                        }
                                    }
                                    if !state.tmdb_ui.manual_creator.trim().is_empty() {
                                        rec.values.insert(
                                            "director".into(),
                                            FieldValue::Text(state.tmdb_ui.manual_creator.trim().to_string()),
                                        );
                                    }
                                    if !cover_preview_url.is_empty() {
                                        rec.values.insert(
                                            "poster_path".into(),
                                            FieldValue::Text(cover_preview_url),
                                        );
                                    }
                                }
                                actions.push(CollectionAction::MarkCollectionDirty.into());
                                state.tmdb_ui.manual_title.clear();
                                state.tmdb_ui.manual_year.clear();
                                state.tmdb_ui.manual_creator.clear();
                                state.tmdb_ui.manual_cover_url.clear();
                                close = true;
                            }
                        }
                    }
                });
        });

    if close {
        state.tmdb_ui.search_open = false;
        state.tmdb_ui.clear_search_inputs();
    }
}
