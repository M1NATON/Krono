use krono_core::note::{NoteMeta, NoteStatus};
use std::collections::HashSet;

#[test]
fn space_roots_follow_modules_and_folder_preference() {
    use super::{
        search::is_system_root_folder,
        tree::{build_flat_sidebar_tree, FlatSidebarRow},
    };
    use crate::ui::{PagesKindFilter, PagesSortOrder, SidebarModulesState, TagFilterMode};
    let mut modules = SidebarModulesState {
        show_block: true,
        show_media_library: true,
        show_english: true,
        show_storyboard: true,
        study_language: "Spanish".into(),
        nav_tasks: true,
        nav_graph: true,
        nav_overview: true,
        custom_titlebar: true,
    };
    let roots = [
        "daily",
        "КИНОТЕКА",
        "сценарии",
        "Испанский",
        "Spanish",
        "English",
        "Английский",
        "youtube",
        "krono",
        "weekly",
    ];
    for name in &roots[..5] {
        assert!(is_system_root_folder(name, &modules), "{name}");
    }
    for name in [
        " ДНЕВНИК ",
        "Сценарии\u{306}",
        "MEDIA LIBRARY",
        "испанский",
        "scripts",
    ] {
        assert!(is_system_root_folder(name, &modules), "{name}");
    }
    let notes = roots.map(|root| dummy_note(&format!("{root}/a.md")));
    let folders = roots.map(String::from);
    let visible = |show, m: &SidebarModulesState| {
        let tree = build_flat_sidebar_tree(
            1,
            &notes,
            &[],
            &folders,
            &[],
            &HashSet::new(),
            &[],
            &[],
            PagesKindFilter::All,
            PagesSortOrder::NameAsc,
            TagFilterMode::Any,
            show,
            crate::i18n::Lang::En,
            Some(m),
        );
        tree.rows
            .into_iter()
            .filter_map(|row| match row {
                FlatSidebarRow::Folder { folder_path, .. } => Some(folder_path),
                _ => None,
            })
            .collect::<HashSet<_>>()
    };
    assert_eq!(
        visible(false, &modules),
        HashSet::from([
            "English".into(),
            "Английский".into(),
            "youtube".into(),
            "krono".into(),
            "weekly".into()
        ])
    );
    assert_eq!(visible(true, &modules), folders.iter().cloned().collect());
    modules.show_storyboard = false;
    assert!(visible(false, &modules).contains("сценарии"));
    modules.study_language = "ИСПАНСКИЙ".into();
    assert!(is_system_root_folder("Spanish", &modules));
    modules.study_language.clear();
    assert!(is_system_root_folder("Англии\u{306}скии\u{306}", &modules));
    modules.show_block = false;
    assert_eq!(visible(false, &modules).len(), roots.len() - 1);
}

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
