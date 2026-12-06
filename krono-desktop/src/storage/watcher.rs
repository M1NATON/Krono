use crate::storage::vault::list_vault_files;
use eframe::egui;
use notify::{RecursiveMode, Watcher};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver, Sender},
        Arc, Mutex,
    },
    time::{Duration, Instant},
};

pub struct VaultWatcher {
    rx: Receiver<()>,
    vault_dir: Arc<Mutex<PathBuf>>,
    in_flight_writes: Arc<AtomicUsize>,
    reset_flag: Arc<AtomicBool>,
    dir_changed: Arc<AtomicBool>,
    stop_flag: Arc<AtomicBool>,
}

/// RAII guard that suppresses watcher change notifications while an internal write is in flight,
/// then sets `reset_flag` strictly after the write finishes.
pub struct InternalWriteGuard {
    in_flight: Arc<AtomicUsize>,
    reset_flag: Arc<AtomicBool>,
}

impl Drop for InternalWriteGuard {
    fn drop(&mut self) {
        self.reset_flag.store(true, Ordering::SeqCst);
        self.in_flight.fetch_sub(1, Ordering::SeqCst);
    }
}

impl VaultWatcher {
    pub fn spawn(initial_vault: PathBuf, ctx: egui::Context) -> Self {
        let (tx, rx): (Sender<()>, Receiver<()>) = mpsc::channel();
        let vault_dir = Arc::new(Mutex::new(initial_vault));
        let in_flight_writes = Arc::new(AtomicUsize::new(0));
        let reset_flag = Arc::new(AtomicBool::new(false));
        let dir_changed = Arc::new(AtomicBool::new(false));
        let stop_flag = Arc::new(AtomicBool::new(false));

        let dir_clone = Arc::clone(&vault_dir);
        let in_flight_clone = Arc::clone(&in_flight_writes);
        let reset_clone = Arc::clone(&reset_flag);
        let dir_changed_clone = Arc::clone(&dir_changed);
        let stop_clone = Arc::clone(&stop_flag);

        std::thread::Builder::new()
            .name("krono-vault-watcher".into())
            .spawn(move || {
                let (fs_tx, fs_rx) = mpsc::channel();
                let root_for_cb = Arc::clone(&dir_clone);
                let mut watcher =
                    notify::recommended_watcher(move |res: notify::Result<notify::Event>| {
                        if let Ok(ev) = res {
                            let root = root_for_cb.lock().map(|g| g.clone()).unwrap_or_default();
                            if is_relevant_fs_event(&ev, &root) {
                                let _ = fs_tx.send(());
                            }
                        }
                    })
                    .ok();

                let mut watched_dir = current_vault_dir(&dir_clone);
                let mut watched_ok = watcher
                    .as_mut()
                    .is_some_and(|w| w.watch(&watched_dir, RecursiveMode::Recursive).is_ok());
                let mut fallback_interval = if watched_ok {
                    Duration::from_secs(60)
                } else {
                    Duration::from_secs(5)
                };
                let mut last_fallback = Instant::now();
                let mut prev = snapshot(&dir_clone);

                while !stop_clone.load(Ordering::Relaxed) {
                    let got_event = fs_rx.recv_timeout(Duration::from_millis(500)).is_ok();
                    if stop_clone.load(Ordering::Relaxed) {
                        break;
                    }
                    if dir_changed_clone.swap(false, Ordering::SeqCst) {
                        let new_dir = current_vault_dir(&dir_clone);
                        if let Some(ref mut w) = watcher {
                            let _ = w.unwatch(&watched_dir);
                            watched_ok = w.watch(&new_dir, RecursiveMode::Recursive).is_ok();
                        }
                        watched_dir = new_dir;
                        fallback_interval = if watched_ok {
                            Duration::from_secs(60)
                        } else {
                            Duration::from_secs(5)
                        };
                        while fs_rx.try_recv().is_ok() {}
                        prev = snapshot(&dir_clone);
                        last_fallback = Instant::now();
                        continue;
                    }
                    if got_event {
                        std::thread::sleep(Duration::from_millis(180));
                        while fs_rx.try_recv().is_ok() {}
                    }
                    if in_flight_clone.load(Ordering::SeqCst) > 0 {
                        continue;
                    }
                    if reset_clone.swap(false, Ordering::SeqCst) {
                        prev = snapshot(&dir_clone);
                        last_fallback = Instant::now();
                        continue;
                    }
                    if got_event || last_fallback.elapsed() >= fallback_interval {
                        last_fallback = Instant::now();
                        let next = snapshot(&dir_clone);
                        if next != prev {
                            prev = next;
                            if tx.send(()).is_ok() {
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            })
            .ok();

        Self {
            rx,
            vault_dir,
            in_flight_writes,
            reset_flag,
            dir_changed,
            stop_flag,
        }
    }

    pub fn set_vault_dir(&self, new_dir: PathBuf) {
        if let Ok(mut guard) = self.vault_dir.lock() {
            *guard = new_dir;
            self.reset_flag.store(true, Ordering::SeqCst);
            self.dir_changed.store(true, Ordering::SeqCst);
        }
    }

    #[must_use]
    pub fn scoped_write(&self) -> InternalWriteGuard {
        self.in_flight_writes.fetch_add(1, Ordering::SeqCst);
        InternalWriteGuard {
            in_flight: Arc::clone(&self.in_flight_writes),
            reset_flag: Arc::clone(&self.reset_flag),
        }
    }

    /// Call after an internal save/delete to prevent redundant reload notification.
    pub fn mark_internal_change(&self) {
        self.reset_flag.store(true, Ordering::SeqCst);
    }

    pub fn poll_changed(&self) -> bool {
        let mut changed = false;
        while self.rx.try_recv().is_ok() {
            changed = true;
        }
        changed
    }
}

impl Drop for VaultWatcher {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
    }
}

fn current_vault_dir(dir_lock: &Arc<Mutex<PathBuf>>) -> PathBuf {
    dir_lock.lock().map(|g| g.clone()).unwrap_or_default()
}

fn is_relevant_fs_event(ev: &notify::Event, vault_root: &Path) -> bool {
    if matches!(ev.kind, notify::EventKind::Access(_)) {
        return false;
    }
    if ev.paths.is_empty() {
        return true;
    }
    ev.paths.iter().any(|p| {
        let rel = p.strip_prefix(vault_root).unwrap_or(p);
        !rel.components().any(|c| {
            c.as_os_str()
                .to_str()
                .is_some_and(krono_core::path::is_hidden_name)
        })
    })
}

fn snapshot(dir_lock: &Arc<Mutex<PathBuf>>) -> BTreeMap<String, (i64, u64)> {
    let dir = current_vault_dir(dir_lock);
    if dir.as_os_str().is_empty() {
        return BTreeMap::new();
    }
    list_vault_files(&dir)
        .into_iter()
        .map(|f| (f.rel_path, (f.modified, f.size)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scoped_write_guard_tracks_in_flight_and_sets_reset_on_drop() {
        let in_flight = Arc::new(AtomicUsize::new(0));
        let reset_flag = Arc::new(AtomicBool::new(false));

        let g1 = {
            in_flight.fetch_add(1, Ordering::SeqCst);
            InternalWriteGuard {
                in_flight: Arc::clone(&in_flight),
                reset_flag: Arc::clone(&reset_flag),
            }
        };
        assert_eq!(in_flight.load(Ordering::SeqCst), 1);
        assert!(!reset_flag.load(Ordering::SeqCst));

        {
            in_flight.fetch_add(1, Ordering::SeqCst);
            let _g2 = InternalWriteGuard {
                in_flight: Arc::clone(&in_flight),
                reset_flag: Arc::clone(&reset_flag),
            };
            assert_eq!(in_flight.load(Ordering::SeqCst), 2);
        }
        assert_eq!(in_flight.load(Ordering::SeqCst), 1);
        assert!(reset_flag.swap(false, Ordering::SeqCst));

        drop(g1);
        assert_eq!(in_flight.load(Ordering::SeqCst), 0);
        assert!(reset_flag.load(Ordering::SeqCst));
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

        let lock = Arc::new(Mutex::new(dir.clone()));
        let snap = snapshot(&lock);
        assert!(snap.contains_key("note.md"), "{snap:?}");
        assert!(lock.try_lock().is_ok());

        let _ = std::fs::remove_dir_all(&dir);
    }
}
