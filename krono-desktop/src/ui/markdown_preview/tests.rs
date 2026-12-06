use super::compute_folded_block_mask;
use super::parse::parse_blocks;
use super::spans::push_text_with_wikilinks;
use super::types::{Block, Span};
use pulldown_cmark::Alignment;
use std::collections::HashSet;

#[test]
fn parses_images_and_embedded_boards() {
    let md = "Intro\n\n![Shot](assets/shot.png)\n\n![[assets/photo.jpg|Photo]]\n\n![[projects/tasks.board.json]]\n";
    let blocks = parse_blocks(md);
    assert!(blocks.iter().any(|b| matches!(
        b,
        Block::Image { path, alt } if path == "assets/shot.png" && alt == "Shot"
    )));
    assert!(blocks.iter().any(|b| matches!(
        b,
        Block::Image { path, alt } if path == "assets/photo.jpg" && alt == "Photo"
    )));
    assert!(blocks.iter().any(|b| matches!(
        b,
        Block::EmbeddedBoard { target } if target == "projects/tasks.board.json"
    )));
}

#[test]
fn parses_table_br_tags_and_alignments() {
    let md = "| Left | Center | Right |\n| :--- | :---: | ---: |\n| A | First line<br>**Second** line<br />Third | End |\n";
    let blocks = parse_blocks(md);
    let table = blocks.iter().find_map(|b| match b {
        Block::Table {
            headers,
            alignments,
            rows,
        } => Some((headers, alignments, rows)),
        _ => None,
    });
    let (headers, alignments, rows) = table.expect("expected parsed table");
    assert_eq!(headers.len(), 3);
    assert_eq!(
        alignments.as_slice(),
        &[Alignment::Left, Alignment::Center, Alignment::Right]
    );
    let mid_cell = &rows[0][1];
    let br_count = mid_cell
        .iter()
        .filter(|s| matches!(s, Span::LineBreak))
        .count();
    assert_eq!(
        br_count, 2,
        "expected <br> and <br /> to become Span::LineBreak"
    );
}

#[test]
fn compute_folded_block_mask_hides_nested_subsections_until_same_or_higher_heading() {
    // [H1, P, H2, P, H1, P]
    let levels = [Some(1), None, Some(2), None, Some(1), None];
    let mut folded = HashSet::new();
    folded.insert(0);
    let (hidden, counts) = compute_folded_block_mask(&levels, &folded);
    assert_eq!(hidden, vec![false, true, true, true, false, false]);
    assert_eq!(counts[0], 3);
}

#[test]
fn parses_nested_task_list_without_dropping_parent_item() {
    type ListItemSummary = (Option<(usize, bool)>, usize, String);
    let md = "- [ ] **Авторазметка** — родительский пункт\n  - Подпункт 1\n  - Подпункт 2\n- [x] Следующая задача\n";
    let blocks = parse_blocks(md);
    let items: Vec<ListItemSummary> = blocks
        .iter()
        .filter_map(|b| match b {
            Block::ListItem {
                task, depth, spans, ..
            } => {
                let txt: String = spans
                    .iter()
                    .filter_map(|sp| match sp {
                        Span::Text { text, .. } => Some(text.as_str()),
                        _ => None,
                    })
                    .collect();
                Some((*task, *depth, txt))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        items.len(),
        4,
        "all 4 list items must be preserved: {items:?}"
    );
    assert_eq!(items[0].0, Some((0, false)));
    assert_eq!(items[0].1, 0);
    assert!(items[0].2.contains("Авторазметка"));
    assert_eq!(items[1].0, None);
    assert_eq!(items[1].1, 1);
    assert!(items[1].2.contains("Подпункт 1"));
    assert_eq!(items[2].1, 1);
    assert_eq!(items[3].0, Some((1, true)));
    assert_eq!(items[3].1, 0);
}

#[test]
fn push_text_with_wikilinks_handles_empty_and_inline_embed() {
    let mut out = Vec::new();
    push_text_with_wikilinks(
        &mut out,
        "see ![[]] and ![[Note|Alias]]",
        false,
        false,
        false,
        &None,
    );
    assert!(out
        .iter()
        .any(|s| matches!(s, Span::Text { text, .. } if text.contains("[[]]"))));
    assert!(out.iter().any(|s| matches!(s, Span::WikiLink { target, display } if target == "Note" && display == "Alias")));
    assert!(!out
        .iter()
        .any(|s| matches!(s, Span::Text { text, .. } if text.ends_with('!'))));
}
