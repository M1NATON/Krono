pub mod board;
pub mod landing;
pub mod prompter;
pub mod scene_card;
pub mod state;
pub mod strip;

use crate::i18n::{strings, Lang, Strings};
use crate::storage::index::CollectionMeta;
use crate::ui::components::hairline_h;
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_medium, font_semibold, ThemePalette};
use crate::ui::{StoryboardAction, UiAction};
use eframe::egui::{
    self, pos2, vec2, Align, Color32, CornerRadius, CursorIcon, Layout, Margin, Rect, RichText,
    Sense, Stroke, Ui,
};
use krono_core::collection::ColorToken;
use krono_core::storyboard::{
    compute_timecodes, dominant_shot_kind, effective_scene_duration, format_duration_mmss, ShotKind,
};
use landing::render_library;
use state::{StoryboardEditorState, StoryboardViewMode};
use std::path::Path;

pub(super) fn shot_kind_token(kind: ShotKind) -> ColorToken {
    match kind {
        ShotKind::ARoll => ColorToken::Blue,
        ShotKind::BRoll => ColorToken::Green,
        ShotKind::Sfx => ColorToken::Amber,
        ShotKind::OnScreen => ColorToken::Violet,
    }
}

pub(super) fn shot_kind_color(p: &ThemePalette, kind: ShotKind) -> Color32 {
    p.token_colors(shot_kind_token(kind)).1
}

pub(super) fn shot_kind_label(kind: ShotKind, s: &Strings) -> &'static str {
    match kind {
        ShotKind::ARoll => s.sb_shot_aroll,
        ShotKind::BRoll => s.sb_shot_broll,
        ShotKind::Sfx => s.sb_shot_sfx,
        ShotKind::OnScreen => s.sb_shot_onscreen,
    }
}

pub(super) fn next_shot_kind(kind: ShotKind) -> ShotKind {
    match kind {
        ShotKind::ARoll => ShotKind::BRoll,
        ShotKind::BRoll => ShotKind::Sfx,
        ShotKind::Sfx => ShotKind::OnScreen,
        ShotKind::OnScreen => ShotKind::ARoll,
    }
}

pub(super) fn format_scenes_count(n: usize, lang: Lang) -> String {
    if lang == Lang::Ru {
        let m100 = n % 100;
        let m10 = n % 10;
        let word = if (11..=14).contains(&m100) {
            "сцен"
        } else {
            match m10 {
                1 => "сцена",
                2..=4 => "сцены",
                _ => "сцен",
            }
        };
        format!("{n} {word}")
    } else if n == 1 {
        "1 scene".to_string()
    } else {
        format!("{n} scenes")
    }
}

pub fn render_storyboard_view(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    vault_dir: &Path,
    state: &mut StoryboardEditorState,
    storyboards: &[&CollectionMeta],
) -> Vec<UiAction> {
    let s = strings(lang);
    let mut actions = Vec::new();
    let mut dirty = false;

    if state.path.is_none() {
        render_library(ui, p, lang, vault_dir, state, storyboards, &mut actions);
        return actions;
    }

    dirty |= render_header(ui, p, lang, s, state, &mut actions);
    render_rhythm_bar(ui, p, s, state);

    hairline_h(ui, p);
    ui.add_space(6.0);

    match state.mode {
        StoryboardViewMode::Board => {
            dirty |= board::render_board(ui, p, s, state);
        }
        StoryboardViewMode::Strip => {
            strip::render_strip(ui, p, s, state);
        }
        StoryboardViewMode::Prompter => {
            prompter::render_prompter(ui, p, s, state);
        }
    }

    if dirty {
        actions.push(StoryboardAction::MarkStoryboardDirty.into());
    }
    actions
}

