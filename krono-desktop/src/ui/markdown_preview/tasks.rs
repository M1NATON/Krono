use super::types::Span;
use crate::ui::icons::{draw_icon, Icon};
use crate::ui::motion::lerp_color;
use crate::ui::theme::{font_medium, ThemePalette};
use eframe::egui;
use eframe::egui::{pos2, vec2, Color32, CornerRadius, CursorIcon, Rect, Sense, Ui};
use krono_core::daily::SimpleDate;
use krono_core::markdown::parse_inline_task_meta;

pub(super) fn match_task_prefix(trimmed: &str) -> Option<(String, &str)> {
    let bytes = trimmed.as_bytes();
    let (marker_end, rest_after_marker) =
        if matches!(bytes.first(), Some(b'-' | b'*' | b'+')) && bytes.get(1) == Some(&b' ') {
            (2usize, &trimmed[2..])
        } else {
            let digits_len = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            if digits_len > 0
                && matches!(bytes.get(digits_len), Some(b'.' | b')'))
                && bytes.get(digits_len + 1) == Some(&b' ')
            {
                let end = digits_len + 2;
                (end, &trimmed[end..])
            } else {
                return None;
            }
        };
    let marker = &trimmed[..marker_end];
    if let Some(rest) = rest_after_marker.strip_prefix("[ ] ") {
        Some((format!("{marker}[x] "), rest))
    } else if let Some(rest) = rest_after_marker
        .strip_prefix("[x] ")
        .or_else(|| rest_after_marker.strip_prefix("[X] "))
    {
        Some((format!("{marker}[ ] "), rest))
    } else {
        None
    }
}

pub(super) fn strip_task_meta_tokens_from_spans(spans: &[Span], today: SimpleDate) -> Vec<Span> {
    let mut out = Vec::with_capacity(spans.len());
    for sp in spans {
        match sp {
            Span::Text {
                text,
                bold,
                italic,
                strike,
                code,
                url,
            } if !*code && url.is_none() => {
                let mut rebuilt = String::new();
                for word in text.split_whitespace() {
                    let meta = parse_inline_task_meta(word, today);
                    if meta.due_date.is_some() || meta.priority.is_some() {
                        continue;
                    }
                    if !rebuilt.is_empty() {
                        rebuilt.push(' ');
                    }
                    rebuilt.push_str(word);
                }
                if text.starts_with(' ') && !rebuilt.is_empty() && !out.is_empty() {
                    rebuilt.insert(0, ' ');
                }
                if text.ends_with(' ') && !rebuilt.is_empty() {
                    rebuilt.push(' ');
                }
                if !rebuilt.is_empty() {
                    out.push(Span::Text {
                        text: rebuilt,
                        bold: *bold,
                        italic: *italic,
                        strike: *strike,
                        code: false,
                        url: None,
                    });
                }
            }
            other => out.push(other.clone()),
        }
    }
    out
}

pub(super) fn render_task_badge(
    ui: &mut Ui,
    icon: Option<Icon>,
    label: &str,
    bg: Color32,
    fg: Color32,
) {
    let icon_w = if icon.is_some() { 14.0 } else { 0.0 };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.0), fg);
    let w = g.size().x + icon_w + 12.0;
    let (rect, _) = ui.allocate_exact_size(vec2(w, 19.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    if let Some(ic) = icon {
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(rect.left() + 10.5, rect.center().y), vec2(11.0, 11.0)),
            ic,
            fg,
        );
    }
    ui.painter().galley(
        pos2(
            rect.left() + 6.0 + icon_w,
            rect.center().y - g.size().y * 0.5,
        ),
        g,
        fg,
    );
}

pub(super) fn task_pop_btn(
    ui: &mut Ui,
    p: &ThemePalette,
    label: &str,
    accent: bool,
) -> egui::Response {
    let fg = if accent {
        p.accent_text
    } else {
        p.text_secondary
    };
    let g = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_medium(11.5), fg);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 14.0, 22.0), Sense::click());
    let bg = if accent {
        if resp.hovered() {
            lerp_color(p.accent_soft, p.accent, 0.25)
        } else {
            p.accent_soft
        }
    } else if resp.hovered() {
        p.bg_hover
    } else {
        p.bg_input
    };
    ui.painter().rect_filled(rect, CornerRadius::same(5), bg);
    ui.painter().galley(
        pos2(rect.left() + 7.0, rect.center().y - g.size().y * 0.5),
        g,
        fg,
    );
    resp.on_hover_cursor(CursorIcon::PointingHand)
}
