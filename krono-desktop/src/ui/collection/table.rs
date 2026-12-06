use crate::i18n::{strings, Lang};
use crate::ui::collection_gallery::record_matches_media_category;
use crate::ui::components::{hairline_h, icon_button, secondary_button};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, with_alpha};
use crate::ui::theme::{font_body, font_medium, font_mono, ThemePalette};
use crate::ui::{CollectionAction, LayoutClass, UiAction};
use eframe::egui::{
    self, pos2, vec2, Align, CornerRadius, CursorIcon, Layout, Margin, Rect, Sense, Stroke, Ui,
};
use krono_core::{
    collection::{
        record_matches_min_number, record_matches_smart_filter, ColumnDef, ColumnType, FieldValue,
        RecordItem,
    },
    daily::SimpleDate,
    note::NoteMeta,
};
use std::hash::Hash;

use super::widgets::{
    column_type_icon, render_custom_checkbox, render_note_link_picker, render_select_pill_picker,
};
use super::{CollectionEditorState, CollectionSort, CollectionSortDir};

#[allow(clippy::too_many_arguments)] // Internal UI collection table renderer
pub(super) fn render_custom_table(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    layout: LayoutClass,
    today: SimpleDate,
    state: &mut CollectionEditorState,
    all_notes: &[NoteMeta],
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let q_lower = state.filter_query.trim().to_lowercase();
    let cols_snapshot = state.doc.columns.clone();
    let sel_filter = state
        .select_filter
        .as_ref()
        .map(|(c, o)| (c.as_str(), o.as_str()));

    let min_num_filter = state
        .min_number_filter
        .as_ref()
        .map(|(c, v)| (c.as_str(), *v));

    let mut visible_indices: Vec<usize> = state
        .doc
        .records
        .iter()
        .enumerate()
        .filter(|(_, rec)| {
            record_matches_smart_filter(
                rec,
                &cols_snapshot,
                &q_lower,
                state.date_filter,
                state.tag_filter.as_deref(),
                sel_filter,
                today,
            ) && record_matches_min_number(rec, min_num_filter)
                && record_matches_media_category(rec, state.media_category_filter.as_deref())
        })
        .map(|(i, _)| i)
        .collect();

    if let Some(ref sort) = state.sort {
        let dir = match sort.dir {
            CollectionSortDir::Asc => krono_core::collection::SortDirection::Asc,
            CollectionSortDir::Desc => krono_core::collection::SortDirection::Desc,
        };
        visible_indices.sort_by(|&ai, &bi| {
            krono_core::collection::compare_records(
                &state.doc.records[ai],
                &state.doc.records[bi],
                &sort.column_key,
                dir,
                &cols_snapshot,
            )
        });
    }

    if layout.is_mobile() || ui.available_width() < 560.0 {
        render_mobile_custom_table(
            ui,
            p,
            lang,
            &cols_snapshot,
            &visible_indices,
            state,
            all_notes,
            actions,
        );
        return;
    }

    let avail_h = (ui.available_height() - 12.0).max(200.0);
    let base_title_w = state.title_col_width.clamp(120.0, 560.0);
    let ops_w = 64.0_f32;
    let cols_sum: f32 = cols_snapshot
        .iter()
        .map(|c| c.width.clamp(90.0, 560.0))
        .sum();
    let base_total_w = base_title_w + ops_w + cols_sum;
    let extra_w = (ui.available_width() - base_total_w - 8.0).max(0.0);
    let title_w = base_title_w + extra_w;
    let total_w = base_total_w + extra_w;

    let mut toggle_sort_col: Option<String> = None;
    let mut delete_rec_id: Option<String> = None;
    let mut open_rec_id: Option<String> = None;
    let mut dirty = false;
    let mut title_width_delta: f32 = 0.0;
    let mut col_width_delta: Option<(usize, f32)> = None;
    let mut resize_stopped = false;

    egui::ScrollArea::horizontal()
        .id_salt("custom_table_h_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let table_w = total_w.max(ui.available_width());
            egui::Frame::NONE
                .fill(p.bg_sidebar)
                .stroke(Stroke::new(1.0_f32, p.border_hairline))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(0, 4))
                .show(ui, |ui| {
                    ui.set_width(table_w);

                    // Header row
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 0.0;
                        if render_table_header_cell(
                            ui,
                            p,
                            title_w - 6.0,
                            Icon::Document,
                            s.table_col_name,
                            state.sort.as_ref().filter(|sr| sr.column_key == "__title"),
                            false,
                        )
                        .0
                        {
                            toggle_sort_col = Some("__title".to_string());
                        }
                        let (tdx, tstop) = render_col_resize_handle(ui, p, "ctbl_resz_title", 34.0);
                        title_width_delta += tdx;
                        resize_stopped |= tstop;

                        for (ci, col) in cols_snapshot.iter().enumerate() {
                            let cw = col.width.clamp(90.0, 560.0);
                            let (sort_hit, cfg_hit) = render_table_header_cell(
                                ui,
                                p,
                                cw - 6.0,
                                column_type_icon(col.col_type),
                                &col.name,
                                state.sort.as_ref().filter(|sr| sr.column_key == col.id),
                                true,
                            );
                            if sort_hit {
                                toggle_sort_col = Some(col.id.clone());
                            }
                            if cfg_hit {
                                state.editing_column_id = Some(col.id.clone());
                            }
                            let (cdx, cstop) =
                                render_col_resize_handle(ui, p, ("ctbl_resz", &col.id), 34.0);
                            if cdx.abs() > 0.0 {
                                col_width_delta = Some((ci, cdx));
                            }
                            resize_stopped |= cstop;
                        }
                        let (ar, aresp) = ui.allocate_exact_size(vec2(ops_w, 34.0), Sense::click());
                        let ig = Rect::from_center_size(ar.center(), vec2(14.0, 14.0));
                        draw_icon(ui.painter(), ig, Icon::Plus, p.text_muted);
                        if aresp
                            .on_hover_cursor(CursorIcon::PointingHand)
                            .on_hover_text(s.col_add_field)
                            .clicked()
                        {
                            state.adding_field_open = true;
                            state.new_field_name.clear();
                        }
                    });
                    hairline_h(ui, p);

                    // Body rows
                    egui::ScrollArea::vertical()
                        .id_salt("custom_table_v_scroll")
                        .max_height((avail_h - 122.0).max(140.0))
                        .auto_shrink([false, false])
                        .show_rows(ui, 37.0, visible_indices.len(), |ui, row_range| {
                            ui.set_width(table_w);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            for row_i in row_range {
                                let idx = visible_indices[row_i];
                                let rec = &mut state.doc.records[idx];
                                ui.horizontal(|ui| {
                                    ui.spacing_mut().item_spacing.x = 0.0;
                                    // Title + detail modal trigger
                                    ui.allocate_ui_with_layout(
                                        vec2(title_w, 36.0),
                                        Layout::left_to_right(Align::Center),
                                        |ui| {
                                            ui.add_space(10.0);
                                            let tr = ui.add(
                                                egui::TextEdit::singleline(&mut rec.title)
                                                    .id(ui.make_persistent_id((
                                                        "col_tbl_title",
                                                        &rec.id,
                                                    )))
                                                    .frame(egui::Frame::NONE)
                                                    .hint_text(s.col_row_title_hint)
                                                    .font(font_medium(13.0))
                                                    .text_color(p.text_primary)
                                                    .desired_width(title_w - 44.0),
                                            );
                                            if tr.changed() {
                                                dirty = true;
                                            }
                                            if icon_button(ui, p, Icon::OutLink, s.open_btn, false)
                                                .clicked()
                                            {
                                                open_rec_id = Some(rec.id.clone());
                                            }
                                        },
                                    );

                                    for col in &cols_snapshot {
                                        let cw = col.width.clamp(90.0, 560.0);
                                        ui.allocate_ui_with_layout(
                                            vec2(cw, 36.0),
                                            Layout::left_to_right(Align::Center),
                                            |ui| {
                                                ui.add_space(6.0);
                                                if render_inline_field_cell(
                                                    ui,
                                                    p,
                                                    lang,
                                                    "tbl",
                                                    col,
                                                    rec,
                                                    cw - 12.0,
                                                    all_notes,
                                                    &mut state.modal_note_search,
                                                    actions,
                                                ) {
                                                    dirty = true;
                                                }
                                            },
                                        );
                                    }

                                    ui.allocate_ui_with_layout(
                                        vec2(ops_w, 36.0),
                                        Layout::centered_and_justified(
                                            egui::Direction::LeftToRight,
                                        ),
                                        |ui| {
                                            if icon_button(ui, p, Icon::Trash, s.delete_btn, false)
                                                .clicked()
                                            {
                                                delete_rec_id = Some(rec.id.clone());
                                            }
                                        },
                                    );
                                });
                                hairline_h(ui, p);
                            }
                        });

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        if secondary_button(ui, p, Some(Icon::Plus), s.col_new_row).clicked() {
                            let row_num = state.doc.records.len() + 1;
                            let title = if lang == Lang::Ru {
                                format!("Запись {row_num}")
                            } else {
                                format!("Item {row_num}")
                            };
                            state
                                .doc
                                .add_record(&title, None, chrono::Utc::now().timestamp());
                            dirty = true;
                        }
                    });
                    ui.add_space(6.0);
                });
        });

    if let Some(key) = toggle_sort_col {
        state.sort = match &state.sort {
            Some(cur) if cur.column_key == key && cur.dir == CollectionSortDir::Asc => {
                Some(CollectionSort {
                    column_key: key,
                    dir: CollectionSortDir::Desc,
                })
            }
            Some(cur) if cur.column_key == key => None,
            _ => Some(CollectionSort {
                column_key: key,
                dir: CollectionSortDir::Asc,
            }),
        };
    }
    if let Some(rid) = delete_rec_id {
        state.doc.remove_record(&rid);
        dirty = true;
    }
    if let Some(rid) = open_rec_id {
        state.modal_new_tag.clear();
        state.editing_record_id = Some(rid);
    }
    if title_width_delta.abs() > 0.0 {
        state.title_col_width = (state.title_col_width + title_width_delta).clamp(120.0, 560.0);
    }
    if let Some((ci, dx)) = col_width_delta {
        if let Some(col) = state.doc.columns.get_mut(ci) {
            col.width = (col.width + dx).clamp(90.0, 560.0);
        }
    }
    if resize_stopped {
        dirty = true;
    }
    if dirty {
        actions.push(CollectionAction::MarkCollectionDirty.into());
    }
}

