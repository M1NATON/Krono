use crate::i18n::Lang;
use crate::sync::github::{sync_with_github, test_connection, RepoInfo, SyncSummary};
use eframe::egui;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
};
use zeroize::Zeroizing;

#[derive(Clone, Debug)]
pub enum SyncEvent {
    TestResult(Result<RepoInfo, String>),
    SyncResult(Result<SyncSummary, String>),
}

pub struct SyncWorker {
    tx: Sender<SyncEvent>,
    rx: Receiver<SyncEvent>,
    busy: bool,
}

pub struct SyncRequest {
    pub vault_dir: PathBuf,
    pub base_hashes: HashMap<String, String>,
    pub repo: String,
    pub branch: String,
    pub token: Zeroizing<String>,
    pub lang: Lang,
}

impl SyncWorker {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            tx,
            rx,
            busy: false,
        }
    }

    pub fn is_busy(&self) -> bool {
        self.busy
    }

    fn handle_spawn_result<T>(
        &mut self,
        res: std::io::Result<T>,
        err_event: impl FnOnce(String) -> SyncEvent,
    ) {
        match res {
            Ok(_) => self.busy = true,
            Err(e) => {
                let _ = self.tx.send(err_event(format!("spawn thread: {e}")));
            }
        }
    }

    pub fn start_test(
        &mut self,
        repo: String,
        token: Zeroizing<String>,
        lang: Lang,
        ctx: egui::Context,
    ) {
        if self.busy {
            return;
        }
        let tx = self.tx.clone();
        let spawn_res = std::thread::Builder::new()
            .name("krono-github-test".into())
            .spawn(move || {
                let res = test_connection(&repo, &token, lang);
                let _ = tx.send(SyncEvent::TestResult(res));
                ctx.request_repaint();
            });
        self.handle_spawn_result(spawn_res, |msg| SyncEvent::TestResult(Err(msg)));
    }

    pub fn start_sync(&mut self, req: SyncRequest, ctx: egui::Context) {
        if self.busy {
            return;
        }
        let tx = self.tx.clone();
        let spawn_res = std::thread::Builder::new()
            .name("krono-github-sync".into())
            .spawn(move || {
                let res = sync_with_github(
                    &req.vault_dir,
                    &req.base_hashes,
                    &req.repo,
                    &req.branch,
                    &req.token,
                    req.lang,
                );
                let _ = tx.send(SyncEvent::SyncResult(res));
                ctx.request_repaint();
            });
        self.handle_spawn_result(spawn_res, |msg| SyncEvent::SyncResult(Err(msg)));
    }

    pub fn poll(&mut self) -> Vec<SyncEvent> {
        let mut events = Vec::new();
        while let Ok(ev) = self.rx.try_recv() {
            self.busy = false;
            events.push(ev);
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn poll_until_event(worker: &mut SyncWorker) -> Vec<SyncEvent> {
        for _ in 0..200 {
            let events = worker.poll();
            if !events.is_empty() {
                return events;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("timed out waiting for SyncWorker event");
    }

    #[test]
    fn new_worker_starts_idle_with_empty_poll() {
        let mut worker = SyncWorker::new();
        assert!(!worker.is_busy());
        assert!(worker.poll().is_empty());
    }

    #[test]
    fn start_test_lifecycle_sets_busy_and_delivers_event() {
        let mut worker = SyncWorker::new();
        worker.start_test(
            "owner/repo".into(),
            Zeroizing::new(String::new()),
            Lang::En,
            egui::Context::default(),
        );
        assert!(worker.is_busy());

        let events = poll_until_event(&mut worker);
        assert_eq!(events.len(), 1);
        match &events[0] {
            SyncEvent::TestResult(Err(msg)) => {
                assert!(msg.contains("Token"), "unexpected message: {msg}");
            }
            other => panic!("expected TestResult(Err), got {other:?}"),
        }
        assert!(!worker.is_busy());
        assert!(worker.poll().is_empty());
    }

    #[test]
    fn start_sync_lifecycle_sets_busy_and_delivers_event() {
        let mut worker = SyncWorker::new();
        worker.start_sync(
            SyncRequest {
                vault_dir: PathBuf::from("nonexistent-vault"),
                base_hashes: HashMap::new(),
                repo: "owner/repo".into(),
                branch: "main".into(),
                token: Zeroizing::new(String::new()),
                lang: Lang::Ru,
            },
            egui::Context::default(),
        );
        assert!(worker.is_busy());

        let events = poll_until_event(&mut worker);
        assert_eq!(events.len(), 1);
        assert!(matches!(&events[0], SyncEvent::SyncResult(Err(_))));
        assert!(!worker.is_busy());
        assert!(worker.poll().is_empty());
    }

    #[test]
    fn start_calls_are_ignored_while_busy() {
        let mut worker = SyncWorker::new();
        worker.busy = true;

        worker.start_test(
            "owner/repo".into(),
            Zeroizing::new(String::new()),
            Lang::En,
            egui::Context::default(),
        );
        worker.start_sync(
            SyncRequest {
                vault_dir: PathBuf::from("nonexistent-vault"),
                base_hashes: HashMap::new(),
                repo: "owner/repo".into(),
                branch: "main".into(),
                token: Zeroizing::new(String::new()),
                lang: Lang::En,
            },
            egui::Context::default(),
        );

        assert!(worker.is_busy());
        assert!(worker.poll().is_empty());
    }

    #[test]
    fn handle_spawn_result_err_keeps_idle_and_queues_error_event() {
        let mut worker = SyncWorker::new();

        worker.handle_spawn_result::<()>(Err(std::io::Error::other("os limit")), |msg| {
            SyncEvent::TestResult(Err(msg))
        });
        assert!(!worker.is_busy());
        let evs = worker.poll();
        assert_eq!(evs.len(), 1);
        match &evs[0] {
            SyncEvent::TestResult(Err(msg)) => assert!(msg.contains("spawn thread: os limit")),
            other => panic!("expected TestResult(Err), got {other:?}"),
        }

        worker.handle_spawn_result::<()>(Err(std::io::Error::other("oom")), |msg| {
            SyncEvent::SyncResult(Err(msg))
        });
        assert!(!worker.is_busy());
        let evs = worker.poll();
        assert_eq!(evs.len(), 1);
        match &evs[0] {
            SyncEvent::SyncResult(Err(msg)) => assert!(msg.contains("spawn thread: oom")),
            other => panic!("expected SyncResult(Err), got {other:?}"),
        }

        worker.handle_spawn_result(Ok(()), |msg| SyncEvent::TestResult(Err(msg)));
        assert!(worker.is_busy());
    }

    #[test]
    fn poll_drains_multiple_events_in_order_and_clears_busy() {
        let mut worker = SyncWorker::new();
        worker.busy = true;
        worker
            .tx
            .send(SyncEvent::TestResult(Err("first".into())))
            .unwrap();
        worker
            .tx
            .send(SyncEvent::SyncResult(Err("second".into())))
            .unwrap();

        let events = worker.poll();
        assert!(!worker.is_busy());
        assert_eq!(events.len(), 2);
        assert!(matches!(&events[0], SyncEvent::TestResult(Err(m)) if m == "first"));
        assert!(matches!(&events[1], SyncEvent::SyncResult(Err(m)) if m == "second"));
        assert!(worker.poll().is_empty());
    }
}
