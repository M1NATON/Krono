use super::types::Span;
use super::PREVIEW_FIND_CTX;
use crate::ui::motion::with_alpha;
use crate::ui::theme::{
    font_body, font_bold, font_mono, font_semibold, font_serif_bold, font_serif_semibold,
    ThemePalette,
};
use eframe::egui;
use eframe::egui::{Color32, Stroke, TextFormat};
use egui::text::LayoutJob;

#[allow(clippy::too_many_arguments)]
pub(super) fn build_spans_job(
    spans: &[Span],
    font_size: f32,
    heading_level: u8,
    heading_serif: bool,
    force_italic: bool,
    default_color: Color32,
    wrap_width: f32,
    p: &ThemePalette,
) -> (LayoutJob, bool) {
    let mut job = LayoutJob::default();
    job.wrap.max_width = wrap_width;
    let lh = Some((font_size * 1.56).round());
    let mut hit_active = false;

    for sp in spans {
        match sp {
            Span::Text {
                text,
                bold,
                italic,
                strike,
                code,
                url,
            } => {
                let font_id = if *code {
                    font_mono((font_size - 1.5).max(12.0))
                } else if heading_level == 1 {
                    if heading_serif {
                        font_serif_bold(font_size)
                    } else {
                        font_bold(font_size)
                    }
                } else if heading_level == 2 {
                    if heading_serif {
                        font_serif_semibold(font_size)
                    } else {
                        font_semibold(font_size)
                    }
                } else if heading_level >= 3 {
                    font_semibold(font_size)
                } else if *bold {
                    font_bold(font_size)
                } else {
                    font_body(font_size)
                };
                let color = if *code || url.is_some() {
                    p.accent_text
                } else {
                    default_color
                };
                let background = if *code {
                    p.bg_code
                } else {
                    Color32::TRANSPARENT
                };
                let underline = if url.is_some() {
                    Stroke::new(1.0_f32, p.accent_text)
                } else {
                    Stroke::NONE
                };
                let strikethrough = if *strike {
                    Stroke::new(1.0_f32, color)
                } else {
                    Stroke::NONE
                };
                let fmt = TextFormat {
                    font_id,
                    color,
                    background,
                    italics: *italic || force_italic,
                    underline,
                    strikethrough,
                    line_height: lh,
                    ..Default::default()
                };
                let find_query =
                    PREVIEW_FIND_CTX.with(|cell| cell.borrow().as_ref().map(|st| st.query.clone()));
                if let Some(q) = find_query {
                    let ranges = crate::ui::editor_view::find_note_matches_char_ranges(text, &q);
                    if ranges.is_empty() {
                        job.append(text, 0.0, fmt);
                    } else {
                        let char_bytes: Vec<usize> = text.char_indices().map(|(b, _)| b).collect();
                        let mut prev_b = 0usize;
                        for (cs, ce) in ranges {
                            let bs = char_bytes.get(cs).copied().unwrap_or(text.len());
                            let be = char_bytes.get(ce).copied().unwrap_or(text.len());
                            if bs > prev_b {
                                job.append(&text[prev_b..bs], 0.0, fmt.clone());
                            }
                            let is_active = PREVIEW_FIND_CTX.with(|cell| {
                                cell.borrow_mut().as_mut().is_some_and(|st| {
                                    let act = st.cur_idx == st.active_idx;
                                    st.cur_idx += 1;
                                    act
                                })
                            });
                            if is_active {
                                hit_active = true;
                            }
                            let mut hl_fmt = fmt.clone();
                            hl_fmt.background = if is_active {
                                with_alpha(p.warning, 0.42)
                            } else {
                                with_alpha(p.warning, 0.22)
                            };
                            job.append(&text[bs..be], 0.0, hl_fmt);
                            prev_b = be;
                        }
                        if prev_b < text.len() {
                            job.append(&text[prev_b..], 0.0, fmt);
                        }
                    }
                } else {
                    job.append(text, 0.0, fmt);
                }
            }
            Span::LineBreak => {
                job.append(
                    "\n",
                    0.0,
                    TextFormat {
                        font_id: font_body(font_size),
                        color: default_color,
                        line_height: lh,
                        ..Default::default()
                    },
                );
            }
            Span::WikiLink { .. } => {}
        }
    }
    (job, hit_active)
}

