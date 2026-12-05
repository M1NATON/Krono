use super::tree::{estimate_folder_height, insert_into_tree, FolderNode, TreeEntry};
use krono_core::note::NoteMeta;
use std::collections::HashSet;

use krono_core::note::NoteStatus;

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
fn estimates_folder_heights_accurately() {
    let empty = FolderNode::default();
    let expanded = HashSet::new();
    assert_eq!(
        estimate_folder_height(&empty, "", &expanded, 6.0, false),
        0.0
    );

    let a = dummy_note("projects/a.md");
    let b = dummy_note("projects/sub/b.md");
    let c = dummy_note("projects/sub/c.md");

    let mut root = FolderNode::default();
    for note in [&a, &b, &c] {
        let parts: Vec<&str> = note.path.split('/').collect();
        insert_into_tree(&mut root, &parts, TreeEntry::Note(note));
    }

    let projects = root.subfolders.get("projects").unwrap();
    assert_eq!(
        estimate_folder_height(projects, "projects", &expanded, 6.0, false),
        27.0 + 6.0 + 28.0
    );

    let mut expanded_sub = HashSet::new();
    expanded_sub.insert("projects/sub".to_string());
    assert_eq!(
        estimate_folder_height(projects, "projects", &expanded_sub, 6.0, false),
        27.0 + 6.0 + (28.0 + 6.0 + 28.0) + 6.0 + 28.0
    );
    assert_eq!(
        estimate_folder_height(projects, "projects", &expanded_sub, 6.0, true),
        34.0 + 6.0 + (38.0 + 6.0 + 38.0) + 6.0 + 38.0
    );
}
