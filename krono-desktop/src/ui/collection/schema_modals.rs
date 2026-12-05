use crate::i18n::{column_type_label, strings, Lang};
use crate::ui::components::{
    focus_on_modal_open, hairline_h, icon_button, primary_button, reset_focus_gate,
    secondary_button, styled_text_input,
};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::theme::{font_medium, font_semibold, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, CursorIcon, Layout, Margin, Rect,
    Sense, Stroke, Ui,
};
use krono_core::collection::{ColorToken, ColumnType};

use super::widgets::column_type_icon;
use super::CollectionEditorState;

use crate::ui::CollectionAction;

pub(super) fn render_column_schema_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CollectionEditorState,
    actions: &mut Vec<UiAction>,
) {
    let Some(col_id) = state.editing_column_id.clone() else {
        return;
    };
    let s = strings(lang);
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.editing_column_id = None;
        return;
    }

    let screen = ctx.viewport_rect();
    let max_alpha = if p.is_dark { 135.0 } else { 75.0 };
    let mut close_modal = false;
    egui::Area::new(egui::Id::unique("c_col_modal_bg"))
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

    let mut dirty = false;
    let mut move_col_dir: Option<isize> = None;
    let mut delete_col = false;
    let mut move_opt: Option<(String, isize)> = None;
    let mut delete_opt: Option<String> = None;
    let mut add_opt: Option<(String, ColorToken)> = None;

    egui::Area::new(egui::Id::unique("c_col_schema_win"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    let modal_w = 420.0_f32.min((screen.width() - 40.0).max(260.0));
                    ui.set_width(modal_w);

                    let Some(col) = state.doc.columns.iter_mut().find(|c| c.id == col_id) else {
                        close_modal = true;
                        return;
                    };

                    ui.horizontal(|ui| {
                        ui.label(
                            egui::RichText::new(s.col_schema_title)
                                .font(font_semibold(16.0))
                                .color(p.text_primary),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, p, Icon::Close, s.tooltip_close, false).clicked() {
                                close_modal = true;
                            }
                            if icon_button(ui, p, Icon::ChevronRight, "->", false).clicked() {
                                move_col_dir = Some(1);
                            }
                            if icon_button(ui, p, Icon::ChevronLeft, "<-", false).clicked() {
                                move_col_dir = Some(-1);
                            }
                        });
                    });
                    ui.add_space(10.0);

                    ui.label(
                        egui::RichText::new(s.col_field_name)
                            .font(font_medium(12.0))
                            .color(p.text_secondary),
                    );
                    ui.add_space(4.0);
                    if styled_text_input(ui, p, &mut col.name, "", false, f32::INFINITY).changed() {
                        dirty = true;
                    }

                    ui.add_space(10.0);
                    ui.label(
                        egui::RichText::new(s.col_field_type)
                            .font(font_medium(12.0))
                            .color(p.text_secondary),
                    );
                    ui.add_space(4.0);
                    let prev_ct = col.col_type;
                    if render_column_type_picker(ui, p, lang, 124.0, &mut col.col_type) {
                        if col.col_type != prev_ct
                            && col.col_type == ColumnType::Select
                            && col.options.is_empty()
                        {
                            add_opt = Some((
                                if lang == Lang::Ru {
                                    "Вариант 1".into()
                                } else {
                                    "Option 1".into()
                                },
                                ColorToken::Blue,
                            ));
                        }
                        dirty = true;
                    }

                    if col.col_type == ColumnType::Select {
                        ui.add_space(12.0);
                        ui.label(
                            egui::RichText::new(s.col_options_title)
                                .font(font_medium(12.0))
                                .color(p.text_secondary),
                        );
                        ui.add_space(6.0);
                        let opt_len = col.options.len();
                        for (oi, opt) in col.options.iter_mut().enumerate() {
                            ui.horizontal(|ui| {
                                let (_, dot, _) = p.token_colors(opt.color);
                                let (dr, dresp) =
                                    ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                                ui.painter().circle_filled(dr.center(), 6.0, dot);
                                if dresp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                                    let next_idx = (ColorToken::ALL
                                        .iter()
                                        .position(|c| *c == opt.color)
                                        .unwrap_or(0)
                                        + 1)
                                        % ColorToken::ALL.len();
                                    opt.color = ColorToken::ALL[next_idx];
                                    dirty = true;
                                }
                                if styled_text_input(
                                    ui,
                                    p,
                                    &mut opt.label,
                                    "",
                                    false,
                                    modal_w - 134.0,
                                )
                                .changed()
                                {
                                    dirty = true;
                                }
                                if oi > 0
                                    && icon_button(ui, p, Icon::ChevronLeft, "<-", false).clicked()
                                {
                                    move_opt = Some((opt.id.clone(), -1));
                                }
                                if oi + 1 < opt_len
                                    && icon_button(ui, p, Icon::ChevronRight, "->", false).clicked()
                                {
                                    move_opt = Some((opt.id.clone(), 1));
                                }
                                if opt_len > 1
                                    && icon_button(ui, p, Icon::Trash, s.delete_btn, false)
                                        .clicked()
                                {
                                    delete_opt = Some(opt.id.clone());
                                }
                            });
                            ui.add_space(4.0);
                        }

                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            styled_text_input(
                                ui,
                                p,
                                &mut state.new_option_label,
                                s.col_option_hint,
                                false,
                                modal_w - 140.0,
                            );
                            if secondary_button(ui, p, Some(Icon::Plus), s.col_add_option).clicked()
                                && !state.new_option_label.trim().is_empty()
                            {
                                add_opt = Some((
                                    state.new_option_label.trim().to_string(),
                                    state.new_option_color,
                                ));
                                state.new_option_label.clear();
                            }
                        });
                    }

                    ui.add_space(16.0);
                    hairline_h(ui, p);
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        if secondary_button(ui, p, Some(Icon::Trash), s.col_delete_field).clicked()
                        {
                            delete_col = true;
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if primary_button(ui, p, None, s.apply_btn, false).clicked() {
                                close_modal = true;
                            }
                        });
                    });
                });
        });

    if let Some((lbl, ctok)) = add_opt {
        state.doc.add_select_option(&col_id, &lbl, ctok);
        dirty = true;
    }
    if let Some((oid, d)) = move_opt {
        state.doc.move_select_option(&col_id, &oid, d);
        dirty = true;
    }
    if let Some(oid) = delete_opt {
        state.doc.remove_select_option(&col_id, &oid);
        dirty = true;
    }
    if let Some(d) = move_col_dir {
        state.doc.move_column(&col_id, d);
        dirty = true;
    }
    if delete_col {
        state.doc.remove_column(&col_id);
        state.editing_column_id = None;
        dirty = true;
    } else if close_modal {
        state.editing_column_id = None;
    }
    if dirty {
        actions.push(CollectionAction::MarkCollectionDirty.into());
    }
}

