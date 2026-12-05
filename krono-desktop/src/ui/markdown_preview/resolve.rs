use super::types::EmbeddedNoteData;
use krono_core::collection::CollectionDoc;
use krono_core::path::vault_file_stem;
use std::collections::HashMap;

pub fn resolve_embedded_note<'a>(
    target: &str,
    notes: &'a HashMap<String, EmbeddedNoteData>,
) -> Option<&'a EmbeddedNoteData> {
    let t = target.trim().replace('\\', "/").to_lowercase();
    if t.is_empty() {
        return None;
    }
    let with_md = if t.ends_with(".md") {
        t.clone()
    } else {
        format!("{t}.md")
    };
    if let Some(hit) = notes.get(&t).or_else(|| notes.get(&with_md)) {
        return Some(hit);
    }
    let stem_t = vault_file_stem(&t).to_lowercase();
    notes.values().find(|n| {
        let low = n.path.to_lowercase();
        low == t
            || low == with_md
            || low.ends_with(&format!("/{with_md}"))
            || vault_file_stem(&low).to_lowercase() == stem_t
            || n.title.trim().to_lowercase() == stem_t
    })
}

pub fn resolve_embedded_board<'a>(
    target: &str,
    boards: &'a HashMap<String, CollectionDoc>,
) -> Option<(&'a String, &'a CollectionDoc)> {
    let t = target.trim().replace('\\', "/").to_lowercase();
    if t.is_empty() {
        return None;
    }
    if let Some(hit) = boards.iter().find(|(k, _)| k.to_lowercase() == t) {
        return Some(hit);
    }
    let stem_t = vault_file_stem(&t).to_lowercase();
    boards.iter().find(|(k, doc)| {
        k.to_lowercase().ends_with(&format!("/{t}"))
            || vault_file_stem(k).to_lowercase() == stem_t
            || doc.title.trim().to_lowercase() == stem_t
    })
}
