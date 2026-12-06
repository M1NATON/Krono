//! MRU stack for `Ctrl+Tab`, plus the state of the hold-Ctrl switcher overlay.
//!
//! `recent_tabs` is the persisted tab order (with pinned tabs first); this stack only records
//! which documents were visited, most recent first. The switcher snapshot is always the MRU
//! order merged with every open tab, so restored-session tabs cannot be missing from it.

use crate::ui::NavTarget;
use krono_core::path::VaultFileKind;
use std::time::Instant;

const MAX_MRU: usize = 32;

/// Views (`NavTarget::View`) are not tabs; they never enter the MRU list.
fn is_tab_target(target: &NavTarget) -> bool {
    !matches!(target, NavTarget::View(_))
}

/// MRU order first (only entries still open), then every other open tab, newest stack last.
pub(crate) fn merged_order(mru: &[NavTarget], open: &[NavTarget]) -> Vec<NavTarget> {
    let mut out = Vec::with_capacity(open.len().max(mru.len()));
    for target in mru {
        if is_tab_target(target) && open.contains(target) && !out.contains(target) {
            out.push(target.clone());
        }
    }
    for target in open {
        if is_tab_target(target) && !out.contains(target) {
            out.push(target.clone());
        }
    }
    out
}

#[derive(Clone, Default)]
pub(crate) struct TabMru {
    stack: Vec<NavTarget>,
}

impl TabMru {
    /// Marks `target` as the most recently used entry.
    pub(crate) fn touch(&mut self, target: &NavTarget) {
        if !is_tab_target(target) {
            return;
        }
        self.stack.retain(|t| t != target);
        self.stack.insert(0, target.clone());
        if self.stack.len() > MAX_MRU {
            self.stack.truncate(MAX_MRU);
        }
    }

    pub(crate) fn retain(&mut self, keep: impl Fn(&NavTarget) -> bool) {
        self.stack.retain(|t| keep(t));
    }

    pub(crate) fn remap(&mut self, mut f: impl FnMut(&mut NavTarget)) {
        for item in &mut self.stack {
            f(item);
        }
    }

    /// Rebuilds the stack from the tab bar, keeping MRU order for still-open tabs and appending
    /// the rest (restored session, opened without going through navigation hooks).
    pub(crate) fn seed(&mut self, open: &[NavTarget], active: Option<&NavTarget>) {
        let mut order = merged_order(&self.stack, open);
        if let Some(active) = active.filter(|t| is_tab_target(t)) {
            if let Some(pos) = order.iter().position(|t| t == active) {
                let item = order.remove(pos);
                order.insert(0, item);
            } else {
                order.insert(0, active.clone());
            }
        }
        order.truncate(MAX_MRU);
        self.stack = order;
    }

    /// Order of the `Ctrl+Tab` overlay: MRU first, then all remaining open tabs.
    pub(crate) fn merged_with(&self, open: &[NavTarget]) -> Vec<NavTarget> {
        merged_order(&self.stack, open)
    }
}

#[derive(Clone)]
pub(crate) struct TabSwitchEntry {
    pub target: NavTarget,
    pub title: String,
    pub kind: VaultFileKind,
}

#[derive(Clone)]
pub(crate) struct CtrlTabState {
    /// Document that was active when the switcher opened; `Esc` returns to it.
    pub original: Option<NavTarget>,
    /// Frozen snapshot: cycling must not reorder it, only `Ctrl` release commits.
    pub entries: Vec<TabSwitchEntry>,
    pub selected: usize,
    pub opened_at: Instant,
    /// Set on the second `Tab`; the overlay is hidden until then or after the hold delay.
    pub second_press: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(p: &str) -> NavTarget {
        NavTarget::Note(p.to_string())
    }

    #[test]
    fn touch_moves_entry_to_front_once() {
        let mut mru = TabMru::default();
        mru.touch(&note("a.md"));
        mru.touch(&note("b.md"));
        mru.touch(&note("a.md"));
        assert_eq!(mru.stack, vec![note("a.md"), note("b.md")]);
    }

    #[test]
    fn touch_ignores_view_targets() {
        let mut mru = TabMru::default();
        mru.touch(&NavTarget::View(crate::ui::ViewMode::Graph));
        assert!(mru.stack.is_empty());
    }

    #[test]
    fn retain_drops_closed_targets() {
        let mut mru = TabMru::default();
        mru.touch(&note("a.md"));
        mru.touch(&note("b.md"));
        mru.retain(|t| t != &note("a.md"));
        assert_eq!(mru.stack, vec![note("b.md")]);
    }

    #[test]
    fn snapshot_merge_appends_restored_tabs_after_mru() {
        let open = vec![
            note("a.md"),
            note("b.md"),
            note("c.md"),
            note("d.md"),
            note("e.md"),
        ];
        let mut mru = TabMru::default();
        mru.touch(&note("d.md"));
        mru.touch(&note("b.md"));
        assert_eq!(
            mru.merged_with(&open),
            vec![
                note("b.md"),
                note("d.md"),
                note("a.md"),
                note("c.md"),
                note("e.md")
            ]
        );
    }

    #[test]
    fn snapshot_merge_skips_closed_and_duplicate_tabs() {
        let mut mru = TabMru::default();
        mru.touch(&note("closed.md"));
        mru.touch(&note("b.md"));
        mru.touch(&note("b.md"));
        let open = vec![note("b.md"), note("a.md")];
        assert_eq!(mru.merged_with(&open), vec![note("b.md"), note("a.md")]);
    }

    #[test]
    fn seed_puts_active_on_top_and_keeps_the_rest() {
        let open = vec![note("a.md"), note("b.md"), note("c.md")];
        let mut mru = TabMru::default();
        mru.touch(&note("c.md"));
        mru.touch(&note("b.md"));
        mru.seed(&open, Some(&note("a.md")));
        assert_eq!(
            mru.merged_with(&open),
            vec![note("a.md"), note("b.md"), note("c.md")]
        );
    }

    #[test]
    fn seed_handles_empty_session() {
        let mut mru = TabMru::default();
        mru.touch(&note("stale.md"));
        mru.seed(&[], None);
        assert!(mru.stack.is_empty());
    }
}
