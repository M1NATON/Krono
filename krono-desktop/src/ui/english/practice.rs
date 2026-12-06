use super::practice_typing::{render_all_done, render_queue_filter, render_segmented};
use super::state::{EnglishHubState, EnglishTab, PracticeDirection, PracticeFilter, PracticeMode};
use crate::i18n::{strings, Lang};
use crate::ui::components::{hairline_h, icon_button};
use crate::ui::icons::Icon;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::{EnglishAction, UiAction};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, CursorIcon, Key, Layout, Margin, RichText, Sense,
    Stroke, Ui,
};
use krono_core::english::{
    due_entries, preview_review_interval_days, today_epoch_day, ReviewRating, VocabEntry,
    WordStatus,
};

pub(super) fn render_practice(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let today = today_epoch_day();
    let mut due_indices = due_entries(&state.doc, today);

    // Top controls: mode toggle + direction toggle + queue filter + undo/finish
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(10.0, 6.0);
        if render_segmented(
            ui,
            p,
            &[
                (PracticeMode::Flashcards, s.eng_mode_flashcards),
                (PracticeMode::Typing, s.eng_mode_typing),
            ],
            &mut state.practice_mode,
        ) {
            state.reset_practice_card();
        }
        if render_segmented(
            ui,
            p,
            &[
                (PracticeDirection::EnToRu, "EN → RU"),
                (PracticeDirection::RuToEn, "RU → EN"),
            ],
            &mut state.practice_dir,
        ) {
            state.reset_practice_card();
        }
        render_queue_filter(ui, p, lang, state);

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if !state.practice_finished_early && !state.doc.entries.is_empty() {
                let finish_btn = egui::Button::new(
                    RichText::new(s.eng_finish_session_btn)
                        .font(font_medium(12.0))
                        .color(p.text_secondary),
                )
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(0.0, 28.0));
                if ui
                    .add(finish_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    state.practice_finished_early = true;
                    state.reset_practice_card();
                }
            }

            if state.last_review_undo.is_some() {
                let undo_btn = egui::Button::new(
                    RichText::new(s.eng_undo_btn)
                        .font(font_medium(12.0))
                        .color(p.text_primary),
                )
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(0.0, 28.0));
                let resp = ui.add(undo_btn).on_hover_cursor(CursorIcon::PointingHand);
                if resp.clicked() {
                    actions.push(EnglishAction::UndoLastReview.into());
                }
            }

            if state.practice_filter == PracticeFilter::DueSrs
                && due_indices.is_empty()
                && state.free_practice
                && !state.doc.entries.is_empty()
            {
                let exit_btn = egui::Button::new(
                    RichText::new(format!("{} ×", s.eng_free_practice_badge))
                        .font(font_medium(11.5))
                        .color(p.accent_text),
                )
                .fill(p.accent_soft)
                .stroke(Stroke::NONE)
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(0.0, 28.0));
                if ui
                    .add(exit_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    state.free_practice = false;
                    state.practice_cursor_id = None;
                    state.reset_practice_card();
                }
            }
        });
    });

    ui.add_space(10.0);
    hairline_h(ui, p);
    ui.add_space(16.0);

    if state.practice_finished_early {
        render_all_done(ui, p, lang, state, actions);
        return;
    }

    let active_queue: Vec<usize> = match &state.practice_filter {
        PracticeFilter::DueSrs => {
            if !due_indices.is_empty() {
                state.free_practice = false;
                // Re-insert an "Again"-rated card 2 slots later so it returns in the same session.
                if due_indices.len() > 1
                    && state.last_rated_id.as_deref()
                        == Some(state.doc.entries[due_indices[0]].id.as_str())
                {
                    let first = due_indices.remove(0);
                    let pos = 2.min(due_indices.len());
                    due_indices.insert(pos, first);
                }
                due_indices
            } else if state.free_practice && !state.doc.entries.is_empty() {
                let len = state.doc.entries.len();
                let start = state.free_practice_pos % len;
                (0..len).map(|offset| (start + offset) % len).collect()
            } else {
                render_all_done(ui, p, lang, state, actions);
                return;
            }
        }
        PracticeFilter::PhrasesOnly => {
            let list: Vec<usize> = state
                .doc
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.tag.eq_ignore_ascii_case("phrase") || e.en.contains(' '))
                .map(|(i, _)| i)
                .collect();
            if list.is_empty() {
                render_all_done(ui, p, lang, state, actions);
                return;
            }
            let len = list.len();
            let start = state.free_practice_pos % len;
            (0..len).map(|off| list[(start + off) % len]).collect()
        }
        PracticeFilter::HardWords => {
            let list: Vec<usize> = state
                .doc
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.ease < 2.3 || (e.status == WordStatus::Learning && e.reps == 0))
                .map(|(i, _)| i)
                .collect();
            if list.is_empty() {
                render_all_done(ui, p, lang, state, actions);
                return;
            }
            let len = list.len();
            let start = state.free_practice_pos % len;
            (0..len).map(|off| list[(start + off) % len]).collect()
        }
        PracticeFilter::ByTag(tag) => {
            let list: Vec<usize> = state
                .doc
                .entries
                .iter()
                .enumerate()
                .filter(|(_, e)| e.tag.eq_ignore_ascii_case(tag))
                .map(|(i, _)| i)
                .collect();
            if list.is_empty() {
                render_all_done(ui, p, lang, state, actions);
                return;
            }
            let len = list.len();
            let start = state.free_practice_pos % len;
            (0..len).map(|off| list[(start + off) % len]).collect()
        }
    };

    let cur_idx = state
        .practice_cursor_id
        .as_deref()
        .and_then(|id| {
            active_queue
                .iter()
                .copied()
                .find(|&i| state.doc.entries[i].id == id)
        })
        .unwrap_or(active_queue[0]);
    let entry = state.doc.entries[cur_idx].clone();
    if state.practice_cursor_id.as_deref() != Some(entry.id.as_str()) {
        state.practice_cursor_id = Some(entry.id.clone());
        state.reset_practice_card();
    }

    let (prompt, answer) = match state.practice_dir {
        PracticeDirection::EnToRu => (entry.en.as_str(), entry.ru.as_str()),
        PracticeDirection::RuToEn => (entry.ru.as_str(), entry.en.as_str()),
    };

    let (progress_done, progress_total) =
        if state.practice_filter == PracticeFilter::DueSrs && !state.free_practice {
            let total = state.session_reviewed as usize + active_queue.len();
            let done = (state.session_reviewed as usize + 1).min(total.max(1));
            (done, total.max(1))
        } else {
            let total = active_queue.len().max(1);
            let done = (state.free_practice_pos % total) + 1;
            (done, total)
        };
    let progress_frac = (progress_done as f32 / progress_total as f32).clamp(0.0, 1.0);

    let card_w = ui.available_width().clamp(320.0, 660.0);
    ui.vertical_centered(|ui| {
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                ui.set_width(card_w - 48.0);

                let (pbar_r, _) = ui.allocate_exact_size(vec2(card_w - 48.0, 3.0), Sense::hover());
                ui.painter()
                    .rect_filled(pbar_r, CornerRadius::same(2), p.bg_canvas);
                let fill_r = egui::Rect::from_min_size(
                    pbar_r.min,
                    vec2((pbar_r.width() * progress_frac).max(4.0), pbar_r.height()),
                );
                ui.painter()
                    .rect_filled(fill_r, CornerRadius::same(2), p.accent);
                ui.add_space(10.0);

                ui.horizontal(|ui| {
                    if !entry.tag.is_empty() {
                        egui::Frame::NONE
                            .fill(p.accent_soft)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(8, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&entry.tag)
                                        .font(font_medium(11.0))
                                        .color(p.accent_text),
                                );
                            });
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        if icon_button(ui, p, Icon::Edit, s.eng_edit_card_tooltip, false).clicked()
                        {
                            state.editing_id = Some(entry.id.clone());
                            state.edit_en = entry.en.clone();
                            state.edit_ru = entry.ru.clone();
                            state.edit_example_en = entry.example_en.clone();
                            state.edit_example_ru = entry.example_ru.clone();
                            state.edit_tag = entry.tag.clone();
                            actions.push(EnglishAction::SelectTab(EnglishTab::Vocab).into());
                        }
                        ui.label(
                            RichText::new(format!("{progress_done} / {progress_total}"))
                                .font(font_medium(11.5))
                                .color(p.text_muted),
                        );
                    });
                });

                ui.add_space(16.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(prompt)
                            .font(font_semibold(26.0))
                            .color(p.text_primary),
                    );
                });
                ui.add_space(16.0);

                match state.practice_mode {
                    PracticeMode::Flashcards => {
                        render_flashcard_body(ui, p, lang, state, &entry, answer, actions);
                    }
                    PracticeMode::Typing => {
                        super::practice_typing::render_typing_body(
                            ui, p, lang, state, &entry, answer, actions,
                        );
                    }
                }
            });
    });
}

