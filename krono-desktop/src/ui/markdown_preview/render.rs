use super::render_inner::render_markdown_preview_inner;
use super::spans::{build_spans_job, split_wikilink_spans};
use super::table::split_into_selectable_phrases;
use super::types::{EmbeddedNoteData, PreviewAction, PreviewFindCtx, Span};
use super::PREVIEW_FIND_CTX;
use crate::i18n::Lang;
use crate::ui::image_cache::ImageTextureCache;
use crate::ui::theme::{font_medium, ThemePalette};
use eframe::egui;
use eframe::egui::{pos2, vec2, Color32, CornerRadius, CursorIcon, Sense, Stroke, TextFormat, Ui};
use egui::text::LayoutJob;
use krono_core::collection::CollectionDoc;
use krono_core::daily::SimpleDate;
use pulldown_cmark::{Event, Options, Parser, Tag, TagEnd};
use std::collections::{HashMap, HashSet};
use std::path::Path;

#[allow(clippy::too_many_arguments)]
pub fn render_markdown_preview(
    ui: &mut Ui,
    p: &ThemePalette,
    lang: Lang,
    today: SimpleDate,
    body: &str,
    font_size: f32,
    heading_serif: bool,
    resolved_titles: &HashSet<String>,
    copied_code_hash: Option<u64>,
    vault_dir: &Path,
    image_cache: &mut ImageTextureCache,
    embedded_boards: &HashMap<String, CollectionDoc>,
    available_boards: &[(String, String)],
    embedded_notes: &HashMap<String, EmbeddedNoteData>,
    root_note_path: Option<&str>,
) -> Option<PreviewAction> {
    let mut visited = HashSet::new();
    if let Some(rp) = root_note_path {
        visited.insert(rp.to_lowercase());
    }
    let find_ctx = root_note_path
        .and_then(|rp| crate::ui::editor_view::active_in_note_find_query_for_path(ui.ctx(), rp))
        .map(|(query, active_idx, scroll_pending)| PreviewFindCtx {
            query,
            active_idx,
            scroll_pending,
            cur_idx: 0,
            scrolled: false,
        });
    let has_find = find_ctx.is_some();
    PREVIEW_FIND_CTX.with(|cell| *cell.borrow_mut() = find_ctx);
    let out = render_markdown_preview_inner(
        ui,
        p,
        lang,
        today,
        body,
        font_size,
        heading_serif,
        resolved_titles,
        copied_code_hash,
        vault_dir,
        image_cache,
        embedded_boards,
        available_boards,
        embedded_notes,
        &mut visited,
        0,
    );
    let did_scroll =
        PREVIEW_FIND_CTX.with(|cell| cell.borrow_mut().take().is_some_and(|st| st.scrolled));
    if has_find && did_scroll {
        if let Some(rp) = root_note_path {
            crate::ui::editor_view::clear_in_note_find_scroll_for_path(ui.ctx(), rp);
        }
    }
    out
}

pub(super) fn spans_char_len(spans: &[Span]) -> usize {
    spans
        .iter()
        .map(|sp| match sp {
            Span::Text { text, .. } => text.chars().count(),
            Span::WikiLink { display, .. } => display.chars().count(),
            Span::LineBreak => 0,
        })
        .sum()
}

pub(super) fn is_html_br(raw: &str) -> bool {
    let trimmed = raw.trim();
    trimmed.eq_ignore_ascii_case("<br>")
        || trimmed.eq_ignore_ascii_case("<br/>")
        || trimmed.eq_ignore_ascii_case("<br />")
}

