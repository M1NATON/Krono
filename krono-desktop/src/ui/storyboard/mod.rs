pub mod board;
pub mod landing;
pub mod prompter;
pub mod scene_card;
mod script_md;
mod shot_list;
pub mod state;
pub mod strip;
use crate::i18n::{strings, Lang, Strings};
use crate::storage::index::CollectionMeta;
use crate::ui::components::hairline_h;
use crate::ui::empty_state::{glass_frame, GlassTier};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::motion::with_alpha;
use crate::ui::theme::{font_medium, font_semibold, ThemePalette};
use crate::ui::{StoryboardAction, UiAction};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, CursorIcon, Margin, Rect, RichText, Sense, Stroke, Ui,
};
use krono_core::collection::ColorToken;
use krono_core::storyboard::{
    clamp_wpm, compute_timecodes, dominant_shot_kind, format_duration_mmss, shot_completion_counts,
    total_duration_sec, ProductionStage, SceneStatus, ShotKind, MAX_WPM, MIN_WPM,
};
use state::{StoryboardEditorState, StoryboardViewMode};
use std::path::Path;

struct Studio<'a> {
    p: &'a ThemePalette,
    lang: Lang,
    s: &'a Strings,
    vault_dir: &'a Path,
    image_cache: &'a mut ImageTextureCache,
    actions: &'a mut Vec<UiAction>,
}
fn render_header(ui: &mut Ui, state: &mut StoryboardEditorState, studio: &mut Studio<'_>) -> bool {
    let (p, s) = (studio.p, studio.s);
    let mut dirty = false;
    ui.horizontal_wrapped(|ui| {
        if icon_label(ui, p, Icon::ArrowLeft, s.sb_back_to_library).clicked() {
            studio.actions.push(StoryboardAction::BackToLibrary.into());
        }
        let width = (ui.available_width() - 750.).clamp(140., 340.);
        dirty |= ui
            .add(
                egui::TextEdit::singleline(&mut state.doc.title)
                    .hint_text(s.sb_title_hint)
                    .frame(egui::Frame::NONE)
                    .font(font_semibold(19.))
                    .desired_width(width),
            )
            .changed();
        let stage = &mut state.doc.brief.stage;
        if ui
            .add(pill(s.sb_stages[*stage as usize], stage_color(p, *stage)))
            .on_hover_text(s.sb_stage)
            .clicked()
        {
            *stage = ProductionStage::ALL[(*stage as usize + 1) % 5];
            dirty = true;
        }
        for (mode, label) in [
            (StoryboardViewMode::Board, s.sb_mode_board),
            (StoryboardViewMode::Strip, s.sb_mode_strip),
            (StoryboardViewMode::ShotList, s.sb_mode_shot_list),
            (StoryboardViewMode::ScriptMd, s.sb_mode_script_md),
            (StoryboardViewMode::Prompter, s.sb_mode_prompter),
        ] {
            if ui
                .selectable_value(
                    &mut state.mode,
                    mode,
                    RichText::new(label).font(font_medium(12.)),
                )
                .changed()
                && mode == StoryboardViewMode::ScriptMd
                && !state.md_draft_dirty
            {
                state.sync_md_draft_from_doc();
            }
        }
        let linked = state.doc.linked_md_path.is_some();
        ui.add_space((ui.available_size_before_wrap().x - 165.).max(0.));
        ui.toggle_value(&mut state.brief_open, s.sb_brief);
        if ui
            .add(pill(
                "MD ⇄",
                if linked {
                    p.accent_text
                } else {
                    p.text_secondary
                },
            ))
            .on_hover_text(s.sb_link)
            .clicked()
        {
            studio
                .actions
                .push(StoryboardAction::SyncOrOpenLinkedMarkdown.into());
        }
        ui.menu_button("•••", |ui| {
            link_actions(ui, s, linked, studio.actions);
            if ui.button(s.sb_export_md).clicked() {
                studio
                    .actions
                    .push(StoryboardAction::ExportStoryboardToMarkdown.into());
                ui.close();
            }
        });
    });
    ui.add_space(4.);
    hairline_h(ui, p);
    let total = total_duration_sec(&state.doc);
    let target = state.doc.brief.target_sec;
    let (done, count) = shot_completion_counts(&state.doc);
    ui.horizontal_wrapped(|ui| {
        let mut duration = format_duration_mmss(total);
        if target > 0 {
            duration.push_str(&format!(" / {}", format_duration_mmss(target)));
        }
        ui.add(pill(duration, pace_color(p, total, target)).sense(Sense::hover()));
        ui.label(
            RichText::new(format!(
                "{}   ·   ✓ {done}/{count}",
                format_scenes_count(state.doc.scenes.len(), studio.lang)
            ))
            .color(p.text_secondary),
        );
        if state.mode != StoryboardViewMode::Prompter {
            dirty |= wpm_stepper(ui, &mut state.doc.wpm);
        }
    });
    render_rhythm_bar(ui, p, s, state);
    dirty
}
fn pace_color(p: &ThemePalette, total: u32, target: u32) -> Color32 {
    let ratio = total as f32 / target.max(1) as f32;
    if target == 0 {
        p.text_secondary
    } else if (0.8..=1.15).contains(&ratio) {
        p.success
    } else if !(0.5..=1.15).contains(&ratio) {
        p.warning
    } else {
        p.text_secondary
    }
}
fn render_rhythm_bar(
    ui: &mut Ui,
    p: &ThemePalette,
    s: &Strings,
    state: &mut StoryboardEditorState,
) {
    let codes = compute_timecodes(&state.doc);
    if codes.is_empty() {
        return;
    }
    let (bar, _) = ui.allocate_exact_size(vec2(ui.available_width(), 10.), Sense::hover());
    let sum = codes
        .iter()
        .map(|(start, end)| end.saturating_sub(*start).max(1) as f32)
        .sum::<f32>();
    let mut x = bar.left();
    for (idx, (scene, (start, end))) in state.doc.scenes.iter().zip(codes).enumerate() {
        let seconds = end.saturating_sub(start);
        let width = bar.width() * seconds.max(1) as f32 / sum;
        let rect = Rect::from_min_size(pos2(x, bar.top()), vec2(width, bar.height()));
        x += width;
        let response = ui.interact(rect, egui::Id::unique(("sb_rhythm", idx)), Sense::click());
        let color = shot_kind_color(p, dominant_shot_kind(scene));
        ui.painter().rect_filled(
            rect.shrink2(vec2(1f32.min(width * 0.1), 0.)),
            CornerRadius::same(4),
            if response.hovered() {
                color
            } else {
                color.linear_multiply(0.85)
            },
        );
        let label = format!(
            "{} {} · {}{}",
            scene.act, scene.title, seconds, s.sb_sec_suffix
        );
        if response
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(label.trim())
            .clicked()
        {
            state.mode = StoryboardViewMode::Board;
            state.scroll_to_scene = Some(idx);
        }
    }
}
fn render_brief(ui: &mut Ui, state: &mut StoryboardEditorState, studio: &mut Studio<'_>) -> bool {
    let (p, s) = (studio.p, studio.s);
    let mut dirty = false;
    let total = total_duration_sec(&state.doc);
    let brief = &mut state.doc.brief;
    let two = ui.available_width() >= 640.;
    glass_frame(
        ui,
        p,
        GlassTier::Regular,
        CornerRadius::same(10),
        Margin::symmetric(14, 12),
        1.,
        |ui| {
            ui.columns(if two { 2 } else { 1 }, |cols| {
                for (label, value) in [
                    (s.sb_logline, &mut brief.logline),
                    (s.sb_thumbnail, &mut brief.thumbnail_idea),
                ] {
                    cols[0].small(label);
                    dirty |= cols[0]
                        .add(egui::TextEdit::singleline(value).desired_width(f32::INFINITY))
                        .changed();
                }
                let ui = &mut cols[usize::from(two)];
                ui.horizontal_wrapped(|ui| {
                    ui.small(s.sb_target);
                    dirty |= ui
                        .add(egui::DragValue::new(&mut brief.target_sec).suffix(s.sb_sec_suffix))
                        .changed();
                    for minutes in [1, 5, 10, 15] {
                        let unit = if studio.lang == Lang::Ru { "м" } else { "m" };
                        if ui.small_button(format!("{minutes}{unit}")).clicked() {
                            brief.target_sec = minutes * 60;
                            dirty = true;
                        }
                    }
                });
                let target = brief.target_sec;
                ui.add(
                    egui::ProgressBar::new(if target > 0 {
                        total as f32 / target as f32
                    } else {
                        0.
                    })
                    .fill(pace_color(p, total, target))
                    .desired_height(4.),
                );
                ui.horizontal_wrapped(|ui| {
                    let path = state.doc.linked_md_path.as_deref();
                    let label = path
                        .and_then(|x| x.rsplit(['/', '\\']).next())
                        .unwrap_or(s.sb_link);
                    if ui.add(pill(label, p.accent_text).truncate()).clicked() {
                        studio
                            .actions
                            .push(StoryboardAction::SyncOrOpenLinkedMarkdown.into());
                    }
                    link_actions(ui, s, path.is_some(), studio.actions);
                });
            });
        },
    );
    dirty
}

