use super::lessons_preview::{clean_markdown_preview, format_epoch_ymd};
use super::state::{EnglishHubState, LessonsSort};
use crate::i18n::{strings, Lang};
use crate::storage::vault::read_note;
use crate::ui::components::{hairline_h, icon_button, styled_text_input};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, lerp_color, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::{EnglishAction, UiAction};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Margin, RichText, Sense, Stroke,
    Ui,
};
use krono_core::english::extract_vocab_from_markdown;
use krono_core::note::NoteMeta;
use std::collections::HashSet;
use std::path::Path;

pub(super) fn render_lessons(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    vault_dir: &Path,
    state: &mut EnglishHubState,
    notes: &[NoteMeta],
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let prefix = format!("{}/", state.base_dir.trim_end_matches('/'))
        .replace('\\', "/")
        .to_lowercase();

    // Header controls (search + sort + "+ New lesson")
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
        let search_w = (ui.available_width() * 0.34).clamp(160.0, 280.0);
        styled_text_input(
            ui,
            p,
            &mut state.lessons_query,
            s.eng_lessons_search_hint,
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
                        (LessonsSort::ByDate, s.sb_sort_date),
                        (LessonsSort::ByTitle, s.sb_sort_title),
                    ] {
                        let active = state.lessons_sort == sort_val;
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
                            state.lessons_sort = sort_val;
                        }
                    }
                });
            });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let new_btn = egui::Button::new(
                RichText::new(s.eng_lessons_new_btn)
                    .font(font_medium(12.5))
                    .color(Color32::WHITE),
            )
            .fill(p.accent)
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(124.0, 30.0));
            if ui
                .add(new_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(EnglishAction::CreateLesson.into());
            }
        });
    });

    ui.add_space(8.0);
    hairline_h(ui, p);
    ui.add_space(10.0);

    let q = state.lessons_query.trim().to_lowercase();
    let mut matching: Vec<&NoteMeta> = notes
        .iter()
        .filter(|n| {
            let norm = n.path.replace('\\', "/").to_lowercase();
            norm.starts_with(&prefix)
        })
        .filter(|n| {
            q.is_empty()
                || n.title.to_lowercase().contains(&q)
                || n.excerpt.to_lowercase().contains(&q)
                || n.tags.iter().any(|t| t.to_lowercase().contains(&q))
        })
        .collect();

    match state.lessons_sort {
        LessonsSort::ByDate => matching.sort_by_key(|a| std::cmp::Reverse(a.modified)),
        LessonsSort::ByTitle => matching.sort_by(|a, b| {
            a.title
                .to_lowercase()
                .cmp(&b.title.to_lowercase())
                .then_with(|| a.path.cmp(&b.path))
        }),
    }

    if matching.is_empty() {
        ui.add_space(28.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(s.eng_lessons_empty)
                    .font(font_body(13.5))
                    .color(p.text_muted),
            );
        });
        return;
    }

    let known_keys: HashSet<String> = state
        .doc
        .entries
        .iter()
        .map(|e| e.en.trim().to_lowercase())
        .collect();
    let new_counts: std::collections::HashMap<String, usize> = matching
        .iter()
        .map(|n| {
            let needs_read = state
                .lesson_vocab_cache
                .get(&n.path)
                .is_none_or(|(m, _)| *m != n.modified);
            if needs_read {
                let rows = read_note(vault_dir, &n.path)
                    .map(|(doc, _, _)| extract_vocab_from_markdown(&doc.body))
                    .unwrap_or_default();
                state
                    .lesson_vocab_cache
                    .insert(n.path.clone(), (n.modified, rows));
            }
            let cnt = state
                .lesson_vocab_cache
                .get(&n.path)
                .map(|(_, rows)| {
                    rows.iter()
                        .filter(|r| !known_keys.contains(&r.en.trim().to_lowercase()))
                        .count()
                })
                .unwrap_or(0);
            (n.path.clone(), cnt)
        })
        .collect();

    let pinned: Vec<&NoteMeta> = matching.iter().copied().filter(|n| n.pinned).collect();
    let regular: Vec<&NoteMeta> = matching.iter().copied().filter(|n| !n.pinned).collect();

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if !pinned.is_empty() {
                ui.label(
                    RichText::new(s.eng_lessons_pinned)
                        .font(font_semibold(12.5))
                        .color(p.text_secondary),
                );
                ui.add_space(6.0);
                render_lessons_grid(ui, p, lang, &pinned, &new_counts, actions);
                ui.add_space(14.0);
            }
            if !regular.is_empty() {
                if !pinned.is_empty() {
                    ui.label(
                        RichText::new(s.eng_lessons_all)
                            .font(font_semibold(12.5))
                            .color(p.text_secondary),
                    );
                    ui.add_space(6.0);
                }
                render_lessons_grid(ui, p, lang, &regular, &new_counts, actions);
            }
        });
}

