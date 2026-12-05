use super::card::aspect_fill_uv;
use super::media::truncate_chars;
use crate::i18n::{strings, Lang};
use crate::storage::cover_cache::{CoverCache, CoverLookup};
use crate::sync::tmdb::{BookSearchItem, TmdbMediaKind, TmdbSearchItem};
use crate::ui::icons::{draw_icon, paint_star, Icon};
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use eframe::egui;
use eframe::egui::{
    pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Margin, Rect, Sense, Stroke, Ui,
};

pub(super) fn render_tmdb_result_row(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    cover_cache: &mut CoverCache,
    item: &TmdbSearchItem,
    is_duplicate: bool,
) -> Option<&'static str> {
    let s = strings(lang);
    let mut picked_status: Option<&'static str> = None;
    let row_rect = ui.available_rect_before_wrap();
    let row_hovered = ui.rect_contains_pointer(Rect::from_min_size(
        row_rect.min,
        vec2(ui.available_width(), 84.0),
    ));
    egui::Frame::NONE
        .fill(if row_hovered {
            with_alpha(p.bg_hover, 0.55)
        } else {
            Color32::TRANSPARENT
        })
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row_inner_w = ui.available_width();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (thumb_rect, _) = ui.allocate_exact_size(vec2(46.0, 68.0), Sense::hover());
                let lookup = item
                    .poster_path
                    .as_deref()
                    .map(|pp| cover_cache.get_or_request(ctx, pp))
                    .unwrap_or(CoverLookup::Empty);
                match lookup {
                    CoverLookup::Ready(tex_id) => {
                        let tex_size = ctx
                            .tex_manager()
                            .read()
                            .meta(tex_id)
                            .map(|m| m.size)
                            .unwrap_or([2, 3]);
                        let uv = aspect_fill_uv(tex_size, thumb_rect.size());
                        ui.painter().image(tex_id, thumb_rect, uv, Color32::WHITE);
                    }
                    _ => {
                        ui.painter()
                            .rect_filled(thumb_rect, CornerRadius::ZERO, p.bg_card);
                        ui.painter().rect_stroke(
                            thumb_rect,
                            CornerRadius::ZERO,
                            Stroke::new(1.0_f32, p.border_hairline),
                            egui::StrokeKind::Inside,
                        );
                        let ir = Rect::from_center_size(thumb_rect.center(), vec2(18.0, 18.0));
                        draw_icon(ui.painter(), ir, Icon::Image, p.text_muted);
                    }
                }

                ui.add_space(12.0);
                let right_col_w = if is_duplicate { 114.0 } else { 198.0 };
                let text_w = (row_inner_w - 46.0 - 12.0 - 10.0 - right_col_w).max(140.0);
                ui.allocate_ui_with_layout(
                    vec2(text_w, 68.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_min_width(text_w);
                        ui.set_max_width(text_w);
                        ui.set_min_height(68.0);
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
                            ui.label(
                                egui::RichText::new(&item.title)
                                    .font(font_semibold(13.5))
                                    .color(p.text_primary),
                            );
                            if let Some(y) = item.year {
                                ui.label(
                                    egui::RichText::new(format!("({y})"))
                                        .font(font_mono(11.5))
                                        .color(p.text_muted),
                                );
                            }
                            let kind_lbl = match (item.kind, lang) {
                                (TmdbMediaKind::Movie, Lang::Ru) => "Фильм",
                                (TmdbMediaKind::Movie, Lang::En) => "Movie",
                                (TmdbMediaKind::Tv, Lang::Ru) => "Сериал",
                                (TmdbMediaKind::Tv, Lang::En) => "TV",
                            };
                            egui::Frame::NONE
                                .fill(p.accent_soft)
                                .corner_radius(CornerRadius::same(4))
                                .inner_margin(Margin::symmetric(5, 1))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(kind_lbl)
                                            .font(font_medium(10.5))
                                            .color(p.accent_text),
                                    );
                                });
                            if let Some(v) = item.vote_average {
                                let gold = Color32::from_rgb(245, 158, 11);
                                egui::Frame::NONE
                                    .fill(Color32::from_rgba_unmultiplied(245, 158, 11, 32))
                                    .corner_radius(CornerRadius::same(4))
                                    .inner_margin(Margin::symmetric(5, 1))
                                    .show(ui, |ui| {
                                        ui.horizontal(|ui| {
                                            ui.spacing_mut().item_spacing.x = 3.0;
                                            let (sr, _) = ui.allocate_exact_size(
                                                vec2(10.0, 12.0),
                                                Sense::hover(),
                                            );
                                            paint_star(ui.painter(), sr.center(), 4.5, gold, None);
                                            ui.label(
                                                egui::RichText::new(format!("{v:.1}"))
                                                    .font(font_mono(11.0))
                                                    .color(gold),
                                            );
                                        });
                                    });
                            }
                        });
                        if !item.overview.trim().is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(truncate_chars(&item.overview, 130))
                                        .font(font_body(11.5))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                        }
                    },
                );

                ui.add_space(10.0);
                ui.allocate_ui_with_layout(
                    vec2(right_col_w, 68.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.set_min_width(right_col_w);
                        ui.set_min_height(68.0);
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if is_duplicate {
                            render_in_library_badge(ui, p, s.media_in_library);
                        } else {
                            if render_spotlight_action_btn(
                                ui,
                                p,
                                Icon::Check,
                                s.media_btn_watched,
                                false,
                            )
                            .clicked()
                            {
                                picked_status = Some("watched");
                            }
                            if render_spotlight_action_btn(
                                ui,
                                p,
                                Icon::Plus,
                                s.media_btn_watchlist,
                                true,
                            )
                            .clicked()
                            {
                                picked_status = Some("watchlist");
                            }
                        }
                    },
                );
            });
        });
    picked_status
}

