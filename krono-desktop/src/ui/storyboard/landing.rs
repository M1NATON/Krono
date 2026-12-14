use super::state::{StoryboardCardSummary, StoryboardEditorState, StoryboardLibrarySort};
use super::{format_scenes_count, shot_kind_color};
use crate::i18n::{strings, Lang, Strings};
use crate::storage::index::CollectionMeta;
use crate::ui::components::{hairline_h, icon_button, styled_text_input};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, lerp_color, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::{StoryboardAction, UiAction};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Margin, Rect, RichText,
    Sense, Stroke, Ui, Vec2,
};
use krono_core::storyboard::{format_duration_mmss, ProductionStage, StoryboardTemplate};

fn templates(ui: &mut Ui, p: &ThemePalette, s: &Strings, actions: &mut Vec<UiAction>, popup: bool) {
    for (i, template) in StoryboardTemplate::ALL.into_iter().enumerate() {
        let hint = ["—", "08:00", "00:45", "30:00", "01:00"][i];
        let button = egui::Button::new(
            RichText::new(format!("{}\n{hint}", s.sb_templates[i]))
                .font(font_medium(12.))
                .color(p.text_primary),
        )
        .fill(p.bg_elevated)
        .corner_radius(8)
        .stroke(Stroke::new(1., p.border_subtle))
        .min_size(vec2(145., if popup { 40. } else { 72. }));
        if ui.add(button).clicked() {
            actions.push(StoryboardAction::CreateStoryboardFromTemplate(template).into());
            if popup {
                ui.close();
            }
        }
    }
}

pub(super) fn render_library(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut StoryboardEditorState,
    storyboards: &[&CollectionMeta],
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);

    // Library header
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
        ui.label(
            RichText::new(s.sb_empty_title)
                .font(font_semibold(20.0))
                .color(p.text_primary),
        );
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 3))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(format!("{}", storyboards.len()))
                        .font(font_medium(12.0))
                        .color(p.text_secondary),
                );
            });

        let search_w = (ui.available_width() * 0.28).clamp(150.0, 250.0);
        styled_text_input(
            ui,
            p,
            &mut state.library_query,
            s.sb_search_placeholder,
            false,
            search_w,
        );

        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::same(2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    ui.spacing_mut().button_padding = vec2(10.0, 4.0);
                    for (sort_val, lbl) in [
                        (StoryboardLibrarySort::ByDate, s.sb_sort_date),
                        (StoryboardLibrarySort::ByTitle, s.sb_sort_title),
                    ] {
                        let active = state.library_sort == sort_val;
                        let btn = egui::Button::new(
                            RichText::new(lbl).font(font_medium(11.5)).color(if active {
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
                        {
                            state.library_sort = sort_val;
                        }
                    }
                });
            });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let new_btn = egui::Button::new(
                RichText::new(s.sb_new_btn)
                    .font(font_medium(12.5))
                    .color(Color32::WHITE),
            )
            .fill(p.accent)
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(128.0, 30.0));
            if ui
                .add(new_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(StoryboardAction::CreateStoryboard.into());
            }
        });
    });

    ui.add_space(8.0);
    hairline_h(ui, p);
    ui.add_space(12.0);

    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(&mut state.stage_filter, None, s.sb_all);
        for (stage, name) in ProductionStage::ALL.into_iter().zip(s.sb_stages) {
            ui.selectable_value(&mut state.stage_filter, Some(stage), name);
        }
        ui.menu_button(s.sb_template, |ui| templates(ui, p, s, actions, true));
    });
    ui.add_space(8.);
    let q = state.library_query.trim().to_lowercase();
    let mut items: Vec<&CollectionMeta> = storyboards
        .iter()
        .copied()
        .filter(|sb| {
            state.stage_filter.is_none_or(|stage| {
                state
                    .library_cache
                    .get(&sb.path)
                    .and_then(|(_, x)| x.as_ref())
                    .is_some_and(|x| x.stage == stage)
            })
        })
        .filter(|sb| {
            q.is_empty()
                || sb.title.to_lowercase().contains(&q)
                || sb.path.to_lowercase().contains(&q)
        })
        .collect();
    match state.library_sort {
        StoryboardLibrarySort::ByDate => items.sort_by_key(|a| std::cmp::Reverse(a.modified)),
        StoryboardLibrarySort::ByTitle => {
            items.sort_by_key(|a| a.title.to_lowercase());
        }
    }

    if items.is_empty() {
        ui.vertical_centered(|ui| {
            ui.add_space(56.0);
            let (ir, _) = ui.allocate_exact_size(vec2(36.0, 36.0), Sense::hover());
            draw_icon(ui.painter(), ir, Icon::Clapperboard, p.accent_text);
            ui.add_space(10.0);
            ui.label(
                RichText::new(if storyboards.is_empty() {
                    s.sb_empty_desc
                } else {
                    s.media_no_results
                })
                .font(font_body(13.5))
                .color(p.text_secondary),
            );
        });
        if storyboards.is_empty() {
            ui.add_space(20.);
            ui.horizontal_wrapped(|ui| templates(ui, p, s, actions, false));
        }
        return;
    }

    let gap = 14.0_f32;
    let avail_w = ui.available_width().max(240.0);
    let cols = ((avail_w + gap) / 270.0).floor().clamp(1.0, 4.0) as usize;
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).max(180.0);
    let card_h = 152.0_f32;

    egui::ScrollArea::vertical()
        .id_salt("sb_library_grid_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for row_chunk in items.chunks(cols) {
                ui.horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = gap;
                    for sb in row_chunk {
                        let summary = state
                            .library_cache
                            .get(&sb.path)
                            .and_then(|(_, sum)| sum.as_ref());
                        let card_ctx = LibraryCardCtx {
                            lang,
                            s,
                            sb,
                            summary,
                            size: vec2(card_w, card_h),
                        };
                        render_library_card(ui, p, &card_ctx, actions);
                    }
                });
                ui.add_space(gap);
            }
            ui.add_space(16.0);
        });
}

