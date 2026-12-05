use super::card::aspect_fill_uv;
use crate::i18n::{strings, Lang};
use crate::storage::cover_cache::{CoverCache, CoverLookup};
use crate::ui::collection_view::{CollectionEditorState, CollectionSort, CollectionSortDir};
use crate::ui::components::secondary_button;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::ThemePalette;
use eframe::egui;
use eframe::egui::{vec2, Color32, CornerRadius, Rect, Sense, Stroke, Ui};
use krono_core::collection::ColumnType;

pub(crate) fn render_gallery_sort_picker(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CollectionEditorState,
) {
    let s = strings(lang);
    let current_label = match &state.sort {
        None => s.col_sort_manual.to_string(),
        Some(cs) if cs.column_key == "__title" => {
            if cs.dir == CollectionSortDir::Asc {
                s.col_sort_title_asc.to_string()
            } else {
                format!("{} ↓", s.col_sort_title_asc)
            }
        }
        Some(cs) => {
            let name = state
                .doc
                .columns
                .iter()
                .find(|c| c.id == cs.column_key)
                .map(|c| c.name.as_str())
                .unwrap_or(cs.column_key.as_str());
            let arrow = if cs.dir == CollectionSortDir::Desc {
                "↓"
            } else {
                "↑"
            };
            format!("{name} {arrow}")
        }
    };

    let pop_id = ui.make_persistent_id("gallery_sort_popup");
    let btn = secondary_button(ui, p, Some(Icon::Sort), &current_label);

    let mut choices: Vec<(Option<CollectionSort>, String)> = vec![
        (None, s.col_sort_manual.to_string()),
        (
            Some(CollectionSort {
                column_key: "__title".into(),
                dir: CollectionSortDir::Asc,
            }),
            s.col_sort_title_asc.to_string(),
        ),
    ];
    for col in &state.doc.columns {
        if col.col_type == ColumnType::Number {
            choices.push((
                Some(CollectionSort {
                    column_key: col.id.clone(),
                    dir: CollectionSortDir::Desc,
                }),
                format!("{} ↓", col.name),
            ));
            choices.push((
                Some(CollectionSort {
                    column_key: col.id.clone(),
                    dir: CollectionSortDir::Asc,
                }),
                format!("{} ↑", col.name),
            ));
        }
    }

    egui::Popup::from_toggle_button_response(&btn)
        .id(pop_id)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(170.0);
            for (opt, label) in choices {
                let active = state.sort == opt;
                if crate::ui::components::context_menu_row(
                    ui,
                    p,
                    if active { Icon::Check } else { Icon::Sort },
                    &label,
                    false,
                )
                .clicked()
                {
                    state.sort = opt;
                    ui.close();
                }
            }
        });
}

pub(crate) fn render_poster_box(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    cover_cache: &mut CoverCache,
    cover_url: &str,
    size: egui::Vec2,
    rounding: f32,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::hover());
    let round = CornerRadius::same((rounding).round().clamp(0.0, 255.0) as u8);
    match cover_cache.get_or_request(ctx, cover_url) {
        CoverLookup::Ready(tex_id) => {
            let tex_size = ctx
                .tex_manager()
                .read()
                .meta(tex_id)
                .map(|m| m.size)
                .unwrap_or([2, 3]);
            let uv = aspect_fill_uv(tex_size, rect.size());
            ui.painter().image(tex_id, rect, uv, Color32::WHITE);
            ui.painter().rect_stroke(
                rect,
                round,
                Stroke::new(1.0_f32, p.border_subtle),
                egui::StrokeKind::Inside,
            );
        }
        _ => {
            ui.painter().rect_filled(rect, round, p.bg_sidebar);
            ui.painter().rect_stroke(
                rect,
                round,
                Stroke::new(1.0_f32, p.border_hairline),
                egui::StrokeKind::Inside,
            );
            let ir = Rect::from_center_size(rect.center(), vec2(24.0, 24.0));
            draw_icon(ui.painter(), ir, Icon::Image, p.text_muted);
        }
    }
    resp
}
