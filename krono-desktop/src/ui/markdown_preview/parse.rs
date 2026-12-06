use super::render::is_html_br;
use super::spans::split_wikilink_spans;
use super::types::{Block, Span};
use crate::ui::code_highlight::highlight_code_layout;
use crate::ui::theme::ThemePalette;
use eframe::egui;
use krono_core::markdown::parse_standalone_embed;
use krono_core::path::VaultFileKind;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

pub(super) fn fast_preview_hash(s: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    s.hash(&mut h);
    h.finish()
}

pub(super) struct ParsedDoc {
    pub(super) blocks: Vec<Block>,
    pub(super) heading_levels: Vec<Option<u8>>,
    pub(super) heading_keys: Vec<Option<String>>,
    pub(super) heading_plains: Vec<Option<String>>,
}

impl ParsedDoc {
    pub(super) fn from_blocks(blocks: Vec<Block>) -> Self {
        use std::collections::HashMap;
        let heading_levels: Vec<Option<u8>> = blocks
            .iter()
            .map(|b| match b {
                Block::Heading { level, .. } => Some(*level),
                _ => None,
            })
            .collect();
        let mut seen_heading_counts: HashMap<String, usize> = HashMap::new();
        let mut heading_keys: Vec<Option<String>> = vec![None; blocks.len()];
        let mut heading_plains: Vec<Option<String>> = vec![None; blocks.len()];
        for (idx, b) in blocks.iter().enumerate() {
            if let Block::Heading { level, spans } = b {
                let mut plain = String::new();
                for sp in spans {
                    match sp {
                        Span::Text { text, .. } => plain.push_str(text),
                        Span::WikiLink { display, .. } => plain.push_str(display),
                        Span::LineBreak => plain.push(' '),
                    }
                }
                let norm = plain.trim().to_lowercase();
                let occ = seen_heading_counts.entry(norm.clone()).or_insert(0);
                *occ += 1;
                heading_keys[idx] = Some(format!("{level}:{norm}:{}", *occ));
                heading_plains[idx] = Some(norm);
            }
        }
        Self {
            blocks,
            heading_levels,
            heading_keys,
            heading_plains,
        }
    }
}

pub(super) fn parse_blocks_cached(body: &str) -> std::sync::Arc<ParsedDoc> {
    use std::cell::RefCell;
    use std::sync::Arc;
    type Entry = (u64, usize, Arc<ParsedDoc>);
    thread_local! {
        static CACHE: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    }
    let key_h = fast_preview_hash(body);
    let key_len = body.len();
    CACHE.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some(pos) = list
            .iter()
            .position(|(h, l, _)| *h == key_h && *l == key_len)
        {
            let entry = list.remove(pos);
            let doc = entry.2.clone();
            list.push(entry);
            return doc;
        }
        let doc = Arc::new(ParsedDoc::from_blocks(parse_blocks(body)));
        if list.len() >= 16 {
            list.remove(0);
        }
        list.push((key_h, key_len, doc.clone()));
        doc
    })
}

pub(super) fn highlight_code_cached(
    code: &str,
    code_lang: &str,
    code_sz: f32,
    p: &ThemePalette,
) -> std::sync::Arc<egui::text::LayoutJob> {
    use std::cell::RefCell;
    use std::hash::{Hash, Hasher};
    use std::sync::Arc;
    type Entry = (u64, usize, u32, bool, u64, Arc<egui::text::LayoutJob>);
    thread_local! {
        static CODE_CACHE: RefCell<Vec<Entry>> = const { RefCell::new(Vec::new()) };
    }
    let mut h = std::collections::hash_map::DefaultHasher::new();
    code.hash(&mut h);
    code_lang.hash(&mut h);
    let code_hash = h.finish();
    let mut ph = std::collections::hash_map::DefaultHasher::new();
    p.bg_code.to_array().hash(&mut ph);
    p.text_primary.to_array().hash(&mut ph);
    p.text_muted.to_array().hash(&mut ph);
    p.accent_text.to_array().hash(&mut ph);
    let pal_hash = ph.finish();
    let sz_bits = code_sz.to_bits();

    CODE_CACHE.with(|cell| {
        let mut list = cell.borrow_mut();
        if let Some(pos) = list.iter().position(|(ch, l, sb, d, p_h, _)| {
            *ch == code_hash
                && *l == code.len()
                && *sb == sz_bits
                && *d == p.is_dark
                && *p_h == pal_hash
        }) {
            let entry = list.remove(pos);
            let job = entry.5.clone();
            list.push(entry);
            return job;
        }
        let job = Arc::new(highlight_code_layout(code, code_lang, code_sz, p));
        if list.len() >= 32 {
            list.remove(0);
        }
        list.push((
            code_hash,
            code.len(),
            sz_bits,
            p.is_dark,
            pal_hash,
            job.clone(),
        ));
        job
    })
}

