use super::card::render_gallery_card;
use super::media::{
    find_col_id, has_media_columns, record_matches_media_category, resolve_select_label,
};
use super::widgets::render_gallery_sort_picker;
use crate::i18n::{strings, Lang};
use crate::storage::cover_cache::CoverCache;
use crate::ui::collection_view::{CollectionEditorState, CollectionSortDir};
use crate::ui::components::primary_button;
use crate::ui::icons::Icon;
use crate::ui::theme::{font_body, ThemePalette};
use crate::ui::{CollectionAction, UiAction};
use eframe::egui;
use eframe::egui::{vec2, CornerRadius, Margin, Stroke, Ui};
use krono_core::collection::{
    compare_records, record_matches_min_number, record_matches_smart_filter, strip_link_target,
    ColorToken, ColumnType, FieldValue, RecordItem, SelectOption, SortDirection,
};
use krono_core::daily::SimpleDate;

#[allow(clippy::too_many_arguments)]
pub fn render_custom_gallery(
    ctx: &egui::Context,
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    today: SimpleDate,
    state: &mut CollectionEditorState,
    cover_cache: &mut CoverCache,
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let is_media_col = has_media_columns(&state.doc);
    let is_ru = lang == Lang::Ru;

    // For non-media collections keep the compact gallery toolbar;
    // media libraries use the 2-row header in collection_view.rs.
    if !is_media_col {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if primary_button(ui, p, Some(Icon::Plus), s.col_new_card, false).clicked() {
                add_manual_record_and_edit(lang, state, actions);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                render_gallery_sort_picker(ui, p, lang, state);
            });
        });
        ui.add_space(10.0);
    }

    // Filter + sort records
    let genres_col = find_col_id(&state.doc, &["genres", "genre", "жанр"]);
    let q_lower = state.filter_query.trim().to_lowercase();
    let select_f = state
        .select_filter
        .as_ref()
        .map(|(c, o)| (c.as_str(), o.as_str()));
    let min_num_f = state
        .min_number_filter
        .as_ref()
        .map(|(c, v)| (c.as_str(), *v));
    let genre_f = state.genre_filter.as_deref();
    let cat_f = state.media_category_filter.as_deref();
    let mut records: Vec<&RecordItem> = state
        .doc
        .records
        .iter()
        .filter(|rec| {
            let base_ok = record_matches_smart_filter(
                rec,
                &state.doc.columns,
                &q_lower,
                state.date_filter,
                state.tag_filter.as_deref(),
                select_f,
                today,
            ) && record_matches_min_number(rec, min_num_f)
                && record_matches_media_category(rec, cat_f);
            if !base_ok {
                return false;
            }
            if let Some(gf) = genre_f {
                let Some(gcol) = genres_col.as_deref() else {
                    return false;
                };
                let gf_low = gf.trim().to_lowercase();
                let matches_genre = rec.values.get(gcol).is_some_and(|v| {
                    v.as_text().split([',', ';', '/']).any(|part| {
                        krono_core::collection::normalize_genre_label(part, is_ru).to_lowercase()
                            == gf_low
                    })
                });
                if !matches_genre {
                    return false;
                }
            }
            true
        })
        .collect();

    if let Some(sort) = &state.sort {
        let dir = match sort.dir {
            CollectionSortDir::Asc => SortDirection::Asc,
            CollectionSortDir::Desc => SortDirection::Desc,
        };
        records.sort_by(|a, b| compare_records(a, b, &sort.column_key, dir, &state.doc.columns));
    } else {
        records.sort_by_key(|r| (r.order, r.created_at));
    }

    if records.is_empty() {
        egui::Frame::NONE
            .fill(p.bg_sidebar)
            .stroke(Stroke::new(1.0_f32, p.border_hairline))
            .corner_radius(CornerRadius::same(10))
            .inner_margin(Margin::same(24))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.vertical_centered(|ui| {
                    ui.label(
                        egui::RichText::new(s.col_gallery_empty)
                            .font(font_body(13.5))
                            .color(p.text_muted),
                    );
                });
            });
        return;
    }

    let poster_col = find_col_id(&state.doc, &["poster_path", "poster", "cover"]);
    let rating_col = find_col_id(&state.doc, &["rating", "score", "оценка"]);
    let year_col = find_col_id(&state.doc, &["year", "год"]);
    let progress_col = find_col_id(&state.doc, &["progress", "прогресс"]);
    let review_col = find_col_id(&state.doc, &["review", "мини-отзыв", "notes"]);
    let status_col = state.doc.effective_group_column_id().map(str::to_string);
    let note_col = state
        .doc
        .columns
        .iter()
        .find(|c| c.col_type == ColumnType::NoteLink)
        .map(|c| c.id.clone());

    let status_options: Vec<SelectOption> = status_col
        .as_deref()
        .and_then(|cid| state.doc.columns.iter().find(|c| c.id == cid))
        .map(|c| c.options.clone())
        .unwrap_or_default();

    let gap = 14.0_f32;
    let mut open_record_id: Option<String> = None;
    let mut ctx_action: Option<GalleryCardContextAction> = None;

    let avail_w = ui.available_width().max(180.0);
    let cols = (((avail_w + gap) / (186.0 + gap)).floor() as usize).max(1);
    let card_w =
        ((avail_w - gap * (cols.saturating_sub(1) as f32)) / cols as f32).clamp(140.0, 240.0);
    let poster_h = (card_w * 1.5).round();

    let mut kb_moved = false;
    let modal_open = state.editing_record_id.is_some()
        || state.tmdb_ui.search_open
        || state.tmdb_ui.recs_open
        || state.editing_column_id.is_some()
        || state.adding_field_open;
    if !modal_open && !ctx.egui_wants_keyboard_input() && !records.is_empty() {
        let cur_idx = state
            .kb_selected_record_id
            .as_deref()
            .and_then(|id| records.iter().position(|r| r.id == id));
        let (left, right, up, down, enter, esc) = ctx.input(|i| {
            (
                i.key_pressed(egui::Key::ArrowLeft),
                i.key_pressed(egui::Key::ArrowRight),
                i.key_pressed(egui::Key::ArrowUp),
                i.key_pressed(egui::Key::ArrowDown),
                i.key_pressed(egui::Key::Enter),
                i.key_pressed(egui::Key::Escape),
            )
        });
        if esc && state.kb_selected_record_id.is_some() {
            state.kb_selected_record_id = None;
        } else if enter {
            if let Some(idx) = cur_idx {
                open_record_id = Some(records[idx].id.clone());
            }
        } else if left || right || up || down {
            let len = records.len();
            let next_idx = match cur_idx {
                None => 0,
                Some(idx) => {
                    if right {
                        (idx + 1).min(len - 1)
                    } else if left {
                        idx.saturating_sub(1)
                    } else if down {
                        (idx + cols).min(len - 1)
                    } else {
                        idx.saturating_sub(cols)
                    }
                }
            };
            state.kb_selected_record_id = Some(records[next_idx].id.clone());
            kb_moved = true;
        }
    }
    let kb_selected_id = state.kb_selected_record_id.clone();

    let total_rows = records.len().div_ceil(cols);
    let card_h = poster_h + 118.0;
    let row_h = card_h + gap;

    let mut sa = egui::ScrollArea::vertical()
        .id_salt("c_gallery_scroll")
        .auto_shrink([false, false]);
    if kb_moved {
        if let Some(sel_idx) = kb_selected_id
            .as_deref()
            .and_then(|id| records.iter().position(|r| r.id == id))
        {
            let target_row = sel_idx / cols;
            sa = sa.vertical_scroll_offset((target_row as f32 * row_h - 80.0).max(0.0));
        }
    }

    sa.show_rows(ui, row_h, total_rows, |ui, row_range| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for row_idx in row_range {
            let start = row_idx * cols;
            let end = (start + cols).min(records.len());
            let row = &records[start..end];
            ui.allocate_ui_with_layout(
                vec2(ui.available_width(), row_h),
                egui::Layout::top_down(egui::Align::LEFT),
                |ui| {
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for rec in row {
                            let media_type = rec
                                .values
                                .get("media_type")
                                .map(FieldValue::as_text)
                                .unwrap_or_default();
                            let meta = GalleryCardMeta {
                                poster: poster_col
                                    .as_deref()
                                    .and_then(|c| rec.values.get(c))
                                    .map(|v| v.as_text())
                                    .unwrap_or_default(),
                                rating: rating_col
                                    .as_deref()
                                    .and_then(|c| rec.values.get(c))
                                    .and_then(|v| v.as_number()),
                                year: year_col
                                    .as_deref()
                                    .and_then(|c| rec.values.get(c))
                                    .map(|v| v.as_text())
                                    .unwrap_or_default(),
                                progress: if media_type == "movie" {
                                    String::new()
                                } else {
                                    progress_col
                                        .as_deref()
                                        .and_then(|c| rec.values.get(c))
                                        .map(|v| v.as_text())
                                        .unwrap_or_default()
                                },
                                review: review_col
                                    .as_deref()
                                    .and_then(|c| rec.values.get(c))
                                    .map(|v| v.as_text())
                                    .filter(|t| !t.trim().is_empty())
                                    .unwrap_or_else(|| rec.description.clone()),
                                status_opt: status_col
                                    .as_deref()
                                    .and_then(|cid| resolve_select_label(&state.doc, rec, cid)),
                                note_path: note_col
                                    .as_deref()
                                    .and_then(|cid| rec.values.get(cid))
                                    .map(|v| strip_link_target(&v.as_text()).to_string())
                                    .filter(|s| !s.trim().is_empty()),
                            };
                            let ctx_cfg = GalleryCardCtxConfig {
                                status_col: status_col.as_deref(),
                                status_options: &status_options,
                                rating_col: rating_col.as_deref(),
                            };
                            let is_kb_sel = kb_selected_id.as_deref() == Some(rec.id.as_str());
                            if render_gallery_card(
                                ctx,
                                ui,
                                p,
                                lang,
                                card_w,
                                poster_h,
                                rec,
                                &meta,
                                &ctx_cfg,
                                cover_cache,
                                is_kb_sel,
                                kb_moved && is_kb_sel,
                                actions,
                                &mut ctx_action,
                            ) {
                                open_record_id = Some(rec.id.clone());
                            }
                        }
                    });
                    ui.add_space(gap);
                },
            );
        }
    });

    if let Some(id) = open_record_id {
        state.editing_record_id = Some(id);
    }
    if let Some(act) = ctx_action {
        match act {
            GalleryCardContextAction::Edit(id) => {
                state.editing_record_id = Some(id);
            }
            GalleryCardContextAction::SetStatus {
                rec_id,
                col_id,
                opt_id,
            } => {
                if let Some(rec) = state.doc.records.iter_mut().find(|r| r.id == rec_id) {
                    rec.values.insert(col_id, FieldValue::Text(opt_id));
                    actions.push(CollectionAction::MarkCollectionDirty.into());
                }
            }
            GalleryCardContextAction::SetRating {
                rec_id,
                col_id,
                rating,
            } => {
                if let Some(rec) = state.doc.records.iter_mut().find(|r| r.id == rec_id) {
                    rec.values.insert(col_id, FieldValue::Number(rating));
                    actions.push(CollectionAction::MarkCollectionDirty.into());
                }
            }
            GalleryCardContextAction::Delete(id) => {
                state.doc.remove_record(&id);
                if state.editing_record_id.as_deref() == Some(id.as_str()) {
                    state.editing_record_id = None;
                }
                actions.push(CollectionAction::MarkCollectionDirty.into());
            }
        }
    }
}

