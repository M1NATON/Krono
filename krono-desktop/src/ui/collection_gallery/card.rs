use super::gallery::{GalleryCardContextAction, GalleryCardCtxConfig, GalleryCardMeta};
use super::media::{token_pill_colors, truncate_chars};
use crate::i18n::{strings, Lang};
use crate::storage::cover_cache::{CoverCache, CoverLookup};
use crate::ui::icons::{draw_icon, paint_star, Icon};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::{CollectionAction, NoteAction, UiAction};
use eframe::egui;
use eframe::egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Margin, Pos2, Rect, Sense,
    Stroke, Ui,
};
use krono_core::collection::RecordItem;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_gallery_card(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    card_w: f32,
    poster_h: f32,
    rec: &RecordItem,
    meta: &GalleryCardMeta,
    ctx_cfg: &GalleryCardCtxConfig<'_>,
    cover_cache: &mut CoverCache,
    kb_selected: bool,
    scroll_into_view: bool,
    actions: &mut Vec<UiAction>,
    ctx_action: &mut Option<GalleryCardContextAction>,
) -> bool {
    let s = strings(lang);
    let mut clicked_card = false;

    let mut poster_hovered = false;
    let frame = egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0_f32, p.border_hairline))
        .corner_radius(CornerRadius::ZERO)
        .inner_margin(Margin::same(0));

    let resp = frame.show(ui, |ui| {
        ui.set_width(card_w);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;

            // Poster 2:3 area
            let (poster_rect, poster_resp) =
                ui.allocate_exact_size(vec2(card_w, poster_h), Sense::click());
            if poster_resp.clicked() {
                clicked_card = true;
            }
            attach_card_context_menu(
                &poster_resp,
                p,
                lang,
                rec,
                meta,
                ctx_cfg,
                actions,
                ctx_action,
            );
            poster_hovered = poster_resp.hovered();
            if poster_hovered {
                ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            }

            let rounding = CornerRadius::ZERO;
            let lookup = cover_cache.get_or_request(ctx, &meta.poster);
            match lookup {
                CoverLookup::Ready(tex_id) => {
                    let tex_size = ctx
                        .tex_manager()
                        .read()
                        .meta(tex_id)
                        .map(|m| m.size)
                        .unwrap_or([2, 3]);
                    let uv = aspect_fill_uv(tex_size, poster_rect.size());
                    ui.painter().image(tex_id, poster_rect, uv, Color32::WHITE);
                }
                _ => {
                    paint_poster_placeholder(
                        ui.painter(),
                        poster_rect,
                        rounding,
                        p,
                        rec,
                        &meta.year,
                    );
                }
            }

            // Rating badge with vector star on semi-transparent dark pill (top-right)
            if let Some(r) = meta.rating {
                let rating_txt = if (r - r.round()).abs() < 0.05 {
                    format!("{:.0}", r)
                } else {
                    format!("{:.1}", r)
                };
                paint_rating_pill_badge(
                    ui.painter(),
                    pos2(poster_rect.right() - 8.0, poster_rect.top() + 8.0),
                    &rating_txt,
                );
            }

            // Progress badge (top-left) if present
            if !meta.progress.trim().is_empty() {
                paint_dark_pill_badge(
                    ui.painter(),
                    pos2(poster_rect.left() + 8.0, poster_rect.top() + 8.0),
                    Align2::LEFT_TOP,
                    meta.progress.trim(),
                    Color32::from_rgb(226, 232, 240),
                );
            }

            // Info footer
            egui::Frame::NONE
                .inner_margin(Margin::symmetric(10, 9))
                .show(ui, |ui| {
                    ui.set_width((card_w - 20.0).max(80.0));
                    ui.spacing_mut().item_spacing.y = 5.0;

                    let title_txt = if rec.title.trim().is_empty() {
                        s.untitled_hint
                    } else {
                        rec.title.trim()
                    };
                    let title_resp = ui.add(
                        egui::Label::new(
                            egui::RichText::new(title_txt)
                                .font(font_semibold(13.0))
                                .color(p.text_primary),
                        )
                        .truncate()
                        .sense(Sense::click()),
                    );
                    if title_resp.clicked() {
                        clicked_card = true;
                    }

                    // Year + status pill row
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if !meta.year.trim().is_empty() {
                            ui.label(
                                egui::RichText::new(meta.year.trim())
                                    .font(font_mono(11.0))
                                    .color(p.text_muted),
                            );
                        }
                        if let Some((lbl, tok)) = &meta.status_opt {
                            let (bg, fg) = token_pill_colors(p, *tok);
                            egui::Frame::NONE
                                .fill(bg)
                                .corner_radius(CornerRadius::same(5))
                                .inner_margin(Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        egui::RichText::new(lbl).font(font_medium(10.5)).color(fg),
                                    );
                                });
                        }
                    });

                    // Mini-review preview (truncated)
                    let review_clean = meta.review.trim();
                    if !review_clean.is_empty() {
                        let preview = truncate_chars(review_clean, 68);
                        ui.label(
                            egui::RichText::new(preview)
                                .font(font_body(11.5))
                                .color(p.text_secondary),
                        );
                    }

                    // Quick note link button
                    if let Some(note_path) = &meta.note_path {
                        let btn_resp = ui.add(
                            egui::Button::new(
                                egui::RichText::new(format!("↗ {}", s.col_open_linked_note))
                                    .font(font_medium(11.0))
                                    .color(p.accent_text),
                            )
                            .fill(p.accent_soft)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(6)),
                        );
                        if btn_resp.clicked() {
                            actions.push(NoteAction::OpenNote(note_path.clone()).into());
                        }
                    }
                });
        });
    });

    if scroll_into_view {
        resp.response.scroll_to_me(Some(Align::Center));
    }
    if kb_selected {
        ui.painter().rect_stroke(
            resp.response.rect,
            CornerRadius::ZERO,
            Stroke::new(2.0_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    } else if resp.response.hovered() || poster_hovered {
        ui.painter().rect_stroke(
            resp.response.rect,
            CornerRadius::ZERO,
            Stroke::new(1.5_f32, p.accent),
            egui::StrokeKind::Inside,
        );
    }
    clicked_card
}

pub(super) fn paint_poster_placeholder(
    painter: &egui::Painter,
    rect: Rect,
    rounding: CornerRadius,
    p: &ThemePalette,
    rec: &RecordItem,
    year: &str,
) {
    let base = if p.is_dark {
        Color32::from_rgb(28, 32, 42)
    } else {
        Color32::from_rgb(228, 232, 240)
    };
    painter.rect_filled(rect, rounding, base);
    let icon_rect = Rect::from_center_size(
        pos2(rect.center().x, rect.center().y - 16.0),
        vec2(26.0, 26.0),
    );
    draw_icon(painter, icon_rect, Icon::Image, p.text_muted);

    let title = truncate_chars(rec.title.trim(), 24);
    if !title.is_empty() {
        painter.text(
            pos2(rect.center().x, rect.center().y + 14.0),
            Align2::CENTER_CENTER,
            title,
            font_medium(12.0),
            p.text_secondary,
        );
    }
    if !year.trim().is_empty() {
        painter.text(
            pos2(rect.center().x, rect.center().y + 32.0),
            Align2::CENTER_CENTER,
            year.trim(),
            font_mono(11.0),
            p.text_muted,
        );
    }
}

pub(super) fn paint_dark_pill_badge(
    painter: &egui::Painter,
    anchor_pos: Pos2,
    align: Align2,
    text: &str,
    fg: Color32,
) {
    let galley = painter.layout_no_wrap(text.to_string(), font_semibold(11.5), fg);
    let pad = vec2(7.0, 3.5);
    let size = galley.size() + pad * 2.0;
    let min = match align {
        Align2::RIGHT_TOP => pos2(anchor_pos.x - size.x, anchor_pos.y),
        _ => anchor_pos,
    };
    let rect = Rect::from_min_size(min, size);
    painter.rect_filled(
        rect,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(15, 18, 24, 210),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + pad, galley, fg);
}

pub(super) fn paint_rating_pill_badge(painter: &egui::Painter, top_right: Pos2, score_text: &str) {
    let fg = Color32::from_rgb(251, 191, 36);
    let galley = painter.layout_no_wrap(score_text.to_string(), font_semibold(11.5), fg);
    let pad = vec2(7.0, 3.5);
    let star_w = 13.0_f32;
    let size = vec2(
        star_w + galley.size().x + pad.x * 2.0,
        galley.size().y + pad.y * 2.0,
    );
    let rect = Rect::from_min_size(pos2(top_right.x - size.x, top_right.y), size);
    painter.rect_filled(
        rect,
        CornerRadius::same(6),
        Color32::from_rgba_unmultiplied(15, 18, 24, 210),
    );
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(0.75_f32, Color32::from_rgba_unmultiplied(255, 255, 255, 38)),
        egui::StrokeKind::Inside,
    );
    paint_star(
        painter,
        pos2(rect.left() + pad.x + 4.5, rect.center().y),
        4.6,
        fg,
        None,
    );
    painter.galley(
        pos2(rect.left() + pad.x + star_w, rect.top() + pad.y),
        galley,
        fg,
    );
}

