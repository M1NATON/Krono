use super::state::{EnglishHubState, VocabFilter, VocabSort};
use crate::i18n::{strings, Lang};
use crate::ui::components::{hairline_h, icon_button, styled_text_input};
use crate::ui::icons::Icon;
use crate::ui::theme::{font_body, font_medium, font_semibold, ThemePalette};
use crate::ui::{EnglishAction, UiAction};
use eframe::egui::{
    self, vec2, Align, Color32, CornerRadius, CursorIcon, Key, Layout, Margin, RichText, Sense,
    Stroke, Ui,
};
use krono_core::english::{is_entry_due, today_epoch_day, VocabEntry, WordStatus};

pub(super) fn render_vocab(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut EnglishHubState,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let today = today_epoch_day();

    // Quick-add row
    egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
                let avail = ui.available_width();
                let w_en = (avail * 0.26).clamp(120.0, 200.0);
                let w_ru = (avail * 0.26).clamp(120.0, 200.0);
                let w_ex = (avail * 0.30).clamp(140.0, 240.0);

                let en_resp = ui.add(
                    egui::TextEdit::singleline(&mut state.quick_en)
                        .hint_text(s.eng_quick_en_hint)
                        .desired_width(w_en),
                );
                if state.focus_quick_en {
                    en_resp.request_focus();
                    state.focus_quick_en = false;
                }
                let ru_resp = ui.add(
                    egui::TextEdit::singleline(&mut state.quick_ru)
                        .hint_text(s.eng_quick_ru_hint)
                        .desired_width(w_ru),
                );
                let ex_resp = ui.add(
                    egui::TextEdit::singleline(&mut state.quick_example)
                        .hint_text(s.eng_quick_ex_hint)
                        .desired_width(w_ex),
                );
                let enter_submit =
                    (en_resp.lost_focus() || ru_resp.lost_focus() || ex_resp.lost_focus())
                        && ui.input(|i| i.key_pressed(Key::Enter));

                let can_add =
                    !state.quick_en.trim().is_empty() && !state.quick_ru.trim().is_empty();
                let add_btn = egui::Button::new(
                    RichText::new("+")
                        .font(font_semibold(14.0))
                        .color(Color32::WHITE),
                )
                .fill(if can_add { p.accent } else { p.bg_hover })
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(32.0, 26.0));
                if ui
                    .add_enabled(can_add, add_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                    || (can_add && enter_submit)
                {
                    actions.push(
                        EnglishAction::AddWord {
                            en: std::mem::take(&mut state.quick_en),
                            ru: std::mem::take(&mut state.quick_ru),
                            example_en: std::mem::take(&mut state.quick_example),
                            example_ru: String::new(),
                            tag: "custom".to_string(),
                        }
                        .into(),
                    );
                }
            });
        });

    ui.add_space(10.0);

    if let Some((_, ref deleted)) = state.last_deleted_word.clone() {
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.warning))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::symmetric(12, 6))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{} {}", s.eng_deleted_banner, deleted.en))
                            .font(font_medium(12.0))
                            .color(p.text_primary),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, p, Icon::Close, s.cancel_btn, false).clicked() {
                            state.last_deleted_word = None;
                        }
                        let undo_btn = egui::Button::new(
                            RichText::new(s.eng_undo_btn)
                                .font(font_medium(11.5))
                                .color(p.accent_text),
                        )
                        .fill(p.accent_soft)
                        .stroke(Stroke::NONE)
                        .corner_radius(CornerRadius::same(6))
                        .min_size(vec2(0.0, 24.0));
                        if ui
                            .add(undo_btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            actions.push(EnglishAction::UndoDeleteWord.into());
                        }
                    });
                });
            });
        ui.add_space(8.0);
    }

    let (mut c_all, mut c_due, mut c_new, mut c_learning, mut c_known, mut c_phrases) =
        (0usize, 0usize, 0usize, 0usize, 0usize, 0usize);
    for e in &state.doc.entries {
        c_all += 1;
        if is_entry_due(e, today) {
            c_due += 1;
        }
        match e.status {
            WordStatus::New => c_new += 1,
            WordStatus::Learning => c_learning += 1,
            WordStatus::Known => c_known += 1,
        }
        if e.tag.eq_ignore_ascii_case("phrase") || e.en.contains(' ') {
            c_phrases += 1;
        }
    }

    // Search + Filter pills + Sort + Packs / Bulk Import
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        let search_w = (ui.available_width() * 0.25).clamp(140.0, 220.0);
        styled_text_input(
            ui,
            p,
            &mut state.vocab_query,
            s.eng_vocab_search_hint,
            false,
            search_w,
        );

        for (flt, lbl, cnt) in [
            (VocabFilter::All, s.eng_filter_all, c_all),
            (VocabFilter::Due, s.eng_filter_due, c_due),
            (VocabFilter::New, s.eng_filter_new, c_new),
            (VocabFilter::Learning, s.eng_filter_learning, c_learning),
            (VocabFilter::Known, s.eng_filter_known, c_known),
            (VocabFilter::Phrases, s.eng_filter_phrases_tab, c_phrases),
        ] {
            let active = state.vocab_filter == flt;
            let btn = egui::Button::new(
                RichText::new(format!("{lbl} ({cnt})"))
                    .font(font_medium(11.5))
                    .color(if active {
                        p.accent_text
                    } else {
                        p.text_secondary
                    }),
            )
            .fill(if active { p.accent_soft } else { p.bg_elevated })
            .stroke(Stroke::new(
                1.0,
                if active { p.accent } else { p.border_subtle },
            ))
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(0.0, 28.0));
            if ui
                .add(btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                state.vocab_filter = flt;
            }
        }

        let sort_lbl = match state.vocab_sort {
            VocabSort::DueFirst => s.eng_sort_due,
            VocabSort::Newest => s.eng_sort_newest,
            VocabSort::Alpha => s.eng_sort_alpha,
            VocabSort::Hardest => s.eng_sort_hardest,
        };
        egui::ComboBox::from_id_salt("eng_vocab_sort")
            .selected_text(
                RichText::new(sort_lbl)
                    .font(font_medium(11.5))
                    .color(p.text_primary),
            )
            .show_ui(ui, |ui| {
                for (sv, sl) in [
                    (VocabSort::DueFirst, s.eng_sort_due),
                    (VocabSort::Newest, s.eng_sort_newest),
                    (VocabSort::Alpha, s.eng_sort_alpha),
                    (VocabSort::Hardest, s.eng_sort_hardest),
                ] {
                    ui.selectable_value(&mut state.vocab_sort, sv, sl);
                }
            });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let packs_btn = egui::Button::new(
                RichText::new(s.eng_open_packs_btn)
                    .font(font_medium(12.0))
                    .color(Color32::WHITE),
            )
            .fill(p.accent)
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(108.0, 28.0));
            if ui
                .add(packs_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                state.packs_open = true;
            }

            let import_btn = egui::Button::new(
                RichText::new(s.eng_import_list_btn)
                    .font(font_medium(12.0))
                    .color(p.text_primary),
            )
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(7))
            .min_size(vec2(118.0, 28.0));
            if ui
                .add(import_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                state.import_open = true;
            }
        });
    });

    ui.add_space(8.0);
    hairline_h(ui, p);
    ui.add_space(8.0);

    let cache_key = vocab_filter_cache_key(state, today);
    if state.vocab_cache_key != cache_key {
        let q = state.vocab_query.trim().to_lowercase();
        let mut indices: Vec<usize> = state
            .doc
            .entries
            .iter()
            .enumerate()
            .filter(|(_, e)| match state.vocab_filter {
                VocabFilter::All => true,
                VocabFilter::Due => is_entry_due(e, today),
                VocabFilter::New => e.status == WordStatus::New,
                VocabFilter::Learning => e.status == WordStatus::Learning,
                VocabFilter::Known => e.status == WordStatus::Known,
                VocabFilter::Phrases => e.tag.eq_ignore_ascii_case("phrase") || e.en.contains(' '),
            })
            .filter(|(_, e)| {
                q.is_empty()
                    || e.en.to_lowercase().contains(&q)
                    || e.ru.to_lowercase().contains(&q)
                    || e.tag.to_lowercase().contains(&q)
            })
            .map(|(i, _)| i)
            .collect();

        match state.vocab_sort {
            VocabSort::DueFirst => indices.sort_by_key(|&i| {
                let e = &state.doc.entries[i];
                let due_rank = i32::from(!is_entry_due(e, today));
                (due_rank, e.next_review_epoch_day, i)
            }),
            VocabSort::Newest => indices.reverse(),
            VocabSort::Alpha => indices.sort_by(|&a, &b| {
                state.doc.entries[a]
                    .en
                    .to_lowercase()
                    .cmp(&state.doc.entries[b].en.to_lowercase())
            }),
            VocabSort::Hardest => indices.sort_by(|&a, &b| {
                state.doc.entries[a]
                    .ease
                    .total_cmp(&state.doc.entries[b].ease)
                    .then_with(|| a.cmp(&b))
            }),
        }
        state.vocab_filtered_indices = indices;
        state.vocab_cache_key = cache_key;
    }
    let filtered_indices = state.vocab_filtered_indices.clone();

    if filtered_indices.is_empty() {
        ui.add_space(32.0);
        ui.vertical_centered(|ui| {
            let is_empty_doc = state.doc.entries.is_empty();
            ui.label(
                RichText::new(if is_empty_doc {
                    s.eng_vocab_empty_title
                } else {
                    s.eng_vocab_empty_search
                })
                .font(font_semibold(15.0))
                .color(p.text_secondary),
            );
            ui.add_space(10.0);
            if is_empty_doc {
                let packs_btn = egui::Button::new(
                    RichText::new(s.eng_open_packs_btn)
                        .font(font_medium(12.5))
                        .color(Color32::WHITE),
                )
                .fill(p.accent)
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(130.0, 30.0));
                if ui
                    .add(packs_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    state.packs_open = true;
                }
            } else {
                let reset_btn = egui::Button::new(
                    RichText::new(s.eng_reset_filters_btn)
                        .font(font_medium(12.5))
                        .color(p.text_primary),
                )
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0, p.border_subtle))
                .corner_radius(CornerRadius::same(7))
                .min_size(vec2(130.0, 30.0));
                if ui
                    .add(reset_btn)
                    .on_hover_cursor(CursorIcon::PointingHand)
                    .clicked()
                {
                    state.vocab_query.clear();
                    state.vocab_filter = VocabFilter::All;
                }
            }
        });
        return;
    }

    if state.editing_id.is_none() {
        egui::ScrollArea::vertical()
            .id_salt("eng_vocab_scroll")
            .auto_shrink([false, false])
            .show_rows(ui, 64.0, filtered_indices.len(), |ui, row_range| {
                ui.spacing_mut().item_spacing.y = 6.0;
                for pos in row_range {
                    let entry = state.doc.entries[filtered_indices[pos]].clone();
                    render_vocab_row(ui, p, lang, today, state, &entry, actions);
                }
            });
    } else {
        egui::ScrollArea::vertical()
            .id_salt("eng_vocab_scroll")
            .auto_shrink([false, false])
            .show_viewport(ui, |ui, viewport| {
                ui.spacing_mut().item_spacing.y = 6.0;
                let vis_top = (viewport.min.y - 120.0).max(0.0);
                let vis_bot = viewport.max.y + 120.0;
                let mut cur_y = 0.0_f32;
                let mut skipped_h = 0.0_f32;
                for &idx in &filtered_indices {
                    let is_editing =
                        state.editing_id.as_deref() == Some(state.doc.entries[idx].id.as_str());
                    let est_h = if is_editing { 220.0 } else { 70.0 };
                    if !is_editing && (cur_y + est_h < vis_top || cur_y > vis_bot) {
                        skipped_h += est_h;
                        cur_y += est_h;
                        continue;
                    }
                    if skipped_h > 0.0 {
                        ui.add_space(skipped_h);
                        skipped_h = 0.0;
                    }
                    let entry = state.doc.entries[idx].clone();
                    render_vocab_row(ui, p, lang, today, state, &entry, actions);
                    cur_y += est_h;
                }
                if skipped_h > 0.0 {
                    ui.add_space(skipped_h);
                }
            });
    }
}