struct LibraryCardCtx<'a> {
    lang: Lang,
    s: &'a Strings,
    sb: &'a CollectionMeta,
    summary: Option<&'a StoryboardCardSummary>,
    size: Vec2,
}

fn render_library_card(
    ui: &mut Ui,
    p: &ThemePalette,
    card: &LibraryCardCtx<'_>,
    actions: &mut Vec<UiAction>,
) {
    let lang = card.lang;
    let s = card.s;
    let sb = card.sb;
    let summary = card.summary;
    let size = card.size;
    let est_rect = Rect::from_min_size(ui.next_widget_position(), size);
    let is_hovered = ui.rect_contains_pointer(est_rect);
    let hov_t = anim_bool_eased(
        ui.ctx(),
        ui.make_persistent_id(("sb_lib_card", &sb.path)),
        is_hovered,
        0.12,
    );
    let bg = lerp_color(p.bg_elevated, p.bg_hover, hov_t);
    let stroke_col = lerp_color(p.border_subtle, with_alpha(p.accent, 0.50), hov_t);

    let mut action_clicked = false;
    let frame_resp = egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, stroke_col))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(14, 12))
        .show(ui, |ui| {
            let inner_w = (size.x - 28.0).max(120.0);
            let inner_h = (size.y - 24.0).max(96.0);
            let (inner, _) = ui.allocate_exact_size(vec2(inner_w, inner_h), Sense::hover());

            let mut title_width = inner.width();
            if let Some(sum) = summary {
                let mut x = inner.right();
                let mut badge = |label: &str, color: Color32| {
                    let galley =
                        ui.painter()
                            .layout_no_wrap(label.to_owned(), font_medium(10.5), color);
                    let size = galley.size() + vec2(10., 4.);
                    x -= size.x;
                    let rect = Rect::from_min_size(pos2(x, inner.top()), size);
                    ui.painter().rect_filled(rect, 7, with_alpha(color, 0.13));
                    ui.painter().galley(rect.min + vec2(5., 2.), galley, color);
                    x -= 5.;
                };
                if sum.linked_md_path.is_some() {
                    badge("⇄ MD", p.accent_text);
                }
                badge(
                    s.sb_stages[sum.stage as usize],
                    super::stage_color(p, sum.stage),
                );
                title_width = (x - inner.left()).max(1.);
            }
            let title_g = ui.painter().layout(
                sb.title.clone(),
                font_semibold(14.5),
                p.text_primary,
                inner.width(),
            );
            ui.painter()
                .with_clip_rect(Rect::from_min_size(inner.min, vec2(title_width, 20.0)))
                .galley(inner.min, title_g, p.text_primary);

            let bar_r = Rect::from_min_size(
                pos2(inner.left(), inner.top() + 28.0),
                vec2(inner.width(), 5.0),
            );
            ui.painter()
                .rect_filled(bar_r, CornerRadius::same(2), p.bg_sidebar);
            if let Some(sum) = summary {
                if !sum.rhythm.is_empty() {
                    let total_w: f32 = sum
                        .rhythm
                        .iter()
                        .map(|(_, d)| *d as f32)
                        .sum::<f32>()
                        .max(1.0);
                    let seg_gap = 1.5_f32;
                    let usable = (bar_r.width()
                        - seg_gap * (sum.rhythm.len().saturating_sub(1)) as f32)
                        .max(8.0);
                    let mut x = bar_r.left();
                    for (i, (kind, dur)) in sum.rhythm.iter().enumerate() {
                        let sw = if i + 1 == sum.rhythm.len() {
                            (bar_r.right() - x).max(3.0)
                        } else {
                            (usable * (*dur as f32 / total_w)).max(3.0)
                        };
                        let sr =
                            Rect::from_min_size(pos2(x, bar_r.top()), vec2(sw, bar_r.height()));
                        ui.painter().rect_filled(
                            sr,
                            CornerRadius::same(2),
                            shot_kind_color(p, *kind),
                        );
                        x = sr.right() + seg_gap;
                    }
                }
            }

            let preview_txt = summary
                .map(|sum| sum.preview.as_str())
                .filter(|t| !t.is_empty())
                .unwrap_or(&sb.excerpt);
            if !preview_txt.is_empty() {
                let prev_r = Rect::from_min_max(
                    pos2(inner.left(), bar_r.bottom() + 10.0),
                    pos2(inner.right(), bar_r.bottom() + 43.),
                );
                let prev_g = ui.painter().layout(
                    preview_txt.to_string(),
                    font_body(12.5),
                    p.text_secondary,
                    prev_r.width(),
                );
                ui.painter()
                    .with_clip_rect(prev_r)
                    .galley(prev_r.min, prev_g, p.text_secondary);
            }

            let total_sec = summary.map(|s| s.total_sec).unwrap_or(0);
            let scene_cnt = summary.map(|s| s.scene_count).unwrap_or(sb.item_count);
            let mut duration = format_duration_mmss(total_sec);
            let mut progress = String::new();
            if let Some(sum) = summary {
                if sum.target_sec > 0 {
                    duration.push_str(&format!(" / {}", format_duration_mmss(sum.target_sec)));
                }
                if sum.shots_total > 0 {
                    progress = format!(" · ✓ {}/{}", sum.shots_done, sum.shots_total);
                }
            }
            let footer_txt = format!(
                "{duration} · {}{progress}",
                format_scenes_count(scene_cnt, lang)
            );
            ui.painter().text(
                pos2(inner.left(), inner.bottom() - 30.0),
                egui::Align2::LEFT_CENTER,
                footer_txt,
                font_medium(11.5),
                p.text_muted,
            );

            if hov_t > 0.15 || is_hovered {
                let act_r = Rect::from_min_max(
                    pos2(inner.right() - 52.0, inner.bottom() - 20.0),
                    pos2(inner.right(), inner.bottom()),
                );
                let mut act_ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(act_r)
                        .layout(Layout::left_to_right(Align::Center)),
                );
                act_ui.spacing_mut().item_spacing.x = 2.0;
                if icon_button(&mut act_ui, p, Icon::Trash, s.sb_ctx_delete, false).clicked() {
                    actions.push(StoryboardAction::DeleteStoryboard(sb.path.clone()).into());
                    action_clicked = true;
                }
                if icon_button(&mut act_ui, p, Icon::Copy, s.sb_ctx_duplicate, false).clicked() {
                    actions.push(StoryboardAction::DuplicateStoryboard(sb.path.clone()).into());
                    action_clicked = true;
                }
            }
        });

    let resp = ui.interact(
        frame_resp.response.rect,
        ui.make_persistent_id(("sb_lib_card_hit", &sb.path)),
        Sense::click(),
    );
    resp.context_menu(|ui| {
        if ui.button(s.sb_ctx_open).clicked() {
            actions.push(StoryboardAction::OpenStoryboard(sb.path.clone()).into());
            ui.close();
        }
        if ui.button(s.sb_ctx_duplicate).clicked() {
            actions.push(StoryboardAction::DuplicateStoryboard(sb.path.clone()).into());
            ui.close();
        }
        if ui.button(s.sb_ctx_delete).clicked() {
            actions.push(StoryboardAction::DeleteStoryboard(sb.path.clone()).into());
            ui.close();
        }
    });

    if !action_clicked && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        actions.push(StoryboardAction::OpenStoryboard(sb.path.clone()).into());
    }
}