pub(super) fn parse_blocks(body: &str) -> Vec<Block> {
    let opts = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let parser = Parser::new_ext(body, opts);

    let mut blocks = Vec::new();
    let mut current_spans: Vec<Span> = Vec::new();
    let mut heading_level: Option<u8> = None;
    let mut quote_depth = 0usize;
    let mut list_stack: Vec<Option<u64>> = Vec::new();
    let mut in_item = false;
    let mut item_ordered_num: Option<u64> = None;
    let mut item_task: Option<(usize, bool)> = None;
    let mut task_counter = 0usize;

    let mut in_code_block = false;
    let mut item_depth: usize = 0;
    let mut code_lang = String::new();
    let mut code_buf = String::new();

    let mut in_table = false;
    let mut in_table_head = false;
    let mut table_headers: Vec<Vec<Span>> = Vec::new();
    let mut table_alignments: Vec<Alignment> = Vec::new();
    let mut table_rows: Vec<Vec<Vec<Span>>> = Vec::new();
    let mut current_row: Vec<Vec<Span>> = Vec::new();
    let mut in_cell = false;

    let mut bold = false;
    let mut italic = false;
    let mut strike = false;
    let mut current_url: Option<String> = None;
    let mut in_image: Option<String> = None;
    let mut image_alt = String::new();

    for ev in parser {
        match ev {
            Event::Start(tag) => match tag {
                Tag::Heading { level, .. } => {
                    current_spans.clear();
                    heading_level = Some(match level {
                        HeadingLevel::H1 => 1,
                        HeadingLevel::H2 => 2,
                        HeadingLevel::H3 => 3,
                        _ => 4,
                    });
                }
                Tag::Paragraph => {
                    if !in_item {
                        current_spans.clear();
                    }
                }
                Tag::Image { dest_url, .. } => {
                    in_image = Some(dest_url.to_string());
                    image_alt.clear();
                }
                Tag::BlockQuote(_) => {
                    quote_depth += 1;
                    current_spans.clear();
                }
                Tag::List(first) => {
                    if in_item && (!current_spans.is_empty() || item_task.is_some()) {
                        while matches!(current_spans.last(), Some(Span::LineBreak)) {
                            current_spans.pop();
                        }
                        blocks.push(Block::ListItem {
                            ordered_num: item_ordered_num.take(),
                            task: item_task.take(),
                            depth: list_stack.len().saturating_sub(1),
                            spans: split_wikilink_spans(std::mem::take(&mut current_spans)),
                        });
                    }
                    list_stack.push(first);
                }
                Tag::Item => {
                    item_depth += 1;
                    in_item = true;
                    item_task = None;
                    current_spans.clear();
                    item_ordered_num = match list_stack.last_mut() {
                        Some(Some(num)) => {
                            let val = *num;
                            *num += 1;
                            Some(val)
                        }
                        _ => None,
                    };
                }
                Tag::CodeBlock(kind) => {
                    in_code_block = true;
                    code_buf.clear();
                    code_lang = match kind {
                        CodeBlockKind::Fenced(l) => l.to_string(),
                        CodeBlockKind::Indented => String::new(),
                    };
                }
                Tag::Table(aligns) => {
                    in_table = true;
                    table_headers.clear();
                    table_alignments = aligns;
                    table_rows.clear();
                }
                Tag::TableHead => {
                    in_table_head = true;
                    current_row.clear();
                }
                Tag::TableRow => {
                    current_row.clear();
                }
                Tag::TableCell => {
                    in_cell = true;
                    current_spans.clear();
                }
                Tag::Strong => bold = true,
                Tag::Emphasis => italic = true,
                Tag::Strikethrough => strike = true,
                Tag::Link { dest_url, .. } => {
                    current_url = Some(dest_url.to_string());
                }
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Heading(_) => {
                    let lvl = heading_level.take().unwrap_or(2);
                    blocks.push(Block::Heading {
                        level: lvl,
                        spans: split_wikilink_spans(std::mem::take(&mut current_spans)),
                    });
                }
                TagEnd::Paragraph => {
                    if in_item {
                        if !current_spans.is_empty() {
                            current_spans.push(Span::LineBreak);
                        }
                    } else if quote_depth > 0 {
                        if !current_spans.is_empty() {
                            blocks.push(Block::Quote(split_wikilink_spans(std::mem::take(
                                &mut current_spans,
                            ))));
                        }
                    } else if !current_spans.is_empty() {
                        let raw_joined = extract_plain_paragraph_if_embed(&current_spans);
                        if let Some(block) = raw_joined.as_deref().and_then(try_parse_embed_line) {
                            current_spans.clear();
                            blocks.push(block);
                        } else {
                            blocks.push(Block::Paragraph(split_wikilink_spans(std::mem::take(
                                &mut current_spans,
                            ))));
                        }
                    }
                }
                TagEnd::Image => {
                    if let Some(path) = in_image.take() {
                        if !current_spans.is_empty() && quote_depth == 0 && !in_item {
                            blocks.push(Block::Paragraph(split_wikilink_spans(std::mem::take(
                                &mut current_spans,
                            ))));
                        }
                        blocks.push(Block::Image {
                            path: path.trim().replace('\\', "/"),
                            alt: std::mem::take(&mut image_alt),
                        });
                    }
                }
                TagEnd::BlockQuote(_) => {
                    quote_depth = quote_depth.saturating_sub(1);
                    if !current_spans.is_empty() {
                        blocks.push(Block::Quote(split_wikilink_spans(std::mem::take(
                            &mut current_spans,
                        ))));
                    }
                }
                TagEnd::List(_) => {
                    list_stack.pop();
                }
                TagEnd::Item => {
                    while matches!(current_spans.last(), Some(Span::LineBreak)) {
                        current_spans.pop();
                    }
                    if !current_spans.is_empty() || item_task.is_some() {
                        blocks.push(Block::ListItem {
                            ordered_num: item_ordered_num.take(),
                            task: item_task.take(),
                            depth: list_stack.len().saturating_sub(1),
                            spans: split_wikilink_spans(std::mem::take(&mut current_spans)),
                        });
                    } else {
                        item_ordered_num = None;
                        item_task = None;
                    }
                    item_depth = item_depth.saturating_sub(1);
                    in_item = item_depth > 0;
                }
                TagEnd::CodeBlock => {
                    in_code_block = false;
                    blocks.push(Block::Code {
                        lang: std::mem::take(&mut code_lang),
                        code: std::mem::take(&mut code_buf),
                    });
                }
                TagEnd::TableCell => {
                    in_cell = false;
                    current_row.push(split_wikilink_spans(std::mem::take(&mut current_spans)));
                }
                TagEnd::TableHead => {
                    in_table_head = false;
                    table_headers = std::mem::take(&mut current_row);
                }
                TagEnd::TableRow => {
                    if !in_table_head {
                        table_rows.push(std::mem::take(&mut current_row));
                    }
                }
                TagEnd::Table => {
                    in_table = false;
                    blocks.push(Block::Table {
                        headers: std::mem::take(&mut table_headers),
                        alignments: std::mem::take(&mut table_alignments),
                        rows: std::mem::take(&mut table_rows),
                    });
                }
                TagEnd::Strong => bold = false,
                TagEnd::Emphasis => italic = false,
                TagEnd::Strikethrough => strike = false,
                TagEnd::Link => current_url = None,
                _ => {}
            },
            Event::Text(t) => {
                if in_image.is_some() {
                    image_alt.push_str(&t);
                } else if in_code_block {
                    code_buf.push_str(&t);
                } else {
                    current_spans.push(Span::Text {
                        text: t.to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        url: current_url.clone(),
                    });
                }
            }
            Event::Code(t) => {
                current_spans.push(Span::Text {
                    text: t.to_string(),
                    bold: false,
                    italic: false,
                    strike,
                    code: true,
                    url: None,
                });
            }
            Event::SoftBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else if !in_cell {
                    current_spans.push(Span::Text {
                        text: " ".to_string(),
                        bold,
                        italic,
                        strike,
                        code: false,
                        url: current_url.clone(),
                    });
                }
            }
            Event::HardBreak => {
                if in_code_block {
                    code_buf.push('\n');
                } else {
                    current_spans.push(Span::LineBreak);
                }
            }
            Event::TaskListMarker(checked) => {
                item_task = Some((task_counter, checked));
                task_counter += 1;
            }
            Event::Rule => {
                if !in_table {
                    blocks.push(Block::Rule);
                }
            }
            Event::InlineHtml(html) | Event::Html(html)
                if !in_code_block && in_image.is_none() && is_html_br(&html) =>
            {
                current_spans.push(Span::LineBreak);
            }
            _ => {}
        }
    }

    blocks
}

