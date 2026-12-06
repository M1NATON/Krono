use crate::i18n::{strings, Lang};
use crate::storage::cover_cache::CoverCache;
use crate::ui::collection_gallery::{has_media_columns, media_creator_label, render_poster_box};
use crate::ui::components::{
    focus_on_modal_open, hairline_h, icon_button, normalize_tag_input, primary_button,
    secondary_button, styled_text_input, tag_autocomplete_input, tag_chip,
};
use crate::ui::icons::{draw_icon, paint_star, Icon};
use crate::ui::theme::{font_body, font_medium, font_mono, font_semibold, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Layout, Margin, Sense,
    Stroke, Ui,
};
use krono_core::{
    collection::{strip_link_target, ChecklistItem, ColumnDef, ColumnType, FieldValue, RecordItem},
    note::NoteMeta,
};

use super::table::render_inline_field_cell;
use super::widgets::{column_type_icon, render_custom_checkbox};
use super::CollectionEditorState;

use crate::ui::CollectionAction;
use crate::ui::NoteAction;

#[allow(clippy::too_many_arguments)] // Internal UI collection modal renderer
pub(super) fn render_record_detail_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CollectionEditorState,
    all_notes: &[NoteMeta],
    available_tags: &[String],
    cover_cache: &mut CoverCache,
    actions: &mut Vec<UiAction>,
) {
    let Some(rec_id) = state.editing_record_id.clone() else {
        return;
    };
    let s = strings(lang);
    let is_media_col = has_media_columns(&state.doc);

    let screen = ctx.viewport_rect();
    let max_alpha = if p.is_dark { 135.0 } else { 75.0 };
    let mut close_modal = false;

    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !state.modal_editing_cover_url {
        close_modal = true;
    }

    egui::Area::new(egui::Id::unique("c_rec_modal_bg"))
        .order(egui::Order::Middle)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            let r = ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(
                screen,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, max_alpha as u8),
            );
            if r.clicked() {
                close_modal = true;
            }
        });

    let cols_snapshot = state.doc.columns.clone();
    let mut dirty = false;
    let mut delete_me = false;

    let top_y = ((screen.height() - 560.0) * 0.5).clamp(20.0, 96.0);

    egui::Area::new(egui::Id::unique("c_rec_detail_win"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, vec2(0.0, top_y))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    let target_w: f32 = if is_media_col { 640.0 } else { 560.0 };
                    let modal_w = target_w.min((screen.width() - 36.0).max(260.0));
                    let scroll_max_h = (screen.height() - top_y - 24.0 - 156.0).max(140.0);
                    ui.set_width(modal_w);

                    let mut modal_note_search = std::mem::take(&mut state.modal_note_search);
                    let mut editing_cover_url = state.modal_editing_cover_url;

                    let Some(rec) = state.doc.records.iter_mut().find(|r| r.id == rec_id) else {
                        state.modal_note_search = modal_note_search;
                        close_modal = true;
                        return;
                    };

                    let linked_note_path =
                        resolve_record_linked_note_path(&cols_snapshot, rec, all_notes);

                    ui.horizontal(|ui| {
                        let r = ui.add(
                            egui::TextEdit::singleline(&mut rec.title)
                                .frame(egui::Frame::NONE)
                                .font(font_semibold(19.0))
                                .text_color(p.text_primary)
                                .hint_text(s.col_card_title_hint)
                                .desired_width((modal_w - 72.0).max(140.0)),
                        );
                        focus_on_modal_open(
                            ui.ctx(),
                            egui::Id::unique(("record_modal_title_focus_gate", &rec_id)),
                            r.id,
                        );
                        if r.changed() {
                            dirty = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::Close, s.tooltip_close, false).clicked() {
                                close_modal = true;
                            }
                            if is_media_col {
                                if let Some(ref note_path) = linked_note_path {
                                    if icon_button(
                                        ui,
                                        p,
                                        Icon::Document,
                                        s.col_ctx_open_note,
                                        false,
                                    )
                                    .clicked()
                                    {
                                        actions
                                            .push(NoteAction::OpenNote(note_path.clone()).into());
                                        close_modal = true;
                                    }
                                } else if icon_button(
                                    ui,
                                    p,
                                    Icon::FilePlus,
                                    s.col_create_review_note,
                                    false,
                                )
                                .clicked()
                                {
                                    actions.push(
                                        CollectionAction::CreateMediaReviewNote(rec_id.clone())
                                            .into(),
                                    );
                                }
                            } else if icon_button(
                                ui,
                                p,
                                Icon::FilePlus,
                                s.tasks_convert_to_note,
                                false,
                            )
                            .clicked()
                            {
                                actions.push(
                                    CollectionAction::ConvertRecordToNote {
                                        record_id: rec_id.clone(),
                                    }
                                    .into(),
                                );
                            }
                        });
                    });
                    ui.add_space(10.0);
                    hairline_h(ui, p);
                    ui.add_space(12.0);

                    let media_type = rec
                        .values
                        .get("media_type")
                        .map(FieldValue::as_text)
                        .unwrap_or_default()
                        .trim()
                        .to_lowercase();
                    let use_two_cols = is_media_col && modal_w >= 480.0;
                    let props_w = if use_two_cols {
                        (modal_w - 184.0).max(220.0)
                    } else {
                        modal_w
                    };

                    egui::ScrollArea::vertical()
                        .id_salt("c_rec_modal_scroll")
                        .auto_shrink([false, true])
                        .max_height(scroll_max_h)
                        .show(ui, |ui| {
                            let mut tech_col_indices: Vec<usize> = Vec::new();

                            if use_two_cols {
                                ui.horizontal_top(|ui| {
                                    ui.allocate_ui_with_layout(
                                        vec2(props_w, 10.0),
                                        Layout::top_down(Align::LEFT),
                                        |ui| {
                                            render_record_props_list(
                                                ui,
                                                p,
                                                lang,
                                                is_media_col,
                                                &media_type,
                                                &cols_snapshot,
                                                rec,
                                                &mut dirty,
                                                all_notes,
                                                &mut modal_note_search,
                                                actions,
                                                &mut tech_col_indices,
                                                props_w,
                                            );
                                        },
                                    );
                                    ui.add_space(16.0);
                                    ui.allocate_ui_with_layout(
                                        vec2(162.0, 280.0),
                                        Layout::top_down(Align::Center),
                                        |ui| {
                                            let poster_url = rec
                                                .values
                                                .get("poster_path")
                                                .map(FieldValue::as_text)
                                                .unwrap_or_default();
                                            let poster_resp = render_poster_box(
                                                ctx,
                                                ui,
                                                p,
                                                cover_cache,
                                                &poster_url,
                                                vec2(160.0, 240.0),
                                                10.0,
                                            );
                                            ui.add_space(6.0);
                                            let btn_lbl = if poster_url.trim().is_empty() {
                                                s.media_add_cover
                                            } else {
                                                s.media_change_cover
                                            };
                                            if (poster_resp.hovered()
                                                || poster_url.trim().is_empty()
                                                || editing_cover_url)
                                                && secondary_button(
                                                    ui,
                                                    p,
                                                    Some(Icon::Image),
                                                    btn_lbl,
                                                )
                                                .clicked()
                                            {
                                                editing_cover_url = !editing_cover_url;
                                            }
                                            if editing_cover_url {
                                                ui.add_space(4.0);
                                                let mut url_edit = poster_url;
                                                let r = styled_text_input(
                                                    ui,
                                                    p,
                                                    &mut url_edit,
                                                    s.media_manual_cover_url,
                                                    false,
                                                    160.0,
                                                );
                                                if r.changed() {
                                                    if url_edit.trim().is_empty() {
                                                        rec.values.remove("poster_path");
                                                    } else {
                                                        rec.values.insert(
                                                            "poster_path".into(),
                                                            FieldValue::Text(
                                                                url_edit.trim().to_string(),
                                                            ),
                                                        );
                                                    }
                                                    dirty = true;
                                                }
                                            }
                                        },
                                    );
                                });
                            } else {
                                render_record_props_list(
                                    ui,
                                    p,
                                    lang,
                                    is_media_col,
                                    &media_type,
                                    &cols_snapshot,
                                    rec,
                                    &mut dirty,
                                    all_notes,
                                    &mut modal_note_search,
                                    actions,
                                    &mut tech_col_indices,
                                    props_w,
                                );
                            }

                            if !tech_col_indices.is_empty() {
                                ui.add_space(4.0);
                                egui::CollapsingHeader::new(
                                    egui::RichText::new(s.col_tech_fields)
                                        .font(font_medium(12.0))
                                        .color(p.text_muted),
                                )
                                .default_open(false)
                                .show(ui, |ui| {
                                    for idx in tech_col_indices {
                                        let col = &cols_snapshot[idx];
                                        ui.horizontal(|ui| {
                                            ui.allocate_ui_with_layout(
                                                vec2(120.0, 26.0),
                                                Layout::left_to_right(Align::Center),
                                                |ui| {
                                                    let (ir, _) = ui.allocate_exact_size(
                                                        vec2(14.0, 14.0),
                                                        Sense::hover(),
                                                    );
                                                    draw_icon(
                                                        ui.painter(),
                                                        ir,
                                                        column_type_icon(col.col_type),
                                                        p.text_muted,
                                                    );
                                                    ui.add_space(4.0);
                                                    ui.label(
                                                        egui::RichText::new(&col.name)
                                                            .font(font_body(12.0))
                                                            .color(p.text_muted),
                                                    );
                                                },
                                            );
                                            if render_inline_field_cell(
                                                ui,
                                                p,
                                                lang,
                                                "mdl",
                                                col,
                                                rec,
                                                (modal_w - 140.0).max(120.0),
                                                all_notes,
                                                &mut modal_note_search,
                                                actions,
                                            ) {
                                                dirty = true;
                                            }
                                        });
                                    }
                                });
                            }

                            ui.add_space(10.0);
                            // Tags row
                            ui.horizontal_wrapped(|ui| {
                                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                                let mut remove_tag: Option<usize> = None;
                                for (ti, tag) in rec.tags.iter().enumerate() {
                                    let (_, rm) = tag_chip(ui, p, tag, true);
                                    if rm {
                                        remove_tag = Some(ti);
                                    }
                                }
                                if let Some(ti) = remove_tag {
                                    rec.tags.remove(ti);
                                    dirty = true;
                                }
                                if let Some(new_tag) = tag_autocomplete_input(
                                    ui,
                                    p,
                                    lang,
                                    ("c_rec_tag_inp", &rec_id),
                                    &mut state.modal_new_tag,
                                    s.add_tag_hint,
                                    128.0,
                                    available_tags,
                                    &rec.tags,
                                ) {
                                    let clean = normalize_tag_input(&new_tag);
                                    if !clean.is_empty()
                                        && !rec.tags.iter().any(|t| normalize_tag_input(t) == clean)
                                    {
                                        rec.tags.push(clean);
                                        dirty = true;
                                    }
                                    state.modal_new_tag.clear();
                                }
                            });

                            ui.add_space(12.0);
                            // Description
                            ui.label(
                                egui::RichText::new(s.col_record_desc)
                                    .font(font_medium(12.0))
                                    .color(p.text_muted),
                            );
                            ui.add_space(4.0);
                            egui::Frame::NONE
                                .fill(p.bg_input)
                                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                                .corner_radius(CornerRadius::same(8))
                                .inner_margin(Margin::same(10))
                                .show(ui, |ui| {
                                    let ed_id = egui::Id::unique(("col_rec_desc", &rec.id));
                                    let (sc_changed, did_undo) =
                                        crate::ui::markdown_editor::handle_unicode_text_shortcuts(
                                            ui,
                                            ed_id,
                                            &mut rec.description,
                                        );
                                    let dr = ui.add(
                                        egui::TextEdit::multiline(&mut rec.description)
                                            .id(ed_id)
                                            .frame(egui::Frame::NONE)
                                            .desired_rows(3)
                                            .desired_width(f32::INFINITY)
                                            .hint_text(s.col_record_desc_hint)
                                            .font(font_body(13.0))
                                            .text_color(p.text_primary),
                                    );
                                    crate::ui::markdown_editor::finish_unicode_text_shortcuts(
                                        ui,
                                        ed_id,
                                        &rec.description,
                                        dr.changed(),
                                        did_undo,
                                    );
                                    if sc_changed || dr.changed() {
                                        dirty = true;
                                    }
                                });

                            ui.add_space(12.0);
                            // Checklist
                            ui.label(
                                egui::RichText::new(s.col_record_checklist)
                                    .font(font_medium(12.0))
                                    .color(p.text_muted),
                            );
                            ui.add_space(4.0);
                            let mut rm_chk: Option<usize> = None;
                            for (ci, item) in rec.checklist.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    if render_custom_checkbox(
                                        ui,
                                        p,
                                        ("mdl_chk", &rec.id, ci),
                                        &mut item.done,
                                    ) {
                                        dirty = true;
                                    }
                                    let cr = ui.add(
                                        egui::TextEdit::singleline(&mut item.text)
                                            .frame(egui::Frame::NONE)
                                            .font(font_body(13.0))
                                            .text_color(if item.done {
                                                p.text_muted
                                            } else {
                                                p.text_primary
                                            })
                                            .desired_width((modal_w - 86.0).max(120.0)),
                                    );
                                    if cr.changed() {
                                        dirty = true;
                                    }
                                    if icon_button(ui, p, Icon::Close, s.delete_btn, false)
                                        .clicked()
                                    {
                                        rm_chk = Some(ci);
                                    }
                                });
                            }
                            if let Some(ci) = rm_chk {
                                rec.checklist.remove(ci);
                                dirty = true;
                            }
                            ui.horizontal(|ui| {
                                let ir = styled_text_input(
                                    ui,
                                    p,
                                    &mut state.modal_new_check_item,
                                    s.col_record_item_hint,
                                    false,
                                    (modal_w - 110.0).max(140.0),
                                );
                                let enter = ir.lost_focus()
                                    && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                if (secondary_button(
                                    ui,
                                    p,
                                    Some(Icon::Plus),
                                    s.col_record_add_item,
                                )
                                .clicked()
                                    || enter)
                                    && !state.modal_new_check_item.trim().is_empty()
                                {
                                    rec.checklist.push(ChecklistItem {
                                        text: state.modal_new_check_item.trim().to_string(),
                                        done: false,
                                    });
                                    state.modal_new_check_item.clear();
                                    dirty = true;
                                }
                            });
                        });

                    ui.add_space(14.0);
                    hairline_h(ui, p);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if secondary_button(ui, p, Some(Icon::Trash), s.col_record_delete).clicked()
                        {
                            delete_me = true;
                        }
                        if let Some(note_path) = linked_note_path {
                            if secondary_button(ui, p, Some(Icon::Document), s.col_ctx_open_note)
                                .clicked()
                            {
                                actions.push(NoteAction::OpenNote(note_path).into());
                                close_modal = true;
                            }
                        } else if secondary_button(
                            ui,
                            p,
                            Some(Icon::FilePlus),
                            s.col_create_review_note,
                        )
                        .clicked()
                        {
                            actions.push(
                                CollectionAction::CreateMediaReviewNote(rec_id.clone()).into(),
                            );
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if primary_button(ui, p, None, s.apply_btn, false).clicked() {
                                close_modal = true;
                            }
                        });
                    });

                    state.modal_note_search = modal_note_search;
                    state.modal_editing_cover_url = editing_cover_url;
                });
        });

    if delete_me {
        state.doc.remove_record(&rec_id);
        state.editing_record_id = None;
        state.modal_editing_cover_url = false;
        state.modal_new_tag.clear();
        dirty = true;
    } else if close_modal {
        state.editing_record_id = None;
        state.modal_editing_cover_url = false;
        state.modal_new_tag.clear();
    }
    if dirty {
        actions.push(CollectionAction::MarkCollectionDirty.into());
    }
}