fn render_lessons_grid(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    items: &[&NoteMeta],
    new_counts: &std::collections::HashMap<String, usize>,
    actions: &mut Vec<UiAction>,
) {
    let gap = 12.0;
    let avail_w = ui.available_width().max(240.0);
    let cols = if avail_w >= 740.0 {
        3
    } else if avail_w >= 440.0 {
        2
    } else {
        1
    };
    let card_w = ((avail_w - gap * (cols as f32 - 1.0)) / cols as f32).floor();

    for row in items.chunks(cols) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for note in row {
                let cnt = new_counts.get(&note.path).copied().unwrap_or(0);
                render_lesson_card(ui, p, note, card_w, lang, cnt, actions);
            }
        });
        ui.add_space(gap);
    }
}

fn render_lesson_card(
    ui: &mut Ui,
    p: &ThemePalette,
    note: &NoteMeta,
    card_w: f32,
    lang: Lang,
    new_vocab_count: usize,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let card_h = 156.0;
    let pointer_pos = ui.ctx().pointer_latest_pos();
    let card_id = ui.scope_id().with(("eng_lesson", &note.path));
    let prev_rect: Option<egui::Rect> = ui.ctx().data(|d| d.get_temp(card_id));
    let hovered_by_pos = prev_rect
        .zip(pointer_pos)
        .is_some_and(|(r, pos)| r.contains(pos));
    let hover_t = anim_bool_eased(ui.ctx(), card_id.with("h"), hovered_by_pos, 0.14);

    let bg = lerp_color(p.bg_elevated, p.bg_hover, hover_t * 0.65);
    let border = lerp_color(p.border_subtle, with_alpha(p.accent, 0.50), hover_t);

    let frame_resp = egui::Frame::NONE
        .fill(bg)
        .stroke(Stroke::new(1.0, border))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(12))
        .show(ui, |ui| {
            let mut sub_clicked = false;
            ui.set_min_size(vec2(card_w - 24.0, card_h - 24.0));
            ui.set_max_size(vec2(card_w - 24.0, card_h - 24.0));
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    draw_icon(ui.painter(), ir, Icon::Document, p.accent_text);
                    ui.add_space(4.0);
                    let title_w = (ui.available_width() - 28.0).max(60.0);
                    ui.allocate_ui_with_layout(
                        vec2(title_w, 20.0),
                        Layout::left_to_right(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&note.title)
                                        .font(font_semibold(13.5))
                                        .color(p.text_primary),
                                )
                                .truncate(),
                            );
                        },
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, p, Icon::Pin, "", note.pinned).clicked() {
                            sub_clicked = true;
                            actions.push(EnglishAction::TogglePinLesson(note.path.clone()).into());
                        }
                    });
                });

                ui.add_space(6.0);
                let cleaned = clean_markdown_preview(&note.excerpt, 135);
                let preview = if cleaned.is_empty() { "—" } else { &cleaned };
                ui.allocate_ui_with_layout(
                    vec2(card_w - 24.0, 62.0),
                    Layout::top_down(Align::LEFT),
                    |ui| {
                        ui.label(
                            RichText::new(preview)
                                .font(font_body(12.0))
                                .color(p.text_secondary),
                        );
                    },
                );

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let date_lbl = format_epoch_ymd(note.modified);
                    if !date_lbl.is_empty() {
                        ui.label(
                            RichText::new(date_lbl)
                                .font(font_body(11.0))
                                .color(p.text_muted),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if new_vocab_count > 0 {
                            let imp_btn = egui::Button::new(
                                RichText::new(format!(
                                    "+{new_vocab_count} {}",
                                    s.eng_lesson_import_btn
                                ))
                                .font(font_medium(10.5))
                                .color(p.accent_text),
                            )
                            .fill(p.accent_soft)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(5))
                            .min_size(vec2(0.0, 20.0));
                            if ui
                                .add(imp_btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                            {
                                sub_clicked = true;
                                actions.push(
                                    EnglishAction::ImportLessonVocab {
                                        lesson_path: note.path.clone(),
                                        lesson_title: note.title.clone(),
                                    }
                                    .into(),
                                );
                            }
                        }
                        if note.pinned {
                            ui.label(
                                RichText::new(s.eng_lesson_pinned_badge)
                                    .font(font_medium(11.0))
                                    .color(p.accent_text),
                            );
                        }
                    });
                });
            });
            sub_clicked
        });

    let rect = frame_resp.response.rect;
    ui.ctx().data_mut(|d| d.insert_temp(card_id, rect));
    let click_resp = ui
        .interact(rect, card_id.with("click"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    if click_resp.clicked() && !frame_resp.inner {
        actions.push(EnglishAction::OpenLesson(note.path.clone()).into());
    }
}
