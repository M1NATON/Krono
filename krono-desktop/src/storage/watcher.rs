use crate::storage::vault::list_vault_files;
use eframe::egui;
use notify::{RecursiveMode, Watcher};
use std::{
    collections::{BTreeMap, BTreeSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WatcherUpdate {
    pub vault_epoch: u64,
    pub full_rescan: bool,
    pub changed_paths: Vec<String>,
}

pub struct VaultWatcher {
    rx: Receiver<WatcherUpdate>,
    state: Arc<WatchState>,
}

#[derive(Default)]
struct WatchState {
    vault_dir: Mutex<PathBuf>,
    vault_epoch: AtomicU64,
    in_flight_writes: AtomicUsize,
    write_seq: AtomicU64,
    suppressed_paths: Mutex<Vec<String>>,
    suppressed_all: AtomicBool,
    stop_flag: AtomicBool,
}

/// Keeps watcher updates pending until the internal write has finished.
pub struct InternalWriteGuard {
    state: Arc<WatchState>,
}

impl Drop for InternalWriteGuard {
    fn drop(&mut self) {
        let _writes = self.state.suppressed_paths.lock().unwrap();
        self.state.write_seq.fetch_add(1, Ordering::SeqCst);
        self.state.in_flight_writes.fetch_sub(1, Ordering::SeqCst);
    }
}

impl VaultWatcher {
    pub fn spawn(initial_vault: PathBuf, ctx: egui::Context) -> Self {
        let (tx, rx) = mpsc::channel();
        let state = Arc::new(WatchState::new(initial_vault));
        let worker = Arc::clone(&state);
        std::thread::Builder::new()
            .name("krono-vault-watcher".into())
            .spawn(move || worker.run(tx, ctx))
            .ok();
        Self { rx, state }
    }

    pub fn vault_epoch(&self) -> u64 {
        self.state.vault_epoch.load(Ordering::SeqCst)
    }

    pub fn set_vault_dir(&self, new_dir: PathBuf) {
        let mut suppressed = self.state.suppressed_paths.lock().unwrap();
        let mut dir = self.state.vault_dir.lock().unwrap();
        *dir = new_dir;
        suppressed.clear();
        self.state.suppressed_all.store(false, Ordering::SeqCst);
        self.state.vault_epoch.fetch_add(1, Ordering::SeqCst);
    }

    #[must_use]
    pub fn scoped_write(&self) -> InternalWriteGuard {
        self.scoped_write_for(std::iter::empty::<String>())
    }

    #[must_use]
    pub fn scoped_write_for<I, S>(&self, rel_paths: I) -> InternalWriteGuard
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.state.record_write(rel_paths, true);
        InternalWriteGuard {
            state: Arc::clone(&self.state),
        }
    }

    /// Call after an internal save/delete to prevent redundant reload notification.
    #[cfg(test)]
    pub fn mark_internal_paths<I, S>(&self, rel_paths: I)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.state.record_write(rel_paths, false);
    }

    pub fn poll_update(&self) -> Option<WatcherUpdate> {
        let epoch = self.vault_epoch();
        let mut pending = Changes::default();
        for update in self.rx.try_iter().filter(|u| u.vault_epoch == epoch) {
            pending.full_rescan |= update.full_rescan;
            pending.paths.extend(update.changed_paths);
        }
        pending.into_update(epoch)
    }

    #[cfg(test)]
    pub fn poll_changed(&self) -> bool {
        self.poll_update().is_some()
    }
}

impl Drop for VaultWatcher {
    fn drop(&mut self) {
        self.state.stop_flag.store(true, Ordering::Relaxed);
    }
}

type Snapshot = BTreeMap<String, (i64, u64)>;

#[derive(Default)]
struct Changes {
    full_rescan: bool,
    paths: BTreeSet<String>,
}

impl Changes {
    fn is_empty(&self) -> bool {
        !self.full_rescan && self.paths.is_empty()
    }