#[allow(clippy::too_many_arguments)]
fn render_record_props_list(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    is_media_col: bool,
    media_type: &str,
    cols_snapshot: &[ColumnDef],
    rec: &mut RecordItem,
    dirty: &mut bool,
    all_notes: &[NoteMeta],
    modal_note_search: &mut String,
    actions: &mut Vec<UiAction>,
    tech_col_indices: &mut Vec<usize>,
    col_w: f32,
) {
    let s = strings(lang);
    ui.label(
        egui::RichText::new(s.col_record_props)
            .font(font_medium(12.0))
            .color(p.text_muted),
    );
    ui.add_space(6.0);
    for (idx, col) in cols_snapshot.iter().enumerate() {
        if col.id == "tmdb_id" || col.id == "poster_path" {
            tech_col_indices.push(idx);
            continue;
        }
        if is_media_col && col.id == "progress" && media_type == "movie" {
            continue;
        }
        let label_text = if is_media_col && col.id == "director" {
            media_creator_label(media_type, s)
        } else {
            col.name.as_str()
        };
        ui.horizontal(|ui| {
            ui.allocate_ui_with_layout(
                vec2(118.0, 26.0),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let (ir, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                    draw_icon(
                        ui.painter(),
                        ir,
                        column_type_icon(col.col_type),
                        p.text_muted,
                    );
                    ui.add_space(4.0);
                    ui.label(
                        egui::RichText::new(label_text)
                            .font(font_body(12.5))
                            .color(p.text_secondary),
                    );
                },
            );
            if col.id == "rating" && col.col_type == ColumnType::Number {
                if render_interactive_star_rating(ui, p, rec, &col.id) {
                    *dirty = true;
                }
            } else if col.id == "review" && col.col_type == ColumnType::Text {
                let mut val = rec
                    .values
                    .get(&col.id)
                    .map(FieldValue::as_text)
                    .unwrap_or_default();
                egui::Frame::NONE
                    .fill(p.bg_input)
                    .stroke(Stroke::new(1.0_f32, p.border_subtle))
                    .corner_radius(CornerRadius::same(6))
                    .inner_margin(Margin::same(8))
                    .show(ui, |ui| {
                        let ed_id = egui::Id::unique(("col_rec_prop_ml", &rec.id, &col.id));
                        let (sc_changed, did_undo) =
                            crate::ui::markdown_editor::handle_unicode_text_shortcuts(
                                ui, ed_id, &mut val,
                            );
                        let r = ui.add(
                            egui::TextEdit::multiline(&mut val)
                                .id(ed_id)
                                .frame(egui::Frame::NONE)
                                .desired_rows(3)
                                .desired_width((col_w - 146.0).max(110.0))
                                .hint_text(s.col_record_desc_hint)
                                .font(font_body(12.5))
                                .text_color(p.text_primary),
                        );
                        crate::ui::markdown_editor::finish_unicode_text_shortcuts(
                            ui,
                            ed_id,
                            &val,
                            r.changed(),
                            did_undo,
                        );
                        if sc_changed || r.changed() {
                            if val.trim().is_empty() {
                                rec.values.remove(&col.id);
                            } else {
                                rec.values.insert(col.id.clone(), FieldValue::Text(val));
                            }
                            *dirty = true;
                        }
                    });
            } else if render_inline_field_cell(
                ui,
                p,
                lang,
                "mdl",
                col,
                rec,
                (col_w - 132.0).max(110.0),
                all_notes,
                modal_note_search,
                actions,
            ) {
                *dirty = true;
            }
        });
        ui.add_space(4.0);
    }
}