pub(super) fn render_book_result_row(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    s: &crate::i18n::Strings,
    cover_cache: &mut CoverCache,
    item: &BookSearchItem,
    is_duplicate: bool,
) -> Option<&'static str> {
    let mut picked_status: Option<&'static str> = None;
    let row_rect = ui.available_rect_before_wrap();
    let row_hovered = ui.rect_contains_pointer(Rect::from_min_size(
        row_rect.min,
        vec2(ui.available_width(), 84.0),
    ));
    egui::Frame::NONE
        .fill(if row_hovered {
            with_alpha(p.bg_hover, 0.55)
        } else {
            Color32::TRANSPARENT
        })
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(8, 8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let row_inner_w = ui.available_width();
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let (thumb_rect, _) = ui.allocate_exact_size(vec2(46.0, 68.0), Sense::hover());
                let lookup = item
                    .cover_url
                    .as_deref()
                    .map(|url| cover_cache.get_or_request(ctx, url))
                    .unwrap_or(CoverLookup::Empty);
                match lookup {
                    CoverLookup::Ready(tex_id) => {
                        let tex_size = ctx
                            .tex_manager()
                            .read()
                            .meta(tex_id)
                            .map(|m| m.size)
                            .unwrap_or([2, 3]);
                        let uv = aspect_fill_uv(tex_size, thumb_rect.size());
                        ui.painter().image(tex_id, thumb_rect, uv, Color32::WHITE);
                    }
                    _ => {
                        ui.painter()
                            .rect_filled(thumb_rect, CornerRadius::ZERO, p.bg_card);
                        ui.painter().rect_stroke(
                            thumb_rect,
                            CornerRadius::ZERO,
                            Stroke::new(1.0_f32, p.border_hairline),
                            egui::StrokeKind::Inside,
                        );
                        let ir = Rect::from_center_size(thumb_rect.center(), vec2(18.0, 18.0));
                        draw_icon(ui.painter(), ir, Icon::Document, p.text_muted);
                    }
                }

                ui.add_space(12.0);
                let right_col_w = if is_duplicate { 114.0 } else { 198.0 };
                let text_w = (row_inner_w - 46.0 - 12.0 - 10.0 - right_col_w).max(140.0);
                ui.allocate_ui_with_layout(
                    vec2(text_w, 68.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.set_min_width(text_w);
                        ui.set_max_width(text_w);
                        ui.set_min_height(68.0);
                        ui.spacing_mut().item_spacing = vec2(6.0, 4.0);
                        ui.horizontal_wrapped(|ui| {
                            ui.spacing_mut().item_spacing = vec2(6.0, 3.0);
                            ui.label(
                                egui::RichText::new(&item.title)
                                    .font(font_semibold(13.5))
                                    .color(p.text_primary),
                            );
                            if let Some(y) = item.year {
                                ui.label(
                                    egui::RichText::new(format!("({y})"))
                                        .font(font_mono(11.5))
                                        .color(p.text_muted),
                                );
                            }
                        });
                        if !item.author.trim().is_empty() {
                            ui.label(
                                egui::RichText::new(&item.author)
                                    .font(font_medium(11.5))
                                    .color(p.accent_text),
                            );
                        }
                        if !item.summary.trim().is_empty() {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(truncate_chars(&item.summary, 120))
                                        .font(font_body(11.5))
                                        .color(p.text_secondary),
                                )
                                .wrap(),
                            );
                        }
                    },
                );

                ui.add_space(10.0);
                ui.allocate_ui_with_layout(
                    vec2(right_col_w, 68.0),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        ui.set_min_width(right_col_w);
                        ui.set_min_height(68.0);
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if is_duplicate {
                            render_in_library_badge(ui, p, s.media_in_library);
                        } else {
                            if render_spotlight_action_btn(
                                ui,
                                p,
                                Icon::Check,
                                s.media_btn_watched,
                                false,
                            )
                            .clicked()
                            {
                                picked_status = Some("watched");
                            }
                            if render_spotlight_action_btn(
                                ui,
                                p,
                                Icon::Plus,
                                s.media_btn_watchlist,
                                true,
                            )
                            .clicked()
                            {
                                picked_status = Some("watchlist");
                            }
                        }
                    },
                );
            });
        });
    picked_status
}