    fn merge(&mut self, other: Self) {
        self.full_rescan |= other.full_rescan;
        self.paths.extend(other.paths);
    }

    fn into_update(self, vault_epoch: u64) -> Option<WatcherUpdate> {
        (!self.is_empty()).then(|| WatcherUpdate {
            vault_epoch,
            full_rescan: self.full_rescan,
            changed_paths: self.paths.into_iter().collect(),
        })
    }
}

impl WatchState {
    fn new(vault_dir: PathBuf) -> Self {
        Self {
            vault_dir: Mutex::new(vault_dir),
            vault_epoch: AtomicU64::new(1),
            ..Self::default()
        }
    }

    fn record_write<I, S>(&self, rel_paths: I, scoped: bool)
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        let paths: Vec<_> = rel_paths
            .into_iter()
            .map(|path| path.into().replace('\\', "/"))
            .collect();
        let mut suppressed = self.suppressed_paths.lock().unwrap();
        if scoped {
            self.in_flight_writes.fetch_add(1, Ordering::SeqCst);
        }
        if paths.is_empty() {
            self.suppressed_all.store(true, Ordering::SeqCst);
        } else {
            suppressed.extend(paths);
        }
        self.write_seq.fetch_add(1, Ordering::SeqCst);
    }

    fn run(&self, tx: Sender<WatcherUpdate>, ctx: egui::Context) {
        let receive_interval = Duration::from_millis(500);
        while !self.stop_flag.load(Ordering::Relaxed) {
            let (dir, epoch) = {
                let dir = self.vault_dir.lock().unwrap();
                (dir.clone(), self.vault_epoch.load(Ordering::SeqCst))
            };
            // Each watch owns its callback and channel, so late events from the old
            // registration cannot enter a new epoch, even when the path is unchanged.
            let (fs_tx, fs_rx) = mpsc::channel();
            let watch_root = std::path::absolute(&dir).unwrap_or_else(|_| dir.clone());
            let callback_root = watch_root.clone();
            let mut watcher = notify::recommended_watcher(move |event| {
                let changes = notify_changes(event, &callback_root);
                if !changes.is_empty() {
                    let _ = fs_tx.send(changes);
                }
            })
            .ok();
            let watched = !dir.as_os_str().is_empty()
                && watcher
                    .as_mut()
                    .is_some_and(|w| w.watch(&watch_root, RecursiveMode::Recursive).is_ok());
            let fallback_interval = Duration::from_secs(if watched { 60 } else { 5 });
            let mut last_scan = Instant::now();
            let mut prev = None;
            let mut pending = Changes::default();

            while !self.stop_flag.load(Ordering::Relaxed)
                && self.vault_epoch.load(Ordering::SeqCst) == epoch
            {
                if let Some(next) = self.settle(
                    epoch,
                    prev.as_ref(),
                    &mut pending,
                    last_scan.elapsed() >= fallback_interval,
                    |pending| {
                        let next = snapshot(&dir);
                        for event in fs_rx.try_iter() {
                            pending.merge(event);
                        }
                        next
                    },
                ) {
                    prev = Some(next);
                    last_scan = Instant::now();
                    if let Some(update) = std::mem::take(&mut pending).into_update(epoch) {
                        if tx.send(update).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
                match fs_rx.recv_timeout(receive_interval) {
                    Ok(event) => {
                        pending.merge(event);
                        std::thread::sleep(Duration::from_millis(180));
                        for event in fs_rx.try_iter() {
                            pending.merge(event);
                        }
                    }
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => std::thread::sleep(receive_interval),
                }
            }
        }
    }

    fn settle(
        &self,
        epoch: u64,
        prev: Option<&Snapshot>,
        pending: &mut Changes,
        fallback_due: bool,
        read_snapshot: impl FnOnce(&mut Changes) -> Snapshot,
    ) -> Option<Snapshot> {
        // Writers, vault switches, and both snapshot checks synchronize on this lock.
        // Release it for the walk so writers can proceed while the vault is read.
        let (seq_before, suppressed_paths, suppressed_all) = {
            let mut paths = self.suppressed_paths.lock().unwrap();
            if self.vault_epoch.load(Ordering::SeqCst) != epoch
                || self.in_flight_writes.load(Ordering::SeqCst) > 0
            {
                return None;
            }
            let seq_before = self.write_seq.load(Ordering::SeqCst);
            let suppressed_all = self.suppressed_all.swap(false, Ordering::SeqCst);
            if prev.is_some()
                && !fallback_due
                && pending.is_empty()
                && paths.is_empty()
                && !suppressed_all
            {
                return None;
            }
            (seq_before, std::mem::take(&mut *paths), suppressed_all)
        };
        let next = read_snapshot(pending);
        {
            let mut paths = self.suppressed_paths.lock().unwrap();
            if self.vault_epoch.load(Ordering::SeqCst) != epoch {
                return None;
            }
            if self.in_flight_writes.load(Ordering::SeqCst) > 0
                || self.write_seq.load(Ordering::SeqCst) != seq_before
            {
                paths.extend(suppressed_paths);
                if suppressed_all {
                    self.suppressed_all.store(true, Ordering::SeqCst);
                }
                return None;
            }
        }

        if suppressed_all {
            // Legacy writes have no attribution; retain notify and snapshot hints.
            if let Some(prev) = prev {
                pending.paths.extend(
                    next.iter()
                        .filter(|(path, meta)| prev.get(*path) != Some(*meta))
                        .map(|(path, _)| path.clone()),
                );
                pending.paths.extend(
                    prev.keys()
                        .filter(|path| !next.contains_key(*path))
                        .cloned(),
                );
            }
            for path in suppressed_paths {
                pending.paths.remove(&path);
            }
        } else {
            if let Some(prev) = prev {
                pending.paths.extend(
                    next.iter()
                        .filter(|(path, meta)| prev.get(*path) != Some(*meta))
                        .map(|(path, _)| path.clone()),
                );
                pending.paths.extend(
                    prev.keys()
                        .filter(|path| !next.contains_key(*path))
                        .cloned(),
                );
            }
            for path in suppressed_paths {
                pending.paths.remove(&path);
            }
        }
        Some(next)
    }
}

fn notify_changes(result: notify::Result<notify::Event>, vault_root: &Path) -> Changes {
    let mut changes = Changes::default();
    let Ok(event) = result else {
        changes.full_rescan = true;
        return changes;
    };
    if matches!(event.kind, notify::EventKind::Access(_)) {
        return changes;
    }
    changes.full_rescan = event.paths.is_empty() || event.need_rescan();
    for path in event.paths {
        let Ok(rel) = path.strip_prefix(vault_root) else {
            continue;
        };
        let rel = rel.to_string_lossy().replace('\\', "/");
        if rel.is_empty() {
            changes.full_rescan = true;
        } else if !krono_core::path::has_hidden_segment(&rel) {
            changes.paths.insert(rel);
        }
    }
    changes
}

fn snapshot(dir: &Path) -> Snapshot {
    if dir.as_os_str().is_empty() {
        return Snapshot::new();
    }
    list_vault_files(dir)
        .into_iter()
        .map(|f| (f.rel_path, (f.modified, f.size)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use notify::{
        event::{Flag, ModifyKind, RenameMode},
        Event, EventKind,
    };
    use std::sync::Barrier;

    fn watcher_without_thread() -> (VaultWatcher, Sender<WatcherUpdate>) {
        let (tx, rx) = mpsc::channel();
        let watcher = VaultWatcher {
            rx,
            state: Arc::new(WatchState::new(PathBuf::from("vault"))),
        };
        (watcher, tx)
    }

    fn file_state(files: &[(&str, i64)]) -> Snapshot {
        files
            .iter()
            .map(|&(path, time)| (path.to_owned(), (time, 8)))
            .collect()
    }

    #[test]
    fn scoped_write_guard_tracks_in_flight_and_advances_sequence_on_drop() {
        let (watcher, _) = watcher_without_thread();
        let g1 = watcher.scoped_write();
        assert_eq!(watcher.state.in_flight_writes.load(Ordering::SeqCst), 1);
        assert_eq!(watcher.state.write_seq.load(Ordering::SeqCst), 1);
        assert!(watcher.state.suppressed_all.load(Ordering::SeqCst));

        {
            let _g2 = watcher.scoped_write();
            assert_eq!(watcher.state.in_flight_writes.load(Ordering::SeqCst), 2);
            assert_eq!(watcher.state.write_seq.load(Ordering::SeqCst), 2);
        }
        assert_eq!(watcher.state.in_flight_writes.load(Ordering::SeqCst), 1);
        assert_eq!(watcher.state.write_seq.load(Ordering::SeqCst), 3);

        drop(g1);
        assert_eq!(watcher.state.in_flight_writes.load(Ordering::SeqCst), 0);
        assert_eq!(watcher.state.write_seq.load(Ordering::SeqCst), 4);
    }

    #[test]
    fn scoped_write_suppresses_only_its_paths() {
        let (watcher, _) = watcher_without_thread();
        let prev = file_state(&[("a.md", 1), ("b.md", 1), ("notes/c.md", 1)]);
        let next = file_state(&[("a.md", 2), ("b.md", 2), ("notes/c.md", 2)]);
        let guard = watcher.scoped_write_for(["a.md", "notes\\c.md"]);
        let mut pending = Changes::default();
        pending.paths.insert("a.md".to_owned());
        assert!(watcher
            .state
            .settle(1, Some(&prev), &mut pending, false, |_| panic!(
                "write in flight"
            ))
            .is_none());
        drop(guard);

        let settled = watcher
            .state
            .settle(1, Some(&prev), &mut pending, false, |_| next.clone());
        assert_eq!(settled, Some(next));
        assert_eq!(pending.into_update(1).unwrap().changed_paths, ["b.md"]);
    }

    #[test]
    fn snapshot_overlapping_a_completed_write_retries_without_losing_paths() {
        let (watcher, _) = watcher_without_thread();
        let prev = file_state(&[("a.md", 1), ("b.md", 1), ("c.md", 1)]);
        let next = file_state(&[("a.md", 2), ("b.md", 1), ("c.md", 2)]);
        watcher.mark_internal_paths(["c.md"]);
        let mut pending = Changes::default();
        pending.paths.insert("b.md".to_owned());
        let snapshot_started = Barrier::new(2);
        let write_finished = Barrier::new(2);

        std::thread::scope(|scope| {
            let state = &watcher.state;
            let next = &next;
            let pending = &mut pending;
            let prev = &prev;
            let scan = scope.spawn(|| {
                state.settle(1, Some(prev), pending, false, |_| {
                    snapshot_started.wait();
                    write_finished.wait();
                    next.clone()
                })
            });
            snapshot_started.wait();
            drop(watcher.scoped_write_for(["a.md"]));
            write_finished.wait();
            assert!(scan.join().unwrap().is_none());
        });

        let settled = watcher
            .state
            .settle(1, Some(&prev), &mut pending, false, |_| next.clone());
        assert_eq!(settled, Some(next));
        assert_eq!(pending.into_update(1).unwrap().changed_paths, ["b.md"]);
    }

    #[test]
    fn poll_update_discards_old_epochs_and_merges_current_updates() {
        let (watcher, tx) = watcher_without_thread();
        assert_eq!(watcher.vault_epoch(), 1);
        tx.send(WatcherUpdate {
            vault_epoch: 1,
            full_rescan: true,
            changed_paths: vec!["old.md".to_owned()],
        })
        .unwrap();
        watcher.set_vault_dir(PathBuf::from("other"));
        assert_eq!(watcher.vault_epoch(), 2);
        assert_eq!(watcher.poll_update(), None);

        for (epoch, full_rescan, paths) in [
            (2, false, vec!["z.md", "a.md"]),
            (1, false, vec!["late.md"]),
            (2, true, vec!["a.md", "b.md"]),
        ] {
            tx.send(WatcherUpdate {
                vault_epoch: epoch,
                full_rescan,
                changed_paths: paths.into_iter().map(str::to_owned).collect(),
            })
            .unwrap();
        }
        let update = watcher.poll_update().unwrap();
        assert_eq!(update.vault_epoch, 2);
        assert!(update.full_rescan);
        assert_eq!(update.changed_paths, ["a.md", "b.md", "z.md"]);
        assert_eq!(watcher.poll_update(), None);
    }

    #[test]
    fn notify_path_survives_unchanged_snapshot_metadata() {
        let (watcher, _) = watcher_without_thread();
        let prev = file_state(&[("a.md", 1)]);
        let root = Path::new("vault");
        let event = Event::new(EventKind::Modify(ModifyKind::Any)).add_path(root.join("a.md"));
        let mut pending = notify_changes(Ok(event), root);
        let settled = watcher
            .state
            .settle(1, Some(&prev), &mut pending, false, |_| prev.clone());
        assert_eq!(settled, Some(prev));
        assert_eq!(pending.into_update(1).unwrap().changed_paths, ["a.md"]);
    }

    #[test]
    fn notify_paths_preserve_rename_ends_and_filter_hidden_and_outside_paths() {
        let root = Path::new("vault");
        let event = Event::new(EventKind::Modify(ModifyKind::Name(RenameMode::Both)))
            .add_path(root.join("old.md"))
            .add_path(root.join("sub").join("new.md"))
            .add_path(root.join(".krono/index.db"))
            .add_path(root.join(".git/HEAD"))
            .add_path(root.join(".trash/note.md"))
            .add_path(root.join("sub/.hidden.md"))
            .add_path(PathBuf::from("outside.md"));
        let update = notify_changes(Ok(event), root).into_update(1).unwrap();
        assert!(!update.full_rescan);
        assert_eq!(update.changed_paths, ["old.md", "sub/new.md"]);
    }

    #[test]
    fn notify_access_is_ignored_and_backend_uncertainty_requests_rescan() {
        let root = Path::new("vault");
        let access = Event::new(EventKind::Access(notify::event::AccessKind::Any));
        assert!(notify_changes(Ok(access), root).is_empty());
        assert!(notify_changes(Ok(Event::new(EventKind::Any)), root).full_rescan);
        let rescan = Event::new(EventKind::Other)
            .add_path(root.join("a.md"))
            .set_flag(Flag::Rescan);
        assert!(notify_changes(Ok(rescan), root).full_rescan);
        assert!(notify_changes(Err(notify::Error::generic("backend error")), root).full_rescan);
    }

    #[test]
    fn watcher_detects_external_file_creation_promptly() {
        let dir = std::env::temp_dir().join(format!("krono_notify_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let watcher = VaultWatcher::spawn(dir.clone(), egui::Context::default());
        std::thread::sleep(Duration::from_millis(250));
        std::fs::write(dir.join("external.md"), b"# Hello\n").unwrap();

        let mut detected = false;
        for _ in 0..30 {
            if watcher.poll_changed() {
                detected = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        assert!(
            detected,
            "expected notify watcher to detect external.md promptly"
        );

        drop(watcher);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn snapshot_reads_vault_without_holding_mutex() {
        let dir = std::env::temp_dir().join(format!("krono_snapshot_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("note.md"), b"# Note\n").unwrap();
        let state = WatchState::new(dir.clone());

        let snap = state
            .settle(1, None, &mut Changes::default(), false, |_| {
                let path = state.vault_dir.try_lock().unwrap().clone();
                snapshot(&path)
            })
            .unwrap();
        assert!(snap.contains_key("note.md"), "{snap:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }
}