const KINDS: [ShotKind; 4] = [
    ShotKind::ARoll,
    ShotKind::BRoll,
    ShotKind::Sfx,
    ShotKind::OnScreen,
];
fn shot_kind_token(kind: ShotKind) -> ColorToken {
    match kind {
        ShotKind::ARoll => ColorToken::Blue,
        ShotKind::BRoll => ColorToken::Green,
        ShotKind::Sfx => ColorToken::Amber,
        ShotKind::OnScreen => ColorToken::Violet,
    }
}
fn shot_kind_color(p: &ThemePalette, kind: ShotKind) -> Color32 {
    p.token_colors(shot_kind_token(kind)).1
}
fn shot_kind_label(kind: ShotKind, s: &Strings) -> &'static str {
    match kind {
        ShotKind::ARoll => s.sb_shot_aroll,
        ShotKind::BRoll => s.sb_shot_broll,
        ShotKind::Sfx => s.sb_shot_sfx,
        ShotKind::OnScreen => s.sb_shot_onscreen,
    }
}
fn format_scenes_count(n: usize, lang: Lang) -> String {
    let word = match lang {
        Lang::Ru if (11..=14).contains(&(n % 100)) => "сцен",
        Lang::Ru => match n % 10 {
            1 => "сцена",
            2..=4 => "сцены",
            _ => "сцен",
        },
        Lang::En if n == 1 => "scene",
        Lang::En => "scenes",
    };
    format!("{n} {word}")
}
fn pill(label: impl Into<String>, color: Color32) -> egui::Button<'static> {
    egui::Button::new(
        RichText::new(label.into())
            .font(font_medium(11.5))
            .color(color),
    )
    .fill(with_alpha(color, 0.11))
    .stroke(Stroke::NONE)
    .corner_radius(9)
}
fn stage_color(p: &ThemePalette, stage: ProductionStage) -> Color32 {
    [
        p.text_secondary,
        p.accent_text,
        p.warning,
        p.token_colors(ColorToken::Violet).2,
        p.success,
    ][stage as usize]
}
fn status_color(p: &ThemePalette, status: SceneStatus) -> Color32 {
    [p.text_muted, p.accent_text, p.warning, p.success][status as usize]
}
fn icon_label(ui: &mut Ui, p: &ThemePalette, icon: Icon, label: &str) -> egui::Response {
    let resp = ui.add(
        egui::Button::new(
            RichText::new(format!("       {label}"))
                .font(font_medium(12.))
                .color(p.text_secondary),
        )
        .fill(p.bg_elevated)
        .corner_radius(7)
        .truncate(),
    );
    draw_icon(
        ui.painter(),
        Rect::from_center_size(
            pos2(resp.rect.left() + 11., resp.rect.center().y),
            vec2(13., 13.),
        ),
        icon,
        p.accent_text,
    );
    resp
}
fn wpm_stepper(ui: &mut Ui, wpm: &mut u32) -> bool {
    let old = *wpm;
    let rate = clamp_wpm(old);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.;
        if ui.small_button("−").clicked() {
            *wpm = rate.saturating_sub(10).max(MIN_WPM);
        }
        ui.label(RichText::new(format!("{rate} WPM")).font(font_medium(12.)));
        if ui.small_button("+").clicked() {
            *wpm = rate.saturating_add(10).min(MAX_WPM);
        }
    });
    old != *wpm
}
fn link_actions(ui: &mut Ui, s: &Strings, linked: bool, actions: &mut Vec<UiAction>) {
    if ui.button(s.sb_split).clicked() {
        actions.push(StoryboardAction::OpenLinkedMarkdownInSplit.into());
    }
    if linked && ui.button(s.sb_pull).clicked() {
        actions.push(StoryboardAction::PullLinkedMarkdown.into());
    }
}

