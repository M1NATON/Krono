pub mod lessons;
mod lessons_preview;
pub mod packs;
pub mod packs_data;
pub mod practice;
mod practice_typing;
pub mod state;
pub mod vocab;
mod vocab_import;

use self::state::{EnglishHubState, EnglishTab};
use crate::i18n::{strings, Lang};
use crate::storage::index::CollectionMeta;
use crate::ui::canvas::{render_canvas_view, CanvasEditorState, CanvasMarkdownCtx};
use crate::ui::components::hairline_h;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::theme::{font_medium, font_semibold, ThemePalette};
use crate::ui::{EnglishAction, LayoutClass, UiAction};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Margin, RichText, Sense, Stroke,
    Ui,
};
use krono_core::english::{due_entries, reviews_done_today, today_epoch_day, WordStatus};
use krono_core::note::NoteMeta;
use std::path::Path;

pub struct EnglishHubCtx<'a> {
    pub lang: Lang,
    pub layout: LayoutClass,
    pub study_title: &'a str,
    pub notes: &'a [NoteMeta],
    pub collections: &'a [CollectionMeta],
    pub vault_dir: &'a Path,
    pub canvas_md_ctx: &'a CanvasMarkdownCtx<'a>,
}

pub fn render_english_hub(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    hub: &EnglishHubCtx<'_>,
    state: &mut EnglishHubState,
    active_canvas: &mut CanvasEditorState,
    image_cache: &mut ImageTextureCache,
) -> Vec<UiAction> {
    let mut actions = Vec::new();
    let lang = hub.lang;
    let s = strings(lang);
    let today = today_epoch_day();
    let due_count = due_entries(&state.doc, today).len();

    let avail_w = ui.available_width();
    let max_col_w = 1040.0_f32.min(avail_w).max(280.0);
    let side_pad = ((avail_w - max_col_w) * 0.5).max(0.0);

    // Unified Hub header (centered column)
    ui.horizontal(|ui| {
        if side_pad > 0.0 {
            ui.add_space(side_pad);
        }
        ui.allocate_ui_with_layout(vec2(max_col_w, 0.0), Layout::top_down(Align::LEFT), |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                draw_icon(ui.painter(), ir, Icon::Globe, p.accent_text);

                let title_text = if hub.study_title.trim().is_empty() {
                    s.eng_hub_title
                } else {
                    hub.study_title.trim()
                };
                ui.label(
                    RichText::new(title_text)
                        .font(font_semibold(20.0))
                        .color(p.text_primary),
                );

                // 4-tab segmented switcher
                egui::Frame::NONE
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .corner_radius(CornerRadius::same(8))
                    .inner_margin(Margin::same(2))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            ui.spacing_mut().button_padding = vec2(10.0, 4.0);
                            for (tab_val, lbl) in [
                                (EnglishTab::Practice, s.eng_tab_practice),
                                (EnglishTab::Vocab, s.eng_tab_vocab),
                                (EnglishTab::Lessons, s.eng_tab_lessons),
                                (EnglishTab::Map, s.eng_tab_map),
                            ] {
                                let active = state.tab == tab_val;
                                let btn = egui::Button::new(
                                    RichText::new(lbl).font(font_medium(12.0)).color(if active {
                                        p.accent_text
                                    } else {
                                        p.text_secondary
                                    }),
                                )
                                .fill(if active {
                                    p.accent_soft
                                } else {
                                    Color32::TRANSPARENT
                                })
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(6))
                                .min_size(vec2(0.0, 26.0));
                                if ui
                                    .add(btn)
                                    .on_hover_cursor(CursorIcon::PointingHand)
                                    .clicked()
                                    && !active
                                {
                                    actions.push(EnglishAction::SelectTab(tab_val).into());
                                }
                            }
                        });
                    });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if matches!(state.tab, EnglishTab::Practice | EnglishTab::Map) {
                        let add_btn = egui::Button::new(
                            RichText::new(s.eng_add_word_btn)
                                .font(font_medium(12.0))
                                .color(Color32::WHITE),
                        )
                        .fill(p.accent)
                        .corner_radius(CornerRadius::same(7))
                        .min_size(vec2(116.0, 28.0));
                        if ui
                            .add(add_btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.focus_quick_en = true;
                            actions.push(EnglishAction::SelectTab(EnglishTab::Vocab).into());
                        }
                    }

                    egui::Frame::NONE
                        .fill(p.bg_elevated)
                        .stroke(Stroke::new(1.0, p.border_subtle))
                        .corner_radius(CornerRadius::same(7))
                        .inner_margin(Margin::symmetric(9, 4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 5.0;
                                let (fr, _) =
                                    ui.allocate_exact_size(vec2(13.0, 13.0), Sense::hover());
                                draw_icon(ui.painter(), fr, Icon::Flame, p.warning);
                                ui.label(
                                    RichText::new(format!(
                                        "{} {}",
                                        state.doc.streak_days, s.eng_streak_days
                                    ))
                                    .font(font_medium(12.0))
                                    .color(p.text_secondary),
                                );
                            });
                        });
                });
            });

            if matches!(state.tab, EnglishTab::Practice | EnglishTab::Vocab) {
                ui.add_space(6.0);
                let today_done = reviews_done_today(&state.doc, today);
                let goal = state.doc.daily_goal.max(1);
                let frac = (today_done as f32 / goal as f32).clamp(0.0, 1.0);
                let (mut cnt_new, mut cnt_learn, mut cnt_known) = (0usize, 0usize, 0usize);
                for e in &state.doc.entries {
                    match e.status {
                        WordStatus::New => cnt_new += 1,
                        WordStatus::Learning => cnt_learn += 1,
                        WordStatus::Known => cnt_known += 1,
                    }
                }

                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(8.0, 4.0);
                    let bar_w = 132.0;
                    let (bar_r, _) = ui.allocate_exact_size(vec2(bar_w, 6.0), Sense::hover());
                    ui.painter()
                        .rect_filled(bar_r, CornerRadius::same(3), p.bg_elevated);
                    if frac > 0.0 {
                        let fill_r = egui::Rect::from_min_size(
                            bar_r.min,
                            vec2((bar_r.width() * frac).max(6.0), bar_r.height()),
                        );
                        ui.painter().rect_filled(
                            fill_r,
                            CornerRadius::same(3),
                            if today_done >= goal {
                                p.success
                            } else {
                                p.accent
                            },
                        );
                    }

                    let goal_btn = egui::Button::new(
                        RichText::new(format!("{today_done}/{goal}"))
                            .font(font_medium(11.5))
                            .color(if today_done >= goal {
                                p.success
                            } else {
                                p.text_secondary
                            }),
                    )
                    .fill(p.bg_elevated)
                    .stroke(Stroke::new(1.0, p.border_subtle))
                    .corner_radius(CornerRadius::same(6))
                    .min_size(vec2(0.0, 22.0));
                    if ui
                        .add(goal_btn)
                        .on_hover_text(s.eng_daily_goal_label)
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .clicked()
                    {
                        let next_goal = match goal {
                            0..=10 => 15,
                            11..=15 => 20,
                            16..=20 => 30,
                            _ => 10,
                        };
                        actions.push(EnglishAction::SetDailyGoal(next_goal).into());
                    }

                    if due_count > 0 {
                        ui.label(
                            RichText::new(format!("· {due_count} {}", s.eng_due_count))
                                .font(font_medium(11.5))
                                .color(p.accent_text),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        for (lbl, cnt, col) in [
                            (s.eng_filter_known, cnt_known, p.success),
                            (s.eng_filter_learning, cnt_learn, p.warning),
                            (s.eng_filter_new, cnt_new, p.accent_text),
                        ] {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 4.0;
                                let (dr, _) =
                                    ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
                                ui.painter().circle_filled(dr.center(), 3.0, col);
                                ui.label(
                                    RichText::new(format!("{lbl} {cnt}"))
                                        .font(font_medium(11.5))
                                        .color(p.text_secondary),
                                );
                            });
                        }
                    });
                });
            }

            ui.add_space(8.0);
            hairline_h(ui, p);
        });
    });

    ui.add_space(10.0);

    match state.tab {
        EnglishTab::Practice | EnglishTab::Vocab | EnglishTab::Lessons => {
            let body_h = ui.available_height().max(240.0);
            ui.horizontal(|ui| {
                if side_pad > 0.0 {
                    ui.add_space(side_pad);
                }
                ui.allocate_ui_with_layout(
                    vec2(max_col_w, body_h),
                    Layout::top_down(Align::LEFT),
                    |ui| match state.tab {
                        EnglishTab::Practice => {
                            practice::render_practice(ui, p, lang, state, &mut actions);
                        }
                        EnglishTab::Vocab => {
                            vocab::render_vocab(ui, p, lang, state, &mut actions);
                        }
                        EnglishTab::Lessons => {
                            lessons::render_lessons(
                                ui,
                                p,
                                lang,
                                hub.vault_dir,
                                state,
                                hub.notes,
                                &mut actions,
                            );
                        }
                        EnglishTab::Map => {}
                    },
                );
            });
        }
        EnglishTab::Map => {
            actions.extend(render_canvas_view(
                ctx,
                ui,
                p,
                lang,
                hub.layout,
                active_canvas,
                hub.notes,
                hub.collections,
                hub.vault_dir,
                image_cache,
                hub.canvas_md_ctx,
            ));
        }
    }

    packs::render_packs_modal(ctx, p, lang, state, &mut actions);
    vocab_import::render_import_modal(ctx, p, lang, state, &mut actions);
    actions
}
