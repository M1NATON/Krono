use krono_core::note::{NoteMeta, NoteStatus};
use std::collections::HashSet;

fn dummy_note(path: &str) -> NoteMeta {
    NoteMeta {
        path: path.into(),
        title: path.into(),
        status: Some(NoteStatus::Todo),
        tags: Vec::new(),
        excerpt: String::new(),
        modified: 0,
        word_count: 0,
        pinned: false,
        board_order: 0,
    }
}

#[test]
fn build_flat_sidebar_tree_sorts_pins_folders_and_respects_expanded() {
    use super::tree::{build_flat_sidebar_tree, FlatSidebarRow};
    use crate::i18n::Lang;
    use crate::ui::{PagesKindFilter, PagesSortOrder, TagFilterMode};

    let mut pinned_note = dummy_note("beta/pinned.md");
    pinned_note.title = "Pinned Z".into();
    pinned_note.pinned = true;

    let mut alpha_note = dummy_note("alpha/a.md");
    alpha_note.title = "A Note".into();

    let mut hidden_child = dummy_note("beta/child.md");
    hidden_child.title = "Hidden Child".into();

    let notes = vec![pinned_note, alpha_note, hidden_child];
    let mut expanded = HashSet::new();
    expanded.insert("alpha".to_string());

    let cached = build_flat_sidebar_tree(
        1,
        &notes,
        &[],
        &[],
        &[],
        &expanded,
        &["beta".to_string()],
        &[],
        PagesKindFilter::All,
        PagesSortOrder::NameAsc,
        TagFilterMode::Any,
        false,
        Lang::En,
        None,
    );

    assert_eq!(cached.pinned.len(), 1);
    assert_eq!(cached.filtered_count, 3);
    // "beta" is pinned so it comes before "alpha", but "beta" is collapsed so its children are omitted.
    let labels: Vec<&str> = cached
        .rows
        .iter()
        .map(|r| match r {
            FlatSidebarRow::Folder { folder_path, .. } => folder_path.as_str(),
            FlatSidebarRow::Entry { entry, .. } => entry.resolve(&notes, &[]).path(),
        })
        .collect();
    assert_eq!(labels, vec!["beta", "alpha", "alpha/a.md"]);
}
