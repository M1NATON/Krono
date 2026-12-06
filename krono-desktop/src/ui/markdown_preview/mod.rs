use std::collections::HashSet;
use types::PreviewFindCtx;

mod parse;
mod render;
mod render_inner;
mod resolve;
mod spans;
mod table;
mod tasks;
mod types;

pub(crate) use render::render_inline_markdown_cell;
pub use render::render_markdown_preview;
pub use resolve::resolve_embedded_board;
pub use resolve::resolve_embedded_note;
pub use types::hash_str;
pub use types::EmbeddedNoteData;
pub use types::PreviewAction;

std::thread_local! {
    static PREVIEW_FIND_CTX: std::cell::RefCell<Option<PreviewFindCtx>> =
        const { std::cell::RefCell::new(None) };
}

/// Computes block visibility and folded child counts for `H1..=H3` heading folding.
pub fn compute_folded_block_mask(
    heading_levels: &[Option<u8>],
    folded_indices: &HashSet<usize>,
) -> (Vec<bool>, Vec<usize>) {
    let n = heading_levels.len();
    let mut hidden = vec![false; n];
    let mut counts = vec![0usize; n];
    let mut active_fold: Option<(usize, u8)> = None;

    for (idx, lvl_opt) in heading_levels.iter().enumerate() {
        if let Some((fold_idx, fold_lvl)) = active_fold {
            if let Some(lvl) = lvl_opt {
                if *lvl <= fold_lvl {
                    active_fold = None;
                } else {
                    hidden[idx] = true;
                    counts[fold_idx] += 1;
                    continue;
                }
            } else {
                hidden[idx] = true;
                counts[fold_idx] += 1;
                continue;
            }
        }
        if let Some(lvl) = lvl_opt {
            if *lvl <= 3 && folded_indices.contains(&idx) {
                active_fold = Some((idx, *lvl));
            }
        }
    }

    (hidden, counts)
}

#[cfg(test)]
mod tests;
