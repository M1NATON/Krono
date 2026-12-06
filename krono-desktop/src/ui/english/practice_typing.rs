use super::practice::render_rating_buttons;
use super::state::{EnglishHubState, PracticeFilter};
use crate::i18n::{strings, Lang};
use crate::ui::components::hairline_h;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::{EnglishAction, UiAction};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, CursorIcon, Key, Layout, Margin, RichText, Stroke, Ui,
};
use krono_core::english::{check_typing_answer, ReviewRating, TypingCharStatus, VocabEntry};

pub(super) fn render_typing_body(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
    entry: &VocabEntry,
    expected: &str,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    if state.typing_hint_chars > 0 {
        let hint: String = expected
            .chars()
            .enumerate()
            .map(|(i, c)| {
                if c.is_whitespace() || i < state.typing_hint_chars {
                    c
                } else {
                    '·'
                }
            })
            .collect();
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new(hint)
                    .font(font_medium(14.0))
                    .color(p.text_muted),
            );
        });
        ui.add_space(6.0);
    }

    let edit_resp = ui.add(
        egui::TextEdit::singleline(&mut state.typing_input)
            .hint_text(s.eng_typing_placeholder)
            .desired_width(f32::INFINITY)
            .margin(Margin::symmetric(12, 9)),
    );
    if state.focus_typing_input {
        edit_resp.request_focus();
        state.focus_typing_input = false;
    }
    let enter_pressed = (edit_resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)))
        || (!ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(Key::Enter)));

    ui.add_space(10.0);
    ui.horizontal(|ui| {
        let hint_btn = egui::Button::new(
            RichText::new(s.eng_typing_hint_btn)
                .font(font_medium(12.0))
                .color(p.text_secondary),
        )
        .fill(p.bg_canvas)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(7))
        .min_size(vec2(92.0, 30.0));
        if ui
            .add(hint_btn)
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            state.typing_hint_chars = state.typing_hint_chars.saturating_add(1);
        }

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if state.typing_checked.as_ref().is_some_and(|c| c.is_exact) {
                let next_btn = egui::Button::new(
                    RichText::new(s.eng_typing_next_btn)
                        .font(font_medium(12.5))
                        .color(Color32::WHITE),
                )
                .fill(p.success)
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(128.0, 30.0));
                if ui
                    .add(next_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                    || enter_pressed
                {
                    state.reset_practice_card();
                    state.practice_cursor_id = None;
                    if state.free_practice || state.practice_filter != PracticeFilter::DueSrs {
                        state.free_practice_pos = state.free_practice_pos.saturating_add(1);
                    }
                    actions.push(
                        EnglishAction::RateWord {
                            id: entry.id.clone(),
                            rating: ReviewRating::Good,
                        }
                        .into(),
                    );
                }
            } else {
                let check_btn = egui::Button::new(
                    RichText::new(s.eng_typing_check_btn)
                        .font(font_medium(12.5))
                        .color(Color32::WHITE),
                )
                .fill(p.accent)
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(112.0, 30.0));
                if ui
                    .add(check_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                    || enter_pressed
                {
                    state.typing_checked = Some(check_typing_answer(expected, &state.typing_input));
                }
            }
        });
    });

    if let Some(ref checked) = state.typing_checked.clone() {
        ui.add_space(12.0);
        hairline_h(ui, p);
        ui.add_space(10.0);
        if checked.is_exact {
            ui.label(
                RichText::new(s.eng_typing_exact)
                    .font(font_medium(13.0))
                    .color(p.success),
            );
        } else {
            ui.label(
                RichText::new(s.eng_typing_typo)
                    .font(font_medium(12.5))
                    .color(p.warning),
            );
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                for (ch, st) in &checked.diffs {
                    let color = match st {
                        TypingCharStatus::Correct => p.success,
                        TypingCharStatus::Wrong | TypingCharStatus::Extra => p.danger,
                        TypingCharStatus::Missing => p.text_muted,
                    };
                    let shown = if *st == TypingCharStatus::Missing {
                        '_'
                    } else {
                        *ch
                    };
                    ui.label(
                        RichText::new(shown.to_string())
                            .font(font_semibold(16.0))
                            .color(color),
                    );
                }
            });
            ui.add_space(4.0);
            ui.label(
                RichText::new(expected)
                    .font(font_medium(14.0))
                    .color(p.text_primary),
            );
            ui.add_space(10.0);
            let no_kb = !ui.ctx().egui_wants_keyboard_input();
            render_rating_buttons(ui, p, lang, state, entry, no_kb, actions);
        }
        if !entry.example_en.is_empty() {
            ui.add_space(6.0);
            ui.label(
                RichText::new(&entry.example_en)
                    .font(font_body(12.5))
                    .color(p.text_secondary),
            );
        }
        if !entry.example_ru.is_empty() {
            ui.label(
                RichText::new(&entry.example_ru)
                    .font(font_body(12.0))
                    .color(p.text_muted),
            );
        }
    }
}