/// Renders a single markdown table cell string inline using the preview span renderer.
#[allow(clippy::too_many_arguments)]
pub(crate) fn render_inline_markdown_cell(
    ui: &mut Ui,
    p: &ThemePalette,
    raw_cell: &str,
    font_size: f32,
    heading_level: u8,
    heading_serif: bool,
    default_color: Color32,
    resolved_titles: &HashSet<String>,
) {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::hash::{Hash, Hasher};
    use std::sync::Arc;

    type CellSpanCacheMap = HashMap<u64, (String, Arc<Vec<Span>>)>;
    thread_local! {
        static CELL_SPAN_CACHE: RefCell<CellSpanCacheMap> = RefCell::new(HashMap::new());
    }

    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    raw_cell.hash(&mut hasher);
    let key_h = hasher.finish();

    let spans = CELL_SPAN_CACHE.with(|cell| {
        let mut map = cell.borrow_mut();
        if let Some((cached_raw, cached_spans)) = map.get(&key_h) {
            if cached_raw == raw_cell {
                return Arc::clone(cached_spans);
            }
        }
        let mut spans = Vec::new();
        let mut bold = false;
        let mut italic = false;
        let mut strike = false;
        let mut current_url: Option<String> = None;
        let parser = Parser::new_ext(raw_cell, Options::ENABLE_STRIKETHROUGH);
        for ev in parser {
            match ev {
                Event::Start(Tag::Strong) => bold = true,
                Event::End(TagEnd::Strong) => bold = false,
                Event::Start(Tag::Emphasis) => italic = true,
                Event::End(TagEnd::Emphasis) => italic = false,
                Event::Start(Tag::Strikethrough) => strike = true,
                Event::End(TagEnd::Strikethrough) => strike = false,
                Event::Start(Tag::Link { dest_url, .. }) => {
                    current_url = Some(dest_url.to_string());
                }
                Event::End(TagEnd::Link) => current_url = None,
                Event::Text(t) => spans.push(Span::Text {
                    text: t.to_string(),
                    bold,
                    italic,
                    strike,
                    code: false,
                    url: current_url.clone(),
                }),
                Event::Code(t) => spans.push(Span::Text {
                    text: t.to_string(),
                    bold: false,
                    italic: false,
                    strike,
                    code: true,
                    url: None,
                }),
                Event::SoftBreak | Event::HardBreak => spans.push(Span::LineBreak),
                Event::InlineHtml(html) | Event::Html(html) if is_html_br(&html) => {
                    spans.push(Span::LineBreak);
                }
                _ => {}
            }
        }
        let arc_spans = Arc::new(split_wikilink_spans(spans));
        if map.len() >= 512 {
            map.clear();
        }
        map.insert(key_h, (raw_cell.to_string(), Arc::clone(&arc_spans)));
        arc_spans
    });

    let mut dummy_action = None;
    render_spans(
        ui,
        p,
        &spans,
        font_size,
        heading_level,
        heading_serif,
        false,
        default_color,
        resolved_titles,
        &mut dummy_action,
    );
}