fn render_flashcard_body(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
    entry: &VocabEntry,
    answer: &str,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let no_kb = !ui.ctx().egui_wants_keyboard_input();

    if !state.card_revealed {
        ui.vertical_centered(|ui| {
            let btn = egui::Button::new(
                RichText::new(format!("{} [Space]", s.eng_show_answer))
                    .font(font_medium(13.0))
                    .color(Color32::WHITE),
            )
            .fill(p.accent)
            .corner_radius(CornerRadius::same(8))
            .min_size(vec2(210.0, 36.0));
            if ui
                .add(btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
                || (no_kb && ui.input(|i| i.key_pressed(Key::Space)))
            {
                state.card_revealed = true;
            }
        });
        return;
    }

    hairline_h(ui, p);
    ui.add_space(12.0);
    ui.vertical_centered(|ui| {
        ui.label(
            RichText::new(answer)
                .font(font_semibold(20.0))
                .color(p.accent_text),
        );
        if !entry.example_en.is_empty() {
            ui.add_space(8.0);
            ui.label(
                RichText::new(&entry.example_en)
                    .font(font_body(13.5))
                    .color(p.text_primary),
            );
        }
        if !entry.example_ru.is_empty() {
            ui.label(
                RichText::new(&entry.example_ru)
                    .font(font_body(12.5))
                    .color(p.text_secondary),
            );
        }
    });

    ui.add_space(18.0);
    render_rating_buttons(ui, p, lang, state, entry, no_kb, actions);
}

pub(super) fn render_rating_buttons(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
    entry: &VocabEntry,
    allow_hotkeys: bool,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let specs = [
        (
            ReviewRating::Again,
            s.eng_rate_again,
            p.danger,
            Key::Num1,
            "1",
        ),
        (
            ReviewRating::Hard,
            s.eng_rate_hard,
            p.warning,
            Key::Num2,
            "2",
        ),
        (
            ReviewRating::Good,
            s.eng_rate_good,
            p.accent,
            Key::Num3,
            "3",
        ),
        (
            ReviewRating::Easy,
            s.eng_rate_easy,
            p.success,
            Key::Num4,
            "4",
        ),
    ];

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let btn_w = ((ui.available_width() - 24.0) / 4.0).clamp(96.0, 145.0);
        for (rating, label, col, key, key_lbl) in specs {
            let days = preview_review_interval_days(entry, rating);
            let interval_lbl = if days == 0 {
                s.eng_rate_now.to_string()
            } else {
                s.eng_rate_days_short.replace("{}", &days.to_string())
            };
            let full_lbl = format!("{label} ({interval_lbl}) · [{key_lbl}]");
            let btn = egui::Button::new(RichText::new(full_lbl).font(font_medium(11.5)).color(col))
                .fill(p.bg_canvas)
                .stroke(Stroke::new(1.0, col))
                .corner_radius(CornerRadius::same(8))
                .min_size(vec2(btn_w, 36.0));
            let hotkey = allow_hotkeys && ui.input(|i| i.key_pressed(key));
            if ui
                .add(btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
                || hotkey
            {
                state.reset_practice_card();
                state.practice_cursor_id = None;
                if state.free_practice || state.practice_filter != PracticeFilter::DueSrs {
                    state.free_practice_pos = state.free_practice_pos.saturating_add(1);
                }
                actions.push(
                    EnglishAction::RateWord {
                        id: entry.id.clone(),
                        rating,
                    }
                    .into(),
                );
            }
        }
    });
}
