use crate::i18n::{strings, Lang};
use crate::ui::components::{hairline_h, icon_button, normalize_tag_input, styled_text_input};
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::{anim_bool_eased, ease_in_out_cubic, lerp_color, with_alpha};
use crate::ui::theme::{font_medium, ThemePalette};
use crate::ui::UiAction;
use eframe::egui::{
    self, pos2, vec2, CornerRadius, CursorIcon, PopupCloseBehavior, Rect, Sense, Stroke, Ui,
};
use krono_core::{
    collection::{strip_link_target, CollectionDoc, ColorToken, ColumnDef, ColumnType},
    note::NoteMeta,
};
use std::hash::Hash;

use crate::ui::NoteAction;

pub(crate) fn render_select_pill_picker(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    id_salt: impl Hash + std::fmt::Debug,
    col: &ColumnDef,
    current_opt_id: &str,
) -> Option<String> {
    let opt = col.options.iter().find(|o| o.id == current_opt_id);
    let (pill_bg, dot_col, text_col) =
        opt.map(|o| p.token_colors(o.color))
            .unwrap_or((p.bg_input, p.text_muted, p.text_muted));
    let label = opt
        .map(|o| o.label.as_str())
        .unwrap_or(if lang == Lang::Ru {
            "Выбрать…"
        } else {
            "Select…"
        });

    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.5), text_col);
    let w = (g.size().x + 32.0).clamp(64.0, 148.0);
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 23.0), Sense::click());
    let hov = anim_bool_eased(ui.ctx(), resp.id.with("hov"), resp.hovered(), 0.10);
    ui.painter().rect_filled(
        rect,
        CornerRadius::same(11),
        lerp_color(pill_bg, p.bg_hover, hov * 0.35),
    );
    ui.painter()
        .circle_filled(pos2(rect.left() + 10.0, rect.center().y), 3.0, dot_col);
    ui.painter().galley(
        pos2(rect.left() + 17.0, rect.center().y - g.size().y * 0.5),
        g,
        text_col,
    );
    draw_icon(
        ui.painter(),
        Rect::from_center_size(pos2(rect.right() - 10.0, rect.center().y), vec2(10.0, 10.0)),
        Icon::ChevronDown,
        text_col,
    );

    let pop_id = ui.make_persistent_id(("sel_pop", id_salt));
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);

    let mut chosen = None;
    egui::Popup::from_toggle_button_response(&resp)
        .id(pop_id)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(148.0);
            for o in &col.options {
                let (obg, odot, otxt) = p.token_colors(o.color);
                let is_sel = o.id == current_opt_id;
                let (r, b) = ui.allocate_exact_size(
                    vec2(ui.available_width().max(136.0), 26.0),
                    Sense::click(),
                );
                if b.hovered() || is_sel {
                    ui.painter().rect_filled(
                        r,
                        CornerRadius::same(5),
                        if is_sel { obg } else { p.bg_hover },
                    );
                }
                ui.painter()
                    .circle_filled(pos2(r.left() + 11.0, r.center().y), 3.2, odot);
                let og = ui.painter().layout_no_wrap(
                    o.label.clone(),
                    font_medium(12.0),
                    if is_sel { otxt } else { p.text_primary },
                );
                ui.painter().galley(
                    pos2(r.left() + 21.0, r.center().y - og.size().y * 0.5),
                    og,
                    p.text_primary,
                );
                if b.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    chosen = Some(o.id.clone());
                    ui.close();
                }
            }
        });
    chosen
}

pub(crate) fn render_custom_checkbox(
    ui: &mut Ui,
    p: &ThemePalette,
    id_salt: impl Hash + std::fmt::Debug,
    checked: &mut bool,
) -> bool {
    let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
    let id = ui.make_persistent_id(id_salt);
    let raw = ui.ctx().animate_bool_with_time(id, *checked, 0.14);
    let t = ease_in_out_cubic(raw);

    let bg = lerp_color(p.bg_input, p.accent, t);
    let stroke = lerp_color(p.border_strong, p.accent, t);
    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    ui.painter().rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.1_f32, stroke),
        egui::StrokeKind::Inside,
    );
    if t > 0.25 {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(rect.center(), vec2(11.5, 11.5)),
            Icon::Check,
            with_alpha(p.accent_on_fill, t),
        );
    }
    if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        *checked = !*checked;
        true
    } else {
        false
    }
}