fn format_due_label(lang: Lang, entry: &VocabEntry, today: i64) -> String {
    let s = strings(lang);
    let diff = entry.next_review_epoch_day - today;
    if entry.status == WordStatus::New || diff <= 0 {
        s.eng_due_today.to_string()
    } else if diff == 1 {
        s.eng_due_tomorrow.to_string()
    } else {
        s.eng_due_in_days.replace("{}", &diff.to_string())
    }
}

fn render_vocab_row(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    today: i64,
    state: &mut EnglishHubState,
    entry: &VocabEntry,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let is_editing = state.editing_id.as_deref() == Some(entry.id.as_str());
    let (status_lbl, status_col) = match entry.status {
        WordStatus::New => (s.eng_filter_new, p.accent_text),
        WordStatus::Learning => (s.eng_filter_learning, p.warning),
        WordStatus::Known => (s.eng_filter_known, p.success),
    };

    let resp = egui::Frame::NONE
        .fill(p.bg_elevated)
        .stroke(Stroke::new(
            1.0,
            if is_editing {
                p.accent
            } else {
                p.border_subtle
            },
        ))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            if is_editing {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 6.0;
                    let avail = ui.available_width();
                    let w_en = (avail * 0.30).clamp(110.0, 220.0);
                    let w_ru = (avail * 0.30).clamp(110.0, 220.0);
                    let w_tag = (avail * 0.22).clamp(90.0, 160.0);
                    let mut submit = false;

                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                        let r1 = ui.add(
                            egui::TextEdit::singleline(&mut state.edit_en)
                                .hint_text(s.eng_quick_en_hint)
                                .desired_width(w_en),
                        );
                        let r2 = ui.add(
                            egui::TextEdit::singleline(&mut state.edit_ru)
                                .hint_text(s.eng_quick_ru_hint)
                                .desired_width(w_ru),
                        );
                        let r3 = ui.add(
                            egui::TextEdit::singleline(&mut state.edit_tag)
                                .hint_text(s.eng_edit_tag_hint)
                                .desired_width(w_tag),
                        );
                        if (r1.lost_focus() || r2.lost_focus() || r3.lost_focus())
                            && ui.input(|i| i.key_pressed(Key::Enter))
                        {
                            submit = true;
                        }
                    });

                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        let rem = (ui.available_width() - 72.0).max(160.0);
                        let w_ex = (rem * 0.50).clamp(100.0, 300.0);
                        let w_ex_ru = (rem * 0.48).clamp(100.0, 300.0);
                        let r4 = ui.add(
                            egui::TextEdit::singleline(&mut state.edit_example_en)
                                .hint_text(s.eng_quick_ex_hint)
                                .desired_width(w_ex),
                        );
                        let r5 = ui.add(
                            egui::TextEdit::singleline(&mut state.edit_example_ru)
                                .hint_text(s.eng_quick_ex_ru_hint)
                                .desired_width(w_ex_ru),
                        );
                        if (r4.lost_focus() || r5.lost_focus())
                            && ui.input(|i| i.key_pressed(Key::Enter))
                        {
                            submit = true;
                        }
                        let cancel = ui.input(|i| i.key_pressed(Key::Escape));

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::Close, s.cancel_btn, false).clicked()
                                || cancel
                            {
                                state.editing_id = None;
                            }
                            if icon_button(ui, p, Icon::Check, s.save_btn, true).clicked() || submit
                            {
                                let id = entry.id.clone();
                                state.editing_id = None;
                                actions.push(
                                    EnglishAction::UpdateWord {
                                        id,
                                        en: std::mem::take(&mut state.edit_en),
                                        ru: std::mem::take(&mut state.edit_ru),
                                        example_en: std::mem::take(&mut state.edit_example_en),
                                        example_ru: std::mem::take(&mut state.edit_example_ru),
                                        tag: std::mem::take(&mut state.edit_tag),
                                    }
                                    .into(),
                                );
                            }
                        });
                    });
                });
                return;
            }

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_max_width((ui.available_width() - 280.0).max(150.0));
                    ui.horizontal_wrapped(|ui| {
                        ui.label(
                            RichText::new(&entry.en)
                                .font(font_semibold(13.5))
                                .color(p.text_primary),
                        );
                        ui.label(RichText::new("—").font(font_body(13.0)).color(p.text_muted));
                        ui.label(
                            RichText::new(&entry.ru)
                                .font(font_body(13.0))
                                .color(p.text_secondary),
                        );
                    });
                    if !entry.example_en.is_empty() {
                        let ex_line = if entry.example_ru.is_empty() {
                            entry.example_en.clone()
                        } else {
                            format!("{} — {}", entry.example_en, entry.example_ru)
                        };
                        ui.add(
                            egui::Label::new(
                                RichText::new(ex_line)
                                    .font(font_body(11.5))
                                    .color(p.text_muted),
                            )
                            .truncate(),
                        );
                    }
                });

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if icon_button(ui, p, Icon::Trash, "", false).clicked() {
                        actions.push(EnglishAction::DeleteWord(entry.id.clone()).into());
                    }
                    if icon_button(ui, p, Icon::Edit, s.eng_edit_word_tooltip, false).clicked() {
                        state.editing_id = Some(entry.id.clone());
                        state.edit_en = entry.en.clone();
                        state.edit_ru = entry.ru.clone();
                        state.edit_example_en = entry.example_en.clone();
                        state.edit_example_ru = entry.example_ru.clone();
                        state.edit_tag = entry.tag.clone();
                    }
                    egui::Frame::NONE
                        .fill(p.bg_canvas)
                        .stroke(Stroke::new(1.0, p.border_subtle))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(7, 2))
                        .show(ui, |ui| {
                            ui.label(
                                RichText::new(status_lbl)
                                    .font(font_medium(11.0))
                                    .color(status_col),
                            );
                        });
                    if !entry.tag.is_empty() {
                        egui::Frame::NONE
                            .fill(p.accent_soft)
                            .corner_radius(CornerRadius::same(6))
                            .inner_margin(Margin::symmetric(6, 2))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(&entry.tag)
                                        .font(font_medium(10.5))
                                        .color(p.accent_text),
                                );
                            });
                    }
                    let due_lbl = format_due_label(lang, entry, today);
                    ui.label(
                        RichText::new(due_lbl)
                            .font(font_body(11.0))
                            .color(p.text_muted),
                    );
                });
            });
        })
        .response;

    if !is_editing && resp.interact(Sense::click()).double_clicked() {
        state.editing_id = Some(entry.id.clone());
        state.edit_en = entry.en.clone();
        state.edit_ru = entry.ru.clone();
        state.edit_example_en = entry.example_en.clone();
        state.edit_example_ru = entry.example_ru.clone();
        state.edit_tag = entry.tag.clone();
    }
}

fn vocab_filter_cache_key(state: &EnglishHubState, today: i64) -> u64 {
    let mut h: u64 = 14695981039346656037;
    let mut mix = |bytes: &[u8]| {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(1099511628211);
        }
    };
    mix(&today.to_le_bytes());
    mix(&(state.vocab_filter as u8).to_le_bytes());
    mix(&(state.vocab_sort as u8).to_le_bytes());
    mix(state.vocab_query.trim().as_bytes());
    mix(&state.doc.entries.len().to_le_bytes());
    for e in &state.doc.entries {
        mix(e.id.as_bytes());
        mix(e.en.as_bytes());
        mix(e.ru.as_bytes());
        mix(e.tag.as_bytes());
        mix(&[e.status as u8]);
        mix(&e.next_review_epoch_day.to_le_bytes());
        mix(&e.ease.to_bits().to_le_bytes());
    }
    h
}
