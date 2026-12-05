use super::render_markdown_editor_chunk;
use crate::config::CustomSlashSnippet;
use crate::i18n::Lang;
use crate::spellcheck::SpellChecker;
use crate::ui::theme::ThemePalette;
use crate::ui::{EditorPrefs, UiAction};
use eframe::egui;
use eframe::egui::{pos2, Color32, Stroke, Ui};
use krono_core::daily::SimpleDate;
use krono_core::note::NoteMeta;
use std::collections::HashSet;

#[derive(Clone, Copy)]
pub(super) enum InlineFmt {
    Heading1,
    Heading2,
    Heading3,
    Bold,
    Italic,
    Code,
    CodeBlock,
    Task,
    List,
    Quote,
    Table,
    WikiLink,
    TodayDate,
}

#[derive(Clone, Copy)]
pub(super) enum DeferredToolbarCmd {
    Fmt(InlineFmt),
    SmartCleanup,
    ExtractSelection,
}

#[allow(clippy::too_many_arguments)]
pub fn render_markdown_editor(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    today: SimpleDate,
    body: &mut String,
    editor_id: egui::Id,
    prefs: EditorPrefs,
    custom_snippets: &[CustomSlashSnippet],
    all_notes: &[NoteMeta],
    resolved_titles: &HashSet<String>,
    focus_body: bool,
    spellchecker: &mut SpellChecker,
) -> (bool, Option<UiAction>) {
    render_markdown_editor_chunk(
        ui,
        p,
        lang,
        today,
        body,
        editor_id,
        prefs,
        custom_snippets,
        all_notes,
        resolved_titles,
        focus_body,
        spellchecker,
        true,
        20,
    )
}

pub(super) fn draw_wavy_underline(
    painter: &egui::Painter,
    x_start: f32,
    x_end: f32,
    y_base: f32,
    color: Color32,
) {
    if x_end <= x_start + 1.0 {
        return;
    }
    let step = 3.0_f32;
    let amp = 1.25_f32;
    let mut pts = Vec::new();
    let mut x = x_start;
    let mut up = true;
    while x < x_end {
        let y = if up { y_base - amp } else { y_base + amp };
        pts.push(pos2(x, y));
        x += step;
        up = !up;
    }
    let last_y = if up { y_base - amp } else { y_base + amp };
    pts.push(pos2(x_end, last_y));
    painter.add(egui::Shape::line(pts, Stroke::new(1.1_f32, color)));
}