pub(crate) fn render_color_token_picker(
    ui: &mut Ui,
    p: &ThemePalette,
    current: &mut ColorToken,
) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        for tok in ColorToken::ALL {
            let (_, dot, _) = p.token_colors(tok);
            let sel = *current == tok;
            let (rect, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
            if sel {
                ui.painter().circle_stroke(
                    rect.center(),
                    8.5,
                    Stroke::new(1.6_f32, p.text_primary),
                );
            }
            ui.painter().circle_filled(rect.center(), 6.0, dot);
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !sel {
                *current = tok;
                changed = true;
            }
        }
    });
    changed
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn render_note_link_picker(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    id_salt: impl Hash + std::fmt::Debug,
    current_val: &str,
    max_w: f32,
    all_notes: &[NoteMeta],
    filter_draft: &mut String,
    actions: &mut Vec<UiAction>,
) -> Option<String> {
    let s = strings(lang);
    let target = strip_link_target(current_val);
    let has_val = !target.is_empty();
    let pop_id = ui.make_persistent_id(("nl_pop", id_salt));
    let mut result: Option<String> = None;

    let mut trigger_rect_resp: Option<egui::Response> = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        let label = if has_val {
            target
        } else {
            s.col_record_pick_note
        };
        let fg = if has_val { p.accent_text } else { p.text_muted };
        let bg = if has_val { p.accent_soft } else { p.bg_input };
        let g = ui
            .painter()
            .layout_no_wrap(label.to_string(), font_medium(11.5), fg);
        let pill_w = (g.size().x + 26.0).min((max_w - if has_val { 24.0 } else { 0.0 }).max(64.0));
        let (r, resp) = ui.allocate_exact_size(vec2(pill_w, 23.0), Sense::click());
        ui.painter().rect_filled(r, CornerRadius::same(6), bg);
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(r.left() + 10.0, r.center().y), vec2(11.5, 11.5)),
            Icon::Link,
            fg,
        );
        ui.painter().galley(
            pos2(r.left() + 20.0, r.center().y - g.size().y * 0.5),
            g,
            fg,
        );
        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
        trigger_rect_resp = Some(resp);

        if has_val && icon_button(ui, p, Icon::OutLink, s.col_record_open_note, false).clicked() {
            actions.push(NoteAction::OpenOrCreateWikilink(target.to_string()).into());
        }
    });

    if let Some(ref anchor) = trigger_rect_resp {
        egui::Popup::from_toggle_button_response(anchor)
            .id(pop_id)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.set_min_width(220.0);
                ui.set_max_width(250.0);
                styled_text_input(
                    ui,
                    p,
                    filter_draft,
                    s.search_placeholder,
                    false,
                    f32::INFINITY,
                );
                ui.add_space(6.0);
                let fq = filter_draft.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .id_salt(pop_id.with("sc"))
                    .max_height(180.0)
                    .show(ui, |ui| {
                        for n in all_notes
                            .iter()
                            .filter(|n| fq.is_empty() || n.title.to_lowercase().contains(&fq))
                            .take(24)
                        {
                            if crate::ui::components::context_menu_row(
                                ui,
                                p,
                                Icon::Document,
                                &n.title,
                                false,
                            )
                            .clicked()
                            {
                                result = Some(n.title.clone());
                                filter_draft.clear();
                                ui.close();
                            }
                        }
                    });
                if has_val {
                    ui.add_space(4.0);
                    hairline_h(ui, p);
                    ui.add_space(4.0);
                    if crate::ui::components::context_menu_row(
                        ui,
                        p,
                        Icon::Close,
                        s.col_record_clear_note,
                        true,
                    )
                    .clicked()
                    {
                        result = Some(String::new());
                        ui.close();
                    }
                }
            });
    }

    result
}

pub(crate) fn collect_available_tags(doc: &CollectionDoc, all_notes: &[NoteMeta]) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for rec in &doc.records {
        for t in &rec.tags {
            let norm = normalize_tag_input(t);
            if !norm.is_empty() && seen.insert(norm) {
                out.push(t.trim().to_string());
            }
        }
    }
    for note in all_notes {
        for t in &note.tags {
            let norm = normalize_tag_input(t);
            if !norm.is_empty() && seen.insert(norm) {
                out.push(t.trim().to_string());
            }
        }
    }
    out.sort_by_key(|a| a.to_lowercase());
    out
}

pub(super) fn column_type_icon(col_type: ColumnType) -> Icon {
    match col_type {
        ColumnType::Text => Icon::Type,
        ColumnType::Number => Icon::ListOrdered,
        ColumnType::Select => Icon::List,
        ColumnType::Checkbox => Icon::Task,
        ColumnType::Date => Icon::CalendarDays,
        ColumnType::NoteLink => Icon::Link,
    }
}