pub(super) fn add_manual_record_and_edit(
    lang: Lang,
    state: &mut CollectionEditorState,
    actions: &mut Vec<UiAction>,
) {
    let title = if lang == Lang::Ru {
        "Новая запись"
    } else {
        "New Item"
    };
    let stage = state.doc.effective_group_column_id().and_then(|gid| {
        state
            .doc
            .columns
            .iter()
            .find(|c| c.id == gid)
            .and_then(|c| c.options.first())
            .map(|o| (gid.to_string(), o.id.clone()))
    });
    let stage_ref = stage.as_ref().map(|(c, o)| (c.as_str(), o.as_str()));
    let new_id = state
        .doc
        .add_record(title, stage_ref, chrono::Utc::now().timestamp());
    state.editing_record_id = Some(new_id);
    actions.push(CollectionAction::MarkCollectionDirty.into());
}

pub(super) enum GalleryCardContextAction {
    Edit(String),
    SetStatus {
        rec_id: String,
        col_id: String,
        opt_id: String,
    },
    SetRating {
        rec_id: String,
        col_id: String,
        rating: f64,
    },
    Delete(String),
}

pub(super) struct GalleryCardCtxConfig<'a> {
    pub(super) status_col: Option<&'a str>,
    pub(super) status_options: &'a [SelectOption],
    pub(super) rating_col: Option<&'a str>,
}

pub(super) struct GalleryCardMeta {
    pub(super) poster: String,
    pub(super) rating: Option<f64>,
    pub(super) year: String,
    pub(super) progress: String,
    pub(super) review: String,
    pub(super) status_opt: Option<(String, ColorToken)>,
    pub(super) note_path: Option<String>,
}