pub(super) fn render_segmented<T: Copy + PartialEq>(
    ui: &mut Ui,
    p: &ThemePalette,
    items: &[(T, &str)],
    current: &mut T,
) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::same(2))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                ui.spacing_mut().button_padding = vec2(10.0, 4.0);
                for &(val, lbl) in items {
                    let active = *current == val;
                    let btn = egui::Button::new(RichText::new(lbl).font(font_medium(12.0)).color(
                        if active {
                            p.accent_text
                        } else {
                            p.text_secondary
                        },
                    ))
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
                        && *current != val
                    {
                        *current = val;
                        changed = true;
                    }
                }
            });
        });
    changed
}

pub(super) fn render_queue_filter(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
) {
    let s = strings(lang);
    let mut tags: Vec<String> = state
        .doc
        .entries
        .iter()
        .map(|e| e.tag.trim().to_string())
        .filter(|t| !t.is_empty())
        .collect();
    tags.sort();
    tags.dedup();

    let current_label = match &state.practice_filter {
        PracticeFilter::DueSrs => s.eng_filter_srs.to_string(),
        PracticeFilter::PhrasesOnly => s.eng_filter_phrases.to_string(),
        PracticeFilter::HardWords => s.eng_filter_hard.to_string(),
        PracticeFilter::ByTag(t) => format!("{} {t}", s.eng_filter_tag_prefix),
    };

    egui::ComboBox::from_id_salt("eng_practice_filter")
        .selected_text(
            RichText::new(current_label)
                .font(font_medium(12.0))
                .color(p.text_primary),
        )
        .show_ui(ui, |ui| {
            let mut pick = |next: PracticeFilter, lbl: &str| {
                if ui
                    .selectable_label(state.practice_filter == next, lbl)
                    .clicked()
                {
                    state.practice_filter = next;
                    state.practice_finished_early = false;
                    state.free_practice = false;
                    state.free_practice_pos = 0;
                    state.practice_cursor_id = None;
                    state.reset_practice_card();
                }
            };
            pick(PracticeFilter::DueSrs, s.eng_filter_srs);
            pick(PracticeFilter::PhrasesOnly, s.eng_filter_phrases);
            pick(PracticeFilter::HardWords, s.eng_filter_hard);
            for tag in tags {
                let lbl = format!("{} {tag}", s.eng_filter_tag_prefix);
                pick(PracticeFilter::ByTag(tag), &lbl);
            }
        });
}