fn render_col_resize_handle(
    ui: &mut Ui,
    p: &ThemePalette,
    id_salt: impl Hash + std::fmt::Debug,
    height: f32,
) -> (f32, bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(6.0, height), Sense::hover());
    let resp = ui.interact(rect, ui.make_persistent_id(id_salt), Sense::drag());
    let active = resp.hovered() || resp.dragged();
    let line_col = if active { p.accent } else { p.border_hairline };
    ui.painter().line_segment(
        [
            pos2(rect.center().x, rect.top() + 5.0),
            pos2(rect.center().x, rect.bottom() - 5.0),
        ],
        Stroke::new(if active { 2.0_f32 } else { 1.0_f32 }, line_col),
    );
    if active {
        resp.clone().on_hover_cursor(CursorIcon::ResizeHorizontal);
    }
    let dx = if resp.dragged() {
        resp.drag_delta().x
    } else {
        0.0
    };
    (dx, resp.drag_stopped())
}

fn render_table_header_cell(
    ui: &mut Ui,
    p: &ThemePalette,
    width: f32,
    icon: Icon,
    name: &str,
    active_sort: Option<&CollectionSort>,
    show_cfg: bool,
) -> (bool, bool) {
    let mut sort_clicked = false;
    let mut cfg_clicked = false;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
    let hov = anim_bool_eased(ui.ctx(), resp.id.with("hdr"), resp.hovered(), 0.10);
    if hov > 0.01 {
        ui.painter()
            .rect_filled(rect, CornerRadius::same(4), with_alpha(p.bg_hover, hov));
    }

    draw_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.left() + 16.0, rect.center().y), vec2(12.5, 12.5)),
        icon,
        p.text_muted,
    );
    let label = match active_sort {
        Some(sr) if sr.dir == CollectionSortDir::Asc => format!("{name} ^"),
        Some(_) => format!("{name} v"),
        None => name.to_string(),
    };
    let max_lbl_w = (width - if show_cfg { 52.0 } else { 32.0 }).max(24.0);
    let mut job = egui::text::LayoutJob::single_section(
        label,
        egui::TextFormat {
            font_id: font_medium(12.0),
            color: p.text_secondary,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: max_lbl_w,
        max_rows: 1,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let g = ui.fonts_mut(|f| f.layout_job(job));
    ui.painter().galley(
        pos2(rect.left() + 28.0, rect.center().y - g.size().y * 0.5),
        g,
        p.text_secondary,
    );

    if show_cfg {
        let cfg_r =
            Rect::from_center_size(pos2(rect.right() - 14.0, rect.center().y), vec2(20.0, 20.0));
        let cfg_resp = ui.interact(cfg_r, resp.id.with("cfg"), Sense::click());
        draw_icon(
            ui.painter(),
            Rect::from_center_size(cfg_r.center(), vec2(11.5, 11.5)),
            Icon::Settings,
            if cfg_resp.hovered() {
                p.text_primary
            } else {
                p.text_muted
            },
        );
        if cfg_resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            cfg_clicked = true;
        }
    }
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        sort_clicked = true;
    }
    (sort_clicked, cfg_clicked)
}