fn render_interactive_star_rating(
    ui: &mut Ui,
    p: &ThemePalette,
    rec: &mut RecordItem,
    col_id: &str,
) -> bool {
    let cur = rec
        .values
        .get(col_id)
        .and_then(FieldValue::as_number)
        .unwrap_or(0.0)
        .round()
        .clamp(0.0, 10.0) as i32;

    let step_w = 20.0_f32;
    let strip_w = step_w * 10.0;
    let mut clicked_star: Option<i32> = None;

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (strip_rect, strip_resp) = ui.allocate_exact_size(vec2(strip_w, 22.0), Sense::click());
        let hovered_star = if strip_resp.hovered() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
            strip_resp
                .hover_pos()
                .map(|pos| (((pos.x - strip_rect.left()) / step_w).floor() as i32 + 1).clamp(1, 10))
        } else {
            None
        };

        if strip_resp.clicked() {
            let pos = strip_resp
                .interact_pointer_pos()
                .or_else(|| ui.input(|i| i.pointer.interact_pos()));
            if let Some(pos) = pos {
                clicked_star =
                    Some((((pos.x - strip_rect.left()) / step_w).floor() as i32 + 1).clamp(1, 10));
            } else if let Some(h) = hovered_star {
                clicked_star = Some(h);
            }
        }

        let shown = hovered_star.unwrap_or(cur);
        let amber = Color32::from_rgb(245, 158, 11);
        for star in 1..=10 {
            let center = pos2(
                strip_rect.left() + (star as f32 - 0.5) * step_w,
                strip_rect.center().y,
            );
            if star <= shown {
                paint_star(ui.painter(), center, 7.5, amber, None);
            } else {
                paint_star(
                    ui.painter(),
                    center,
                    7.2,
                    Color32::TRANSPARENT,
                    Some(Stroke::new(1.1_f32, p.text_muted)),
                );
            }
        }

        let lbl = if shown > 0 {
            format!("{shown}/10")
        } else {
            "—".to_string()
        };
        let lbl_color = if hovered_star.is_some() {
            amber
        } else if cur > 0 {
            p.text_primary
        } else {
            p.text_muted
        };
        ui.add_sized(
            vec2(42.0, 20.0),
            egui::Label::new(
                egui::RichText::new(lbl)
                    .font(font_mono(12.0))
                    .color(lbl_color),
            ),
        );
    });

    if let Some(star) = clicked_star {
        if star == cur {
            rec.values.remove(col_id);
        } else {
            rec.values
                .insert(col_id.to_string(), FieldValue::Number(f64::from(star)));
        }
        return true;
    }
    false
}