pub(super) fn render_all_done(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let has_entries = !state.doc.entries.is_empty();
    let paused = state.practice_finished_early;
    let empty_filter = has_entries && !paused && state.practice_filter != PracticeFilter::DueSrs;
    let phrases_mode = state.practice_filter == PracticeFilter::PhrasesOnly;
    let block_w = ui.available_width().clamp(300.0, 560.0);
    ui.add_space(28.0);
    ui.vertical_centered(|ui| {
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(14))
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                ui.set_width(block_w - 48.0);
                ui.vertical_centered(|ui| {
                    let title = if !has_entries {
                        s.eng_vocab_empty_title
                    } else if empty_filter {
                        s.eng_empty_filter_title
                    } else {
                        s.eng_practice_done_title
                    };
                    ui.label(
                        RichText::new(title)
                            .font(font_semibold(18.0))
                            .color(p.text_primary),
                    );
                    ui.add_space(6.0);
                    let desc = if paused {
                        s.eng_session_paused_desc
                    } else if empty_filter {
                        s.eng_empty_filter_desc
                    } else {
                        s.eng_practice_done_desc
                    };
                    ui.label(
                        RichText::new(desc)
                            .font(font_body(13.0))
                            .color(p.text_secondary),
                    );
                    if state.session_reviewed > 0 && !empty_filter {
                        ui.add_space(8.0);
                        let acc = (state.session_correct as f32 / state.session_reviewed as f32
                            * 100.0)
                            .round() as u32;
                        ui.label(
                            RichText::new(format!(
                                "{} {} · {} {acc}%",
                                s.eng_session_summary,
                                state.session_reviewed,
                                s.eng_session_accuracy
                            ))
                            .font(font_medium(12.5))
                            .color(p.accent_text),
                        );
                    }
                    ui.add_space(16.0);
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                        let action_btn = |ui: &mut Ui, label: &str, primary: bool| {
                            let btn = egui::Button::new(
                                RichText::new(label)
                                    .font(font_medium(12.5))
                                    .color(if primary {
                                        Color32::WHITE
                                    } else {
                                        p.text_primary
                                    }),
                            )
                            .fill(if primary { p.accent } else { p.bg_canvas })
                            .stroke(if primary {
                                Stroke::NONE
                            } else {
                                Stroke::new(1.0, p.border_subtle)
                            })
                            .corner_radius(CornerRadius::same(8))
                            .min_size(vec2(0.0, 32.0));
                            ui.add(btn)
                                .on_hover_cursor(CursorIcon::PointingHand)
                                .clicked()
                        };

                        if paused && action_btn(ui, s.eng_resume_session_btn, true) {
                            state.practice_finished_early = false;
                            state.reset_practice_card();
                        }
                        if empty_filter && action_btn(ui, s.eng_reset_filters_btn, true) {
                            state.practice_filter = PracticeFilter::DueSrs;
                            state.free_practice = false;
                            state.free_practice_pos = 0;
                            state.practice_cursor_id = None;
                            state.reset_practice_card();
                        }
                        if phrases_mode {
                            if action_btn(ui, s.eng_take_5_phrases_btn, false) {
                                actions.push(
                                    EnglishAction::TakeFromPack {
                                        pack_id: "phrases_200".into(),
                                        count: 5,
                                    }
                                    .into(),
                                );
                            }
                        } else {
                            if action_btn(ui, s.eng_take_5_new_btn, !paused && !empty_filter) {
                                state.practice_filter = PracticeFilter::DueSrs;
                                actions.push(EnglishAction::TakeNextNewWords(5).into());
                            }
                            if action_btn(ui, s.eng_take_5_phrases_btn, false) {
                                state.practice_filter = PracticeFilter::PhrasesOnly;
                                actions.push(
                                    EnglishAction::TakeFromPack {
                                        pack_id: "phrases_200".into(),
                                        count: 5,
                                    }
                                    .into(),
                                );
                            }
                        }
                        if !paused
                            && has_entries
                            && !phrases_mode
                            && !empty_filter
                            && action_btn(ui, s.eng_practice_anyway_btn, false)
                        {
                            state.practice_filter = PracticeFilter::DueSrs;
                            state.free_practice = true;
                            state.free_practice_pos = 0;
                            state.practice_cursor_id = None;
                            state.reset_practice_card();
                        }
                        if action_btn(ui, s.eng_open_packs_btn, false) {
                            state.packs_open = true;
                        }
                    });
                });
            });
    });
}
