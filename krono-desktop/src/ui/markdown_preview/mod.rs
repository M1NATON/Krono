use std::collections::HashSet;
use tasks::match_task_prefix;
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

/// Toggles the `target_idx`-th Markdown task checkbox outside fenced code blocks.
#[allow(dead_code)]
pub fn toggle_markdown_task(body: &str, target_idx: usize) -> Option<String> {
    let mut out = String::with_capacity(body.len());
    let mut in_fence: Option<char> = None;
    let mut current_idx = 0usize;
    let mut toggled = false;

    for segment in body.split_inclusive('\n') {
        let trimmed_start = segment.trim_start();
        if trimmed_start.starts_with("```") {
            if in_fence == Some('`') {
                in_fence = None;
            } else if in_fence.is_none() {
                in_fence = Some('`');
            }
            out.push_str(segment);
            continue;
        } else if trimmed_start.starts_with("~~~") {
            if in_fence == Some('~') {
                in_fence = None;
            } else if in_fence.is_none() {
                in_fence = Some('~');
            }
            out.push_str(segment);
            continue;
        }

        if in_fence.is_none() && !toggled {
            let indent = segment.len() - trimmed_start.len();
            let prefix = &segment[..indent];
            if let Some((to, rest)) = match_task_prefix(trimmed_start) {
                if current_idx == target_idx {
                    out.push_str(prefix);
                    out.push_str(&to);
                    out.push_str(rest);
                    toggled = true;
                    continue;
                }
                current_idx += 1;
            }
        }
        out.push_str(segment);
    }

    if toggled {
        Some(out)
    } else {
        None
    }
}

#[cfg(test)]
mod tests;