#[allow(clippy::too_many_arguments)] // Internal UI text-span renderer
pub(super) fn render_spans(
    ui: &mut Ui,
    p: &ThemePalette,
    spans: &[Span],
    font_size: f32,
    heading_level: u8,
    heading_serif: bool,
    force_italic: bool,
    default_color: Color32,
    resolved_titles: &HashSet<String>,
    action: &mut Option<PreviewAction>,
) {
    let has_wikilinks = spans.iter().any(|s| matches!(s, Span::WikiLink { .. }));
    let wrap_w = ui.available_width().max(60.0);
    if !has_wikilinks {
        let has_url = spans
            .iter()
            .any(|s| matches!(s, Span::Text { url: Some(_), .. }));
        let (job, hit_active) = build_spans_job(
            spans,
            font_size,
            heading_level,
            heading_serif,
            force_italic,
            default_color,
            wrap_w,
            p,
        );
        let resp = if has_url {
            let resp = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
            if resp.clicked() {
                if let Some(url) = spans.iter().find_map(|s| match s {
                    Span::Text { url: Some(u), .. } => Some(u.clone()),
                    _ => None,
                }) {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
            }
            resp
        } else {
            ui.add(egui::Label::new(job).wrap().selectable(true))
        };
        if hit_active {
            let should_scroll = PREVIEW_FIND_CTX.with(|cell| {
                cell.borrow_mut().as_mut().is_some_and(|st| {
                    if st.scroll_pending && !st.scrolled {
                        st.scrolled = true;
                        true
                    } else {
                        false
                    }
                })
            });
            if should_scroll {
                resp.scroll_to_me(Some(egui::Align::Center));
            }
        }
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.set_max_width(wrap_w);
        ui.spacing_mut().item_spacing = vec2(0.0, 3.0);
        for sp in spans {
            match sp {
                Span::WikiLink { target, display } => {
                    let exists = resolved_titles.contains(&target.to_lowercase());
                    let fg = if exists {
                        p.accent_text
                    } else {
                        p.text_secondary
                    };
                    let bg = if exists { p.accent_soft } else { p.bg_hover };
                    let mut job = LayoutJob::single_section(
                        display.clone(),
                        TextFormat {
                            font_id: font_medium(font_size),
                            color: fg,
                            ..Default::default()
                        },
                    );
                    job.wrap = egui::text::TextWrapping {
                        max_width: (wrap_w - 12.0).max(40.0),
                        max_rows: 1,
                        break_anywhere: false,
                        overflow_character: Some('…'),
                    };
                    let g = ui.fonts_mut(|f| f.layout_job(job));
                    let (rect, resp) = ui.allocate_exact_size(
                        vec2(g.size().x + 8.0, font_size * 1.38),
                        Sense::click(),
                    );
                    ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
                    if !exists {
                        ui.painter().rect_stroke(
                            rect,
                            CornerRadius::same(4),
                            Stroke::new(1.0_f32, p.border_hairline),
                            egui::StrokeKind::Inside,
                        );
                    }
                    ui.painter().galley(
                        pos2(rect.left() + 4.0, rect.center().y - g.size().y * 0.5),
                        g,
                        fg,
                    );
                    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                    if resp.hovered() && exists {
                        crate::ui::wikilink_peek::report_wikilink_hover(ui.ctx(), target, rect);
                    }
                    if resp.clicked() {
                        *action = Some(PreviewAction::NavigateWikilink(target.clone()));
                    }
                }
                Span::LineBreak => {
                    ui.end_row();
                }
                Span::Text {
                    text,
                    bold,
                    italic,
                    strike,
                    code,
                    url,
                } => {
                    for chunk in split_into_selectable_phrases(text, 44) {
                        let piece = Span::Text {
                            text: chunk,
                            bold: *bold,
                            italic: *italic,
                            strike: *strike,
                            code: *code,
                            url: url.clone(),
                        };
                        let (job, hit_active) = build_spans_job(
                            &[piece],
                            font_size,
                            heading_level,
                            heading_serif,
                            force_italic,
                            default_color,
                            wrap_w,
                            p,
                        );
                        let resp = if let Some(u) = url {
                            let resp = ui
                                .add(egui::Label::new(job).wrap().sense(Sense::click()))
                                .on_hover_cursor(CursorIcon::PointingHand);
                            if resp.clicked() {
                                ui.ctx().open_url(egui::OpenUrl::new_tab(u.clone()));
                            }
                            resp
                        } else {
                            ui.add(egui::Label::new(job).wrap().selectable(true))
                        };
                        if hit_active {
                            let should_scroll = PREVIEW_FIND_CTX.with(|cell| {
                                cell.borrow_mut().as_mut().is_some_and(|st| {
                                    if st.scroll_pending && !st.scrolled {
                                        st.scrolled = true;
                                        true
                                    } else {
                                        false
                                    }
                                })
                            });
                            if should_scroll {
                                resp.scroll_to_me(Some(egui::Align::Center));
                            }
                        }
                    }
                }
            }
        }
    });
}