pub(super) fn render_add_field_modal(
    ctx: &egui::Context,
    p: &ThemePalette,
    lang: Lang,
    state: &mut CollectionEditorState,
    actions: &mut Vec<UiAction>,
) {
    let gate_id = egui::Id::unique("col_add_field_foc_gate");
    if !state.adding_field_open {
        reset_focus_gate(ctx, gate_id);
        return;
    }
    let s = strings(lang);
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        state.adding_field_open = false;
        return;
    }

    let screen = ctx.viewport_rect();
    let max_alpha = if p.is_dark { 135.0 } else { 75.0 };
    egui::Area::new(egui::Id::unique("c_add_field_bg"))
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
                state.adding_field_open = false;
            }
        });

    egui::Area::new(egui::Id::unique("c_add_field_win"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            egui::Frame::NONE
                .fill(p.bg_elevated)
                .stroke(Stroke::new(1.0_f32, p.border_subtle))
                .corner_radius(CornerRadius::same(12))
                .shadow(p.shadow_floating)
                .inner_margin(Margin::same(20))
                .show(ui, |ui| {
                    let modal_w = 380.0_f32.min((screen.width() - 40.0).max(240.0));
                    ui.set_width(modal_w);
                    ui.label(
                        egui::RichText::new(s.col_add_field)
                            .font(font_semibold(16.0))
                            .color(p.text_primary),
                    );
                    ui.add_space(10.0);
                    let r = styled_text_input(
                        ui,
                        p,
                        &mut state.new_field_name,
                        s.col_field_name,
                        false,
                        f32::INFINITY,
                    );
                    focus_on_modal_open(ui.ctx(), gate_id, r.id);
                    ui.add_space(10.0);
                    render_column_type_picker(ui, p, lang, 114.0, &mut state.new_field_type);

                    ui.add_space(14.0);
                    let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    ui.horizontal(|ui| {
                        if (primary_button(ui, p, None, s.create_btn, false).clicked() || enter)
                            && !state.new_field_name.trim().is_empty()
                        {
                            let name = state.new_field_name.trim().to_string();
                            state
                                .doc
                                .add_column(&name, state.new_field_type, lang == Lang::Ru);
                            state.new_field_name.clear();
                            state.adding_field_open = false;
                            actions.push(CollectionAction::MarkCollectionDirty.into());
                        }
                        if secondary_button(ui, p, None, s.cancel_btn).clicked() {
                            state.adding_field_open = false;
                        }
                    });
                });
        });
}

fn render_column_type_picker(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    tile_w: f32,
    current: &mut ColumnType,
) -> bool {
    let mut changed = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for ct in ColumnType::ALL {
            let active = *current == ct;
            let (rect, resp) = ui.allocate_exact_size(vec2(tile_w, 28.0), Sense::click());
            ui.painter().rect_filled(
                rect,
                CornerRadius::same(6),
                if active { p.accent_soft } else { p.bg_input },
            );
            ui.painter().rect_stroke(
                rect,
                CornerRadius::same(6),
                Stroke::new(1.0_f32, if active { p.accent } else { p.border_hairline }),
                egui::StrokeKind::Inside,
            );
            let fg = if active {
                p.accent_text
            } else {
                p.text_secondary
            };
            draw_icon(
                ui.painter(),
                Rect::from_center_size(pos2(rect.left() + 13.5, rect.center().y), vec2(12.0, 12.0)),
                column_type_icon(ct),
                fg,
            );
            let g = ui.painter().layout_no_wrap(
                column_type_label(lang, ct).to_string(),
                font_medium(11.5),
                fg,
            );
            ui.painter().galley(
                pos2(rect.left() + 25.0, rect.center().y - g.size().y * 0.5),
                g,
                fg,
            );
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !active {
                *current = ct;
                changed = true;
            }
        }
    });
    changed
}