#[allow(clippy::too_many_arguments)]
fn render_mobile_custom_table(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    cols: &[ColumnDef],
    indices: &[usize],
    state: &mut CollectionEditorState,
    all_notes: &[NoteMeta],
    actions: &mut Vec<UiAction>,
) {
    let s = strings(lang);
    let mut dirty = false;
    let mut open_id: Option<String> = None;

    egui::ScrollArea::vertical()
        .id_salt("mob_ctable_scroll")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for &idx in indices {
                let rec = &mut state.doc.records[idx];
                egui::Frame::NONE
                    .fill(p.bg_card)
                    .stroke(Stroke::new(1.0_f32, p.border_hairline))
                    .corner_radius(CornerRadius::same(9))
                    .inner_margin(Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                egui::RichText::new(&rec.title)
                                    .font(font_medium(14.0))
                                    .color(p.text_primary),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if icon_button(ui, p, Icon::OutLink, s.open_btn, false).clicked() {
                                    open_id = Some(rec.id.clone());
                                }
                            });
                        });
                        if !cols.is_empty() {
                            ui.add_space(6.0);
                        }
                        for col in cols.iter().take(4) {
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(format!("{}:", col.name))
                                        .font(font_body(12.0))
                                        .color(p.text_muted),
                                );
                                if render_inline_field_cell(
                                    ui,
                                    p,
                                    lang,
                                    "mob",
                                    col,
                                    rec,
                                    170.0,
                                    all_notes,
                                    &mut state.modal_note_search,
                                    actions,
                                ) {
                                    dirty = true;
                                }
                            });
                        }
                    });
                ui.add_space(8.0);
            }
            if secondary_button(ui, p, Some(Icon::Plus), s.col_new_row).clicked() {
                let title = if lang == Lang::Ru {
                    format!("Запись {}", state.doc.records.len() + 1)
                } else {
                    format!("Item {}", state.doc.records.len() + 1)
                };
                state
                    .doc
                    .add_record(&title, None, chrono::Utc::now().timestamp());
                dirty = true;
            }
        });

    if let Some(id) = open_id {
        state.modal_new_tag.clear();
        state.editing_record_id = Some(id);
    }
    if dirty {
        actions.push(CollectionAction::MarkCollectionDirty.into());
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn render_inline_field_cell(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    scope: &str,
    col: &ColumnDef,
    rec: &mut RecordItem,
    max_w: f32,
    all_notes: &[NoteMeta],
    note_filter: &mut String,
    actions: &mut Vec<UiAction>,
) -> bool {
    let cell_id = ui.make_persistent_id((scope, &rec.id, &col.id));
    let mut changed = false;
    match col.col_type {
        ColumnType::Text | ColumnType::Date => {
            let mut val = rec
                .values
                .get(&col.id)
                .map(FieldValue::as_text)
                .unwrap_or_default();
            let hint = if col.col_type == ColumnType::Date {
                "YYYY-MM-DD"
            } else {
                "—"
            };
            let font = if col.col_type == ColumnType::Date {
                font_mono(12.0)
            } else {
                font_body(12.5)
            };
            let r = ui.add(
                egui::TextEdit::singleline(&mut val)
                    .id(cell_id.with("txt"))
                    .frame(egui::Frame::NONE)
                    .hint_text(hint)
                    .font(font)
                    .text_color(p.text_primary)
                    .desired_width(max_w),
            );
            if r.changed() {
                if val.is_empty() {
                    rec.values.remove(&col.id);
                } else {
                    rec.values.insert(col.id.clone(), FieldValue::Text(val));
                }
                changed = true;
            }
        }
        ColumnType::Number => {
            let num_id = cell_id.with("num");
            let buf_id = num_id.with("edit_buf");
            let is_focused = ui.ctx().memory(|m| m.has_focus(num_id));
            let mut txt = if is_focused {
                ui.ctx()
                    .data(|d| d.get_temp::<String>(buf_id))
                    .unwrap_or_else(|| {
                        rec.values
                            .get(&col.id)
                            .map(FieldValue::as_text)
                            .unwrap_or_default()
                    })
            } else {
                rec.values
                    .get(&col.id)
                    .map(FieldValue::as_text)
                    .unwrap_or_default()
            };
            let r = ui.add(
                egui::TextEdit::singleline(&mut txt)
                    .id(num_id)
                    .frame(egui::Frame::NONE)
                    .hint_text("0")
                    .font(font_mono(12.5))
                    .text_color(p.text_primary)
                    .desired_width(max_w),
            );
            if r.gained_focus() {
                ui.ctx().data_mut(|d| d.insert_temp(buf_id, txt.clone()));
            }
            if r.changed() {
                ui.ctx().data_mut(|d| d.insert_temp(buf_id, txt.clone()));
                let clean = txt.trim();
                if clean.is_empty() {
                    rec.values.remove(&col.id);
                } else if let Ok(n) = clean.replace(',', ".").parse::<f64>() {
                    rec.values.insert(col.id.clone(), FieldValue::Number(n));
                } else {
                    rec.values
                        .insert(col.id.clone(), FieldValue::Text(clean.to_string()));
                }
                changed = true;
            }
            if r.lost_focus() {
                ui.ctx().data_mut(|d| d.remove::<String>(buf_id));
            }
        }
        ColumnType::Checkbox => {
            let mut val = rec
                .values
                .get(&col.id)
                .map(FieldValue::as_bool)
                .unwrap_or(false);
            if render_custom_checkbox(ui, p, cell_id.with("chk"), &mut val) {
                rec.values.insert(col.id.clone(), FieldValue::Bool(val));
                changed = true;
            }
        }
        ColumnType::Select => {
            let cur = rec
                .values
                .get(&col.id)
                .map(FieldValue::as_text)
                .unwrap_or_default();
            if let Some(next_id) =
                render_select_pill_picker(ui, p, lang, cell_id.with("sel"), col, &cur)
            {
                rec.values.insert(col.id.clone(), FieldValue::Text(next_id));
                changed = true;
            }
        }
        ColumnType::NoteLink => {
            let cur = rec
                .values
                .get(&col.id)
                .map(FieldValue::as_text)
                .unwrap_or_default();
            if let Some(next_val) = render_note_link_picker(
                ui,
                p,
                lang,
                cell_id.with("nl"),
                &cur,
                max_w,
                all_notes,
                note_filter,
                actions,
            ) {
                if next_val.is_empty() {
                    rec.values.remove(&col.id);
                } else {
                    rec.values
                        .insert(col.id.clone(), FieldValue::Text(next_val));
                }
                changed = true;
            }
        }
    }
    changed
}