pub(super) fn render_in_library_badge(ui: &mut Ui, p: &ThemePalette, label: &str) {
    let fg = if p.is_dark {
        Color32::from_rgb(74, 222, 128)
    } else {
        Color32::from_rgb(22, 163, 74)
    };
    let bg = Color32::from_rgba_unmultiplied(34, 197, 94, 20);
    let border = Color32::from_rgba_unmultiplied(34, 197, 94, 58);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.5), fg);
    let size = vec2(galley.size().x + 30.0, 26.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );
    draw_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), vec2(11.5, 11.5)),
        Icon::Check,
        fg,
    );
    ui.painter().galley(
        pos2(rect.left() + 22.0, rect.center().y - galley.size().y * 0.5),
        galley,
        fg,
    );
}

pub(super) fn render_spotlight_action_btn(
    ui: &mut Ui,
    p: &ThemePalette,
    icon: Icon,
    label: &str,
    accent: bool,
) -> egui::Response {
    let fg_idle = if accent {
        p.accent_text
    } else {
        p.text_secondary
    };
    let fg_hov = if accent {
        p.accent_on_fill
    } else {
        p.text_primary
    };
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.5), fg_idle);
    let size = vec2(galley.size().x + 30.0, 26.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hov = resp.hovered() && ui.is_enabled();
    let fg = if !ui.is_enabled() {
        p.text_muted
    } else if hov {
        fg_hov
    } else {
        fg_idle
    };
    let bg = if !ui.is_enabled() {
        p.bg_card
    } else if accent {
        if hov {
            p.accent
        } else {
            p.accent_soft
        }
    } else if hov {
        p.bg_hover
    } else {
        p.bg_card
    };
    let stroke_col = if accent {
        with_alpha(p.accent, if hov { 0.9 } else { 0.38 })
    } else if hov {
        p.border_strong
    } else {
        p.border_subtle
    };
    ui.painter().rect_filled(rect, CornerRadius::same(6), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, stroke_col),
        egui::StrokeKind::Inside,
    );
    draw_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 13.0, rect.center().y), vec2(11.5, 11.5)),
        icon,
        fg,
    );
    let text_galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.5), fg);
    ui.painter().galley(
        pos2(
            rect.left() + 22.0,
            rect.center().y - text_galley.size().y * 0.5,
        ),
        text_galley,
        fg,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