pub(super) fn extract_plain_paragraph_if_embed(spans: &[Span]) -> Option<String> {
    let mut joined = String::new();
    for sp in spans {
        match sp {
            Span::Text {
                text,
                bold: false,
                italic: false,
                strike: false,
                code: false,
                url: None,
            } => joined.push_str(text),
            _ => return None,
        }
    }
    Some(joined)
}

pub(super) fn try_parse_embed_line(raw: &str) -> Option<Block> {
    let embed = parse_standalone_embed(raw)?;
    if embed.target.to_lowercase().ends_with(".board.json") {
        Some(Block::EmbeddedBoard {
            target: embed.target,
        })
    } else if VaultFileKind::from_path(&embed.target) == Some(VaultFileKind::Asset) {
        Some(Block::Image {
            path: embed.target,
            alt: embed.alias.unwrap_or_default(),
        })
    } else {
        Some(Block::EmbeddedNote {
            target: embed.target,
            alias: embed.alias,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parsed_doc_precomputes_unique_heading_keys_and_plains() {
        let doc = ParsedDoc::from_blocks(parse_blocks("# Intro\n\n## Intro\n\n## Intro\n"));
        assert_eq!(doc.heading_levels, vec![Some(1), Some(2), Some(2)]);
        assert_eq!(
            doc.heading_keys,
            vec![
                Some("1:intro:1".to_string()),
                Some("2:intro:2".to_string()),
                Some("2:intro:3".to_string()),
            ]
        );
        assert_eq!(
            doc.heading_plains,
            vec![
                Some("intro".to_string()),
                Some("intro".to_string()),
                Some("intro".to_string()),
            ]
        );
    }
}