fn resolve_record_linked_note_path(
    cols: &[ColumnDef],
    rec: &RecordItem,
    all_notes: &[NoteMeta],
) -> Option<String> {
    let raw = cols
        .iter()
        .filter(|c| c.col_type == ColumnType::NoteLink)
        .find_map(|c| {
            let txt = rec
                .values
                .get(&c.id)
                .map(FieldValue::as_text)
                .unwrap_or_default();
            let clean = strip_link_target(&txt);
            if clean.is_empty() {
                None
            } else {
                Some(clean.to_string())
            }
        })
        .or_else(|| {
            let txt = rec
                .values
                .get("note")
                .map(FieldValue::as_text)
                .unwrap_or_default();
            let clean = strip_link_target(&txt);
            if clean.is_empty() {
                None
            } else {
                Some(clean.to_string())
            }
        })?;

    if let Some(note) = all_notes
        .iter()
        .find(|n| n.path == raw || n.title.eq_ignore_ascii_case(&raw))
    {
        Some(note.path.clone())
    } else {
        Some(raw)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use krono_core::collection::CollectionDoc;

    #[test]
    fn resolve_record_linked_note_path_finds_linked_note_and_ignores_empty() {
        let cols = vec![ColumnDef {
            id: "note".into(),
            name: "Заметка".into(),
            col_type: ColumnType::NoteLink,
            options: Vec::new(),
            width: 140.0,
        }];
        let mut doc = CollectionDoc::default();
        let id = doc.add_record("Прайм-тайм", None, 1);
        let notes = vec![NoteMeta {
            path: "кинотека/рецензии/прайм-тайм-рецензия.md".into(),
            title: "Прайм-тайм — рецензия".into(),
            status: None,
            tags: Vec::new(),
            excerpt: String::new(),
            modified: 0,
            word_count: 0,
            pinned: false,
            board_order: 0,
        }];

        assert_eq!(
            resolve_record_linked_note_path(&cols, &doc.records[0], &notes),
            None
        );

        let rec = doc.records.iter_mut().find(|r| r.id == id).unwrap();
        rec.values.insert(
            "note".into(),
            FieldValue::Text("[[кинотека/рецензии/прайм-тайм-рецензия.md]]".into()),
        );
        assert_eq!(
            resolve_record_linked_note_path(&cols, rec, &notes),
            Some("кинотека/рецензии/прайм-тайм-рецензия.md".to_string())
        );
    }
}