fn render_header(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    s: &Strings,
    state: &mut StoryboardEditorState,
    actions: &mut Vec<UiAction>,
) -> bool {
    let mut dirty = false;
    let total_sec = krono_core::storyboard::total_duration_sec(&state.doc);
    let badge_text = format!(
        "{} · {}",
        format_duration_mmss(total_sec),
        format_scenes_count(state.doc.scenes.len(), lang)
    );

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);

        let back_btn = egui::Button::new(
            RichText::new(s.sb_back_to_library)
                .font(font_medium(12.0))
                .color(p.text_secondary),
        )
        .fill(p.bg_elevated)
        .stroke(Stroke::new(1.0, p.border_subtle))
        .corner_radius(CornerRadius::same(6));
        if ui
            .add(back_btn)
            .on_hover_cursor(CursorIcon::PointingHand)
            .clicked()
        {
            actions.push(StoryboardAction::BackToLibrary.into());
        }

        // Borderless script title
        let title_w = (ui.available_width() * 0.34).clamp(160.0, 340.0);
        let title_resp = ui.add(
            egui::TextEdit::singleline(&mut state.doc.title)
                .frame(egui::Frame::NONE)
                .hint_text(s.sb_title_hint)
                .font(font_semibold(20.0))
                .text_color(p.text_primary)
                .desired_width(title_w),
        );
        if title_resp.has_focus() {
            let r = title_resp.rect.expand2(vec2(4.0, 2.0));
            ui.painter().line_segment(
                [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                Stroke::new(1.5, p.accent),
            );
        } else if title_resp.hovered() {
            let r = title_resp.rect.expand2(vec2(4.0, 2.0));
            ui.painter()
                .rect_filled(r, CornerRadius::same(4), with_alpha(p.bg_hover, 0.35));
        }
        if title_resp.changed() {
            dirty = true;
        }

        // Duration badge
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.label(
                    RichText::new(badge_text)
                        .font(font_medium(12.0))
                        .color(p.text_secondary),
                );
            });

        // Mode switcher: Board | Strip | Prompter
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(7))
            .inner_margin(Margin::same(2))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for (mode, lbl) in [
                        (StoryboardViewMode::Board, s.sb_mode_board),
                        (StoryboardViewMode::Strip, s.sb_mode_strip),
                        (StoryboardViewMode::Prompter, s.sb_mode_prompter),
                    ] {
                        let active = state.mode == mode;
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
                        .corner_radius(CornerRadius::same(5));
                        if ui
                            .add(btn)
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .clicked()
                        {
                            state.mode = mode;
                        }
                    }
                });
            });

        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let export_btn = egui::Button::new(
                RichText::new(s.sb_export_md)
                    .font(font_medium(12.0))
                    .color(p.text_primary),
            )
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0, p.border_subtle))
            .corner_radius(CornerRadius::same(6));
            if ui
                .add(export_btn)
                .on_hover_cursor(CursorIcon::PointingHand)
                .clicked()
            {
                actions.push(StoryboardAction::ExportStoryboardToMarkdown.into());
            }
        });
    });

    ui.add_space(6.0);
    dirty
}

fn render_rhythm_bar(
    ui: &mut Ui,
    p: &ThemePalette,
    s: &Strings,
    state: &mut StoryboardEditorState,
) {
    if state.doc.scenes.is_empty() {
        return;
    }
    let avail_w = ui.available_width().max(60.0);
    let (bar_r, _) = ui.allocate_exact_size(vec2(avail_w, 10.0), Sense::hover());
    ui.painter()
        .rect_filled(bar_r, CornerRadius::same(5), p.bg_elevated);

    let timecodes = compute_timecodes(&state.doc);
    let weights: Vec<f32> = state
        .doc
        .scenes
        .iter()
        .map(|sc| effective_scene_duration(sc, state.doc.wpm).max(3) as f32)
        .collect();
    let total_w: f32 = weights.iter().sum::<f32>().max(1.0);

    let gap = 2.0_f32;
    let usable_w = (avail_w - gap * (state.doc.scenes.len().saturating_sub(1)) as f32).max(16.0);
    let mut x = bar_r.left();

    for (idx, (sc, &(start, end))) in state.doc.scenes.iter().zip(timecodes.iter()).enumerate() {
        let seg_w = if idx + 1 == state.doc.scenes.len() {
            (bar_r.right() - x).max(6.0)
        } else {
            (usable_w * (weights[idx] / total_w)).max(6.0)
        };
        let seg_r = Rect::from_min_size(pos2(x, bar_r.top()), vec2(seg_w, bar_r.height()));
        let col = shot_kind_color(p, dominant_shot_kind(sc));
        let seg_resp = ui.interact(
            seg_r,
            egui::Id::unique(("sb_rhythm_seg", idx)),
            Sense::click(),
        );
        let fill = if seg_resp.hovered() {
            col
        } else {
            col.linear_multiply(0.85)
        };
        ui.painter().rect_filled(seg_r, CornerRadius::same(4), fill);

        let title = if sc.title.trim().is_empty() {
            format!("{} {}", s.sb_scenes_word, idx + 1)
        } else {
            sc.title.trim().to_string()
        };
        let dur = end.saturating_sub(start);
        seg_resp
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(format!("{title} · {dur}{}", s.sb_sec_suffix))
            .clicked()
            .then(|| {
                state.mode = StoryboardViewMode::Board;
                state.scroll_to_scene = Some(idx);
            });
        x = seg_r.right() + gap;
    }
    ui.add_space(6.0);
}
