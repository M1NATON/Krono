use super::pages::render_pages_and_tags_tree_inner;
use crate::i18n::{strings, Lang};
use crate::storage::index::CollectionMeta;
use crate::ui::components::{context_menu_row, tag_chip};
use crate::ui::icons::Icon;
use crate::ui::theme::{font_body, font_medium, font_mono, ThemePalette};
use crate::ui::{NoteAction, PagesTreeUiState, TagFilterMode, UiAction, VaultAction, ViewMode};
use eframe::egui;
use eframe::egui::{vec2, CornerRadius, CursorIcon, Sense, Stroke, Ui};
use krono_core::note::NoteMeta;
use std::collections::HashSet;

pub(super) fn render_tags_tab_list(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    tag_counts: &[(String, usize)],
    pages_ui: &mut PagesTreeUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    if tag_counts.is_empty() {
        ui.label(
            egui::RichText::new("—")
                .font(font_body(12.0))
                .color(p.text_muted),
        );
        return;
    }
    ui.add(
        egui::TextEdit::singleline(pages_ui.tag_query)
            .hint_text(s.tags_search_placeholder)
            .font(font_body(12.0))
            .desired_width(ui.available_width()),
    );
    ui.add_space(6.0);

    if !pages_ui.active_tags.is_empty() {
        ui.horizontal(|ui| {
            let mode_lbl = match *pages_ui.tag_mode {
                TagFilterMode::Any => s.tags_mode_or,
                TagFilterMode::All => s.tags_mode_and,
            };
            let mode_btn = ui.add(
                egui::Button::new(
                    egui::RichText::new(mode_lbl)
                        .font(font_mono(10.5))
                        .color(p.accent_text),
                )
                .fill(p.accent_soft)
                .corner_radius(CornerRadius::same(5))
                .min_size(vec2(0.0, 20.0)),
            );
            if mode_btn.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                let next = match *pages_ui.tag_mode {
                    TagFilterMode::Any => TagFilterMode::All,
                    TagFilterMode::All => TagFilterMode::Any,
                };
                actions.push(NoteAction::SetTagFilterMode(next).into());
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let resp = ui.add(
                    egui::Label::new(
                        egui::RichText::new(s.all_tags_clear)
                            .font(font_medium(11.5))
                            .color(p.accent_text),
                    )
                    .sense(Sense::click()),
                );
                if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    actions.push(NoteAction::ClearTagFilters.into());
                }
            });
        });
        ui.add_space(6.0);
    }

    let suggested = krono_core::search::suggest_tags(pages_ui.tag_query, tag_counts, 80);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
        for sug in suggested {
            let tag = &sug.tag;
            let selected = pages_ui
                .active_tags
                .iter()
                .any(|at| at.eq_ignore_ascii_case(tag));
            let label = format!("{tag} · {}", sug.count);
            let (resp, _) = tag_chip(ui, p, &label, false);
            if selected {
                ui.painter().rect_stroke(
                    resp.rect,
                    CornerRadius::same(5),
                    Stroke::new(1.5_f32, p.accent),
                    egui::StrokeKind::Inside,
                );
            }
            if resp.clicked() {
                actions.push(NoteAction::ToggleTagFilter(tag.clone()).into());
            }
            let tag_ctx = tag.clone();
            resp.context_menu(|ui| {
                if context_menu_row(ui, p, Icon::Sparkles, s.tag_rename_ctx, false).clicked() {
                    actions.push(VaultAction::OpenTagRename(Some(tag_ctx)).into());
                    ui.close();
                }
            });
        }
    });
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_pages_and_tags_tree(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    notes: &[NoteMeta],
    collections: &[CollectionMeta],
    vault_folders: &[String],
    tag_counts: &[(String, usize)],
    selected_path: Option<&str>,
    selected_collection_path: Option<&str>,
    selected_canvas_path: Option<&str>,
    active_tags: &[String],
    expanded_folders: &HashSet<String>,
    pinned_folders: &[String],
    folder_order: &[String],
    view_mode: ViewMode,
    show_tags_cloud: bool,
    compact_touch: bool,
    pages_ui: &mut PagesTreeUiState<'_>,
    actions: &mut Vec<UiAction>,
) {
    render_pages_and_tags_tree_inner(
        ui,
        p,
        lang,
        notes,
        collections,
        vault_folders,
        tag_counts,
        selected_path,
        selected_collection_path,
        selected_canvas_path,
        active_tags,
        expanded_folders,
        pinned_folders,
        folder_order,
        view_mode,
        show_tags_cloud,
        compact_touch,
        true,
        None,
        pages_ui,
        actions,
    );
}
