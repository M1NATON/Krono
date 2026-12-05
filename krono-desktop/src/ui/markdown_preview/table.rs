use super::render::{render_spans, spans_char_len};
use super::types::{PreviewAction, Span};
use crate::ui::motion::with_alpha;
use crate::ui::theme::ThemePalette;
use eframe::egui;
use eframe::egui::{pos2, vec2, CornerRadius, Margin, Rect, Stroke, Ui};
use pulldown_cmark::Alignment;
use std::collections::HashSet;

#[allow(clippy::too_many_arguments)]
pub(super) fn render_md_table(
    ui: &mut Ui,
    p: &ThemePalette,
    b_idx: usize,
    headers: &[Vec<Span>],
    alignments: &[Alignment],
    rows: &[Vec<Vec<Span>>],
    body_sz: f32,
    heading_serif: bool,
    resolved_titles: &HashSet<String>,
    action: &mut Option<PreviewAction>,
) {
    let col_count = headers
        .len()
        .max(rows.iter().map(|r| r.len()).max().unwrap_or(0))
        .max(1);
    let mut max_chars = vec![4usize; col_count];
    for (c, cell) in headers.iter().enumerate() {
        max_chars[c] = max_chars[c].max(spans_char_len(cell));
    }
    for row in rows {
        for (c, cell) in row.iter().enumerate() {
            if c < col_count {
                max_chars[c] = max_chars[c].max(spans_char_len(cell));
            }
        }
    }

    let pad_x = (body_sz * 0.68).clamp(6.0, 11.0);
    let pad_y = (body_sz * 0.52).clamp(4.0, 9.0);
    let avail_w = ui.available_width().max(120.0);
    let min_col_px = (avail_w / (col_count as f32 * 2.1)).clamp(52.0, 110.0);
    let char_w = (body_sz * 0.52).max(4.5);
    let min_widths: Vec<f32> = max_chars
        .iter()
        .map(|&chars| ((chars.clamp(4, 14) as f32) * char_w + pad_x * 2.0).max(min_col_px))
        .collect();
    let min_sum: f32 = min_widths.iter().sum();
    let needs_h_scroll = min_sum > avail_w + 1.0;

    let col_widths: Vec<f32> = if needs_h_scroll {
        min_widths
    } else {
        let extra = (avail_w - min_sum).max(0.0);
        // Weight by sqrt(clamped_chars) so long text columns get proportionally more space
        // without starving short metadata columns.
        let weights: Vec<f32> = max_chars
            .iter()
            .map(|&c| (c.clamp(4, 96) as f32).sqrt())
            .collect();
        let w_sum: f32 = weights.iter().sum::<f32>().max(1.0);
        min_widths
            .iter()
            .zip(weights.iter())
            .map(|(&mw, &w)| mw + extra * (w / w_sum))
            .collect()
    };
    let table_w: f32 = col_widths.iter().sum();

    let cell_align = |c: usize| -> egui::Align {
        match alignments.get(c).copied().unwrap_or(Alignment::None) {
            Alignment::Center => egui::Align::Center,
            Alignment::Right => egui::Align::Max,
            Alignment::Left | Alignment::None => egui::Align::Min,
        }
    };

    let mut draw_table = |ui: &mut Ui| {
        egui::Frame::NONE
            .fill(p.bg_elevated)
            .stroke(Stroke::new(1.0_f32, p.border_subtle))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(Margin::ZERO)
            .show(ui, |ui| {
                ui.set_width(table_w);
                ui.spacing_mut().item_spacing.y = 0.0;

                if !headers.is_empty() {
                    let bg_slot = ui.painter().add(egui::Shape::Noop);
                    let row_resp = ui
                        .horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (c, &col_w) in col_widths.iter().enumerate() {
                                ui.allocate_ui_with_layout(
                                    vec2(col_w, 0.0),
                                    egui::Layout::top_down(cell_align(c)),
                                    |ui| {
                                        egui::Frame::NONE
                                            .inner_margin(Margin::symmetric(
                                                (pad_x).round().clamp(-128.0, 127.0) as i8,
                                                (pad_y).round().clamp(-128.0, 127.0) as i8,
                                            ))
                                            .show(ui, |ui| {
                                                let inner_w = (col_w - pad_x * 2.0).max(20.0);
                                                ui.set_width(inner_w);
                                                ui.set_max_width(inner_w);
                                                if let Some(cell) = headers.get(c) {
                                                    render_spans(
                                                        ui,
                                                        p,
                                                        cell,
                                                        (body_sz * 0.92).max(7.0),
                                                        3,
                                                        heading_serif,
                                                        false,
                                                        p.text_primary,
                                                        resolved_titles,
                                                        action,
                                                    );
                                                }
                                            });
                                    },
                                );
                            }
                        })
                        .response;
                    let r = Rect::from_min_size(
                        row_resp.rect.min,
                        vec2(table_w, row_resp.rect.height()),
                    );
                    ui.painter().set(
                        bg_slot,
                        egui::Shape::rect_filled(
                            r,
                            CornerRadius {
                                nw: 8,
                                ne: 8,
                                sw: 0,
                                se: 0,
                            },
                            p.bg_card,
                        ),
                    );
                    ui.painter().line_segment(
                        [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                        Stroke::new(1.0_f32, p.border_subtle),
                    );
                    let mut x = r.left();
                    for &col_w in col_widths.iter().take(col_count.saturating_sub(1)) {
                        x += col_w;
                        ui.painter().line_segment(
                            [pos2(x, r.top()), pos2(x, r.bottom())],
                            Stroke::new(1.0_f32, p.border_subtle),
                        );
                    }
                }

                for (r_idx, row) in rows.iter().enumerate() {
                    let bg_slot = ui.painter().add(egui::Shape::Noop);
                    let row_resp = ui
                        .horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            for (c, &col_w) in col_widths.iter().enumerate() {
                                ui.allocate_ui_with_layout(
                                    vec2(col_w, 0.0),
                                    egui::Layout::top_down(cell_align(c)),
                                    |ui| {
                                        egui::Frame::NONE
                                            .inner_margin(Margin::symmetric(
                                                (pad_x).round().clamp(-128.0, 127.0) as i8,
                                                (pad_y).round().clamp(-128.0, 127.0) as i8,
                                            ))
                                            .show(ui, |ui| {
                                                let inner_w = (col_w - pad_x * 2.0).max(20.0);
                                                ui.set_width(inner_w);
                                                ui.set_max_width(inner_w);
                                                if let Some(cell) = row.get(c) {
                                                    render_spans(
                                                        ui,
                                                        p,
                                                        cell,
                                                        (body_sz * 0.95).max(7.0),
                                                        0,
                                                        heading_serif,
                                                        false,
                                                        p.text_secondary,
                                                        resolved_titles,
                                                        action,
                                                    );
                                                }
                                            });
                                    },
                                );
                            }
                        })
                        .response;
                    let r = Rect::from_min_size(
                        row_resp.rect.min,
                        vec2(table_w, row_resp.rect.height()),
                    );
                    if r_idx % 2 == 1 {
                        ui.painter().set(
                            bg_slot,
                            egui::Shape::rect_filled(
                                r,
                                CornerRadius::ZERO,
                                with_alpha(p.bg_hover, 0.25),
                            ),
                        );
                    }
                    if r_idx + 1 < rows.len() {
                        ui.painter().line_segment(
                            [pos2(r.left(), r.bottom()), pos2(r.right(), r.bottom())],
                            Stroke::new(1.0_f32, p.border_hairline),
                        );
                    }
                    let mut x = r.left();
                    for &col_w in col_widths.iter().take(col_count.saturating_sub(1)) {
                        x += col_w;
                        ui.painter().line_segment(
                            [pos2(x, r.top()), pos2(x, r.bottom())],
                            Stroke::new(1.0_f32, p.border_hairline),
                        );
                    }
                }
            });
    };

    if needs_h_scroll {
        egui::ScrollArea::horizontal()
            .id_salt(("md_table_scroll", b_idx))
            .show(ui, draw_table);
    } else {
        draw_table(ui);
    }
}

pub(super) fn split_into_selectable_phrases(input: &str, max_chunk_chars: usize) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut word = String::new();
    for ch in input.chars() {
        word.push(ch);
        if ch.is_whitespace() {
            if !cur.is_empty() && cur.chars().count() + word.chars().count() > max_chunk_chars {
                out.push(std::mem::take(&mut cur));
            }
            cur.push_str(&word);
            word.clear();
        }
    }
    if !word.is_empty() {
        if !cur.is_empty() && cur.chars().count() + word.chars().count() > max_chunk_chars {
            out.push(std::mem::take(&mut cur));
        }
        cur.push_str(&word);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