#[allow(clippy::too_many_arguments)]
pub(super) fn attach_card_context_menu(
    resp: &egui::Response,
    p: &ThemePalette,
    lang: Lang,
    rec: &RecordItem,
    meta: &GalleryCardMeta,
    ctx_cfg: &GalleryCardCtxConfig<'_>,
    actions: &mut Vec<UiAction>,
    ctx_action: &mut Option<GalleryCardContextAction>,
) {
    let s = strings(lang);
    resp.context_menu(|ui| {
        ui.set_min_width(180.0);
        if ui.button(s.col_ctx_edit).clicked() {
            *ctx_action = Some(GalleryCardContextAction::Edit(rec.id.clone()));
            ui.close();
        }
        if let Some(scol) = ctx_cfg.status_col {
            if !ctx_cfg.status_options.is_empty() {
                ui.menu_button(s.col_ctx_status, |ui| {
                    for opt in ctx_cfg.status_options {
                        if ui.button(&opt.label).clicked() {
                            *ctx_action = Some(GalleryCardContextAction::SetStatus {
                                rec_id: rec.id.clone(),
                                col_id: scol.to_string(),
                                opt_id: opt.id.clone(),
                            });
                            ui.close();
                        }
                    }
                });
            }
        }
        if let Some(rcol) = ctx_cfg.rating_col {
            ui.menu_button(s.col_ctx_rating, |ui| {
                for score in (1..=10).rev() {
                    ui.horizontal(|ui| {
                        let (sr, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        paint_star(
                            ui.painter(),
                            sr.center(),
                            5.0,
                            Color32::from_rgb(245, 158, 11),
                            None,
                        );
                        if ui.button(format!("{score}/10")).clicked() {
                            *ctx_action = Some(GalleryCardContextAction::SetRating {
                                rec_id: rec.id.clone(),
                                col_id: rcol.to_string(),
                                rating: f64::from(score),
                            });
                            ui.close();
                        }
                    });
                }
            });
        }
        ui.separator();
        if let Some(note_path) = &meta.note_path {
            if ui.button(s.col_ctx_open_note).clicked() {
                actions.push(NoteAction::OpenNote(note_path.clone()).into());
                ui.close();
            }
        } else if ui.button(s.col_ctx_create_review).clicked() {
            actions.push(CollectionAction::CreateMediaReviewNote(rec.id.clone()).into());
            ui.close();
        }
        ui.separator();
        if ui
            .button(egui::RichText::new(s.col_ctx_delete).color(p.danger))
            .clicked()
        {
            *ctx_action = Some(GalleryCardContextAction::Delete(rec.id.clone()));
            ui.close();
        }
    });
}

pub(super) fn aspect_fill_uv(tex_size: [usize; 2], target: egui::Vec2) -> Rect {
    let tw = tex_size[0].max(1) as f32;
    let th = tex_size[1].max(1) as f32;
    let tex_aspect = tw / th;
    let box_aspect = (target.x / target.y.max(1.0)).max(0.01);
    if tex_aspect > box_aspect {
        let keep = box_aspect / tex_aspect;
        let dx = (1.0 - keep) * 0.5;
        Rect::from_min_max(pos2(dx, 0.0), pos2(1.0 - dx, 1.0))
    } else {
        let keep = tex_aspect / box_aspect;
        let dy = (1.0 - keep) * 0.5;
        Rect::from_min_max(pos2(0.0, dy), pos2(1.0, 1.0 - dy))
    }
}