pub fn render_storyboard_view(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut StoryboardEditorState,
    storyboards: &[&CollectionMeta],
    vault_dir: &Path,
    image_cache: &mut ImageTextureCache,
) -> Vec<UiAction> {
    let s = strings(lang);
    let mut actions = Vec::new();
    if state.path.is_none() {
        landing::render_library(ui, p, lang, state, storyboards, &mut actions);
        return actions;
    }
    let mut studio = Studio {
        p,
        s,
        lang,
        vault_dir,
        image_cache,
        actions: &mut actions,
    };
    // Keep the invalid draft editable without allowing competing document edits.
    let mut dirty = ui
        .add_enabled_ui(!state.md_draft_dirty, |ui| {
            let mut changed = render_header(ui, state, &mut studio);
            if state.brief_open {
                changed |= render_brief(ui, state, &mut studio);
            }
            changed
        })
        .inner;
    if state.mode == StoryboardViewMode::ScriptMd && state.md_base_doc.is_none() {
        state.md_base_doc = Some(state.doc.clone());
    }
    if state.mode != StoryboardViewMode::Prompter {
        state.prompter_playing = false;
        state.prompter_last_tick = None;
    }
    if state.mode != StoryboardViewMode::Board {
        state.drag = None;
    }
    if dirty && state.mode == StoryboardViewMode::ScriptMd && !state.md_draft_dirty {
        state.sync_md_draft_from_doc();
    }
    ui.add_space(6.);
    dirty |= match state.mode {
        StoryboardViewMode::Board => board::render_board(ui, state, &mut studio),
        StoryboardViewMode::Strip => {
            strip::render_strip(ui, state, &mut studio);
            false
        }
        StoryboardViewMode::ShotList => shot_list::render(ui, state, &mut studio),
        StoryboardViewMode::ScriptMd => script_md::render(ui, state, &mut studio),
        StoryboardViewMode::Prompter => prompter::render_prompter(ui, p, s, state),
    };
    if dirty {
        state.dirty = true;
        actions.push(StoryboardAction::MarkStoryboardDirty.into());
    }
    actions
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Id, RawInput};
    use krono_core::storyboard::{StoryboardDoc, StoryboardTemplate};
    use StoryboardViewMode::*;
    fn context() -> Context {
        let ctx = Context::default();
        crate::ui::theme::setup_fonts(&ctx);
        ctx
    }
    fn editor(mode: StoryboardViewMode) -> StoryboardEditorState {
        let mut state = StoryboardEditorState {
            mode,
            path: Some("test.storyboard.json".into()),
            doc: StoryboardDoc::from_template("Test", StoryboardTemplate::YouTubeEssay, false),
            ..Default::default()
        };
        state.sync_md_draft_from_doc();
        state
    }
    fn frame(
        ctx: &Context,
        state: &mut StoryboardEditorState,
        lang: Lang,
        width: f32,
        events: Vec<Event>,
    ) -> bool {
        let mut marked = false;
        let raw = RawInput {
            events,
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 900.))),
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            let actions = render_storyboard_view(
                ui,
                &ThemePalette::graphite(),
                lang,
                state,
                &[],
                Path::new("."),
                &mut ImageTextureCache::default(),
            );
            marked |= actions.iter().any(|a| {
                matches!(
                    a,
                    UiAction::Storyboard(StoryboardAction::MarkStoryboardDirty)
                )
            });
            assert!(ui.min_rect().is_finite());
            assert!(
                ui.min_rect().width() <= width + 1.,
                "{:?} {:?} {} vs {width}: {:?}",
                state.path,
                state.mode,
                state.brief_open,
                ui.min_rect()
            );
        });
        out.textures_delta.clear();
        marked
    }
    #[test]
    fn strip_scales_and_clamps() {
        use strip::compute_strip_card_width as width;
        assert_eq!(width(0, 1.), 140.);
        assert_eq!(width(40, 1.), 180.);
        assert_eq!(width(80, 1.), 360.);
        assert_eq!(width(40, 2.), 360.);
        assert_eq!(width(40, f32::MAX), 360.);
        assert_eq!(width(80, f32::MIN), 180.);
        assert_eq!(width(u32::MAX, 2.), 480.);
    }
    #[test]
    fn library_and_modes_render_in_both_languages() {
        let ctx = context();
        for lang in [Lang::Ru, Lang::En] {
            for width in [540., 1280.] {
                frame(
                    &ctx,
                    &mut StoryboardEditorState::default(),
                    lang,
                    width,
                    vec![],
                );
                for mode in [Board, Strip, ShotList, ScriptMd, Prompter] {
                    let mut state = editor(mode);
                    state.doc.linked_md_path = Some("notes/script.md".into());
                    state.doc.scenes[0].speech = "[[Test]]".into();
                    for open in [false, true] {
                        state.brief_open = open;
                        assert!(!frame(&ctx, &mut state, lang, width, vec![]));
                    }
                }
            }
        }
    }
    #[test]
    fn live_script_and_shot_checkbox_edit_document() {
        let ctx = context();
        let mut state = editor(ScriptMd);
        state.md_draft.clear();
        frame(&ctx, &mut state, Lang::En, 1200., vec![]);
        let id = Id::unique(("sb_script_editor", &state.path, state.md_sync_rev));
        ctx.memory_mut(|m| m.request_focus(id));
        assert!(frame(
            &ctx,
            &mut state,
            Lang::En,
            1200.,
            vec![Event::Paste(
                "# Test\n\n## Opening\n\n- [ ] **[B-roll]** Detail\n\nHello world".into()
            )]
        ));
        assert!(state.dirty);
        assert_eq!(state.doc.scenes[0].title, "Opening");
        assert!(!state.md_draft_dirty);
        state.mode = ShotList;
        state.dirty = false;
        frame(&ctx, &mut state, Lang::En, 1200., vec![]);
        let pos = ctx
            .data(|d| d.get_temp::<Rect>(Id::unique("test_first_shot")))
            .unwrap()
            .center();
        let button = |pressed| Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        frame(
            &ctx,
            &mut state,
            Lang::En,
            1200.,
            vec![Event::PointerMoved(pos), button(true)],
        );
        assert!(frame(
            &ctx,
            &mut state,
            Lang::En,
            1200.,
            vec![button(false)]
        ));
        assert!(state.dirty && state.doc.scenes[0].shots[0].done);
    }
    #[test]
    fn prompter_stops_at_end() {
        let ctx = context();
        let mut state = editor(Prompter);
        state.doc.scenes.truncate(1);
        state.prompter_playing = true;
        state.prompter_scroll_y = 300.;
        frame(&ctx, &mut state, Lang::En, 1200., vec![]);
        assert!(!state.prompter_playing);
        assert!(state.prompter_last_tick.is_none());
        assert_eq!(state.prompter_scroll_y, 0.);
    }
}