pub(super) fn split_wikilink_spans(raw_spans: Vec<Span>) -> Vec<Span> {
    // Coalesce adjacent text spans emitted by pulldown-cmark (which splits `[` / `]` into
    // separate `Event::Text` items) before resolving `[[Target]]` / `[[Target|Alias]]`.
    let mut coalesced: Vec<Span> = Vec::with_capacity(raw_spans.len());
    for sp in raw_spans {
        match (coalesced.last_mut(), sp) {
            (
                Some(Span::Text {
                    text: prev,
                    bold: pb,
                    italic: pi,
                    strike: ps,
                    code: pc,
                    url: pu,
                }),
                Span::Text {
                    text: cur,
                    bold: cb,
                    italic: ci,
                    strike: cs,
                    code: cc,
                    url: cu,
                },
            ) if *pb == cb && *pi == ci && *ps == cs && *pc == cc && *pu == cu && !*pc => {
                prev.push_str(&cur);
            }
            (_, other) => coalesced.push(other),
        }
    }

    let mut out = Vec::with_capacity(coalesced.len());
    for sp in coalesced {
        match sp {
            Span::Text {
                text,
                bold,
                italic,
                strike,
                code,
                url,
            } if !code => {
                push_text_with_wikilinks(&mut out, &text, bold, italic, strike, &url);
            }
            other => out.push(other),
        }
    }
    out
}

/// Splits raw inline text on `[[Target]]` / `[[Target|Alias]]` tokens.
pub(super) fn push_text_with_wikilinks(
    out: &mut Vec<Span>,
    raw: &str,
    bold: bool,
    italic: bool,
    strike: bool,
    url: &Option<String>,
) {
    let mut rest = raw;
    while let Some(start) = rest.find("[[") {
        let mut before = &rest[..start];
        let after = &rest[start + 2..];
        if let Some(end) = after.find("]]") {
            let inner = after[..end].trim();
            let parsed = if !inner.is_empty() {
                let (target, display) = match inner.split_once('|') {
                    Some((t, a)) => (t.trim(), a.trim()),
                    None => (inner, inner),
                };
                if !target.is_empty() {
                    Some((target, display))
                } else {
                    None
                }
            } else {
                None
            };
            if let Some((target, display)) = parsed {
                if before.ends_with('!') {
                    before = &before[..before.len() - 1];
                }
                if !before.is_empty() {
                    out.push(Span::Text {
                        text: before.to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        url: url.clone(),
                    });
                }
                out.push(Span::WikiLink {
                    target: target.to_string(),
                    display: display.to_string(),
                });
            } else {
                let raw_end = start + 2 + end + 2;
                out.push(Span::Text {
                    text: rest[..raw_end].to_string(),
                    bold,
                    italic,
                    strike,
                    code: false,
                    url: url.clone(),
                });
            }
            rest = &after[end + 2..];
        } else {
            if !before.is_empty() {
                out.push(Span::Text {
                    text: before.to_string(),
                    bold,
                    italic,
                    strike,
                    code: false,
                    url: url.clone(),
                });
            }
            rest = &rest[start..];
            break;
        }
    }
    if !rest.is_empty() {
        out.push(Span::Text {
            text: rest.to_string(),
            bold,
            italic,
            strike,
            code: false,
            url: url.clone(),
        });
    }
}

pub(super) fn spans_plain_text(spans: &[Span]) -> String {
    let mut out = String::new();
    for sp in spans {
        match sp {
            Span::Text { text, .. } => out.push_str(text),
            Span::WikiLink { display, .. } => out.push_str(display),
            Span::LineBreak => out.push(' '),
        }
    }
    out
}
