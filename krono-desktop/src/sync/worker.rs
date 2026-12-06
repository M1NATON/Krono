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
        match std::thread::Builder::new()
            .name("krono-github-test".into())
            .spawn(move || {
                let res = test_connection(&repo, &token, lang);
                let _ = tx.send(SyncEvent::TestResult(res));
                ctx.request_repaint();
            }) {
            Ok(_) => self.busy = true,
            Err(e) => {
                let _ = self
                    .tx
                    .send(SyncEvent::TestResult(Err(format!("spawn thread: {e}"))));
            }
        }
    }

    pub fn start_sync(&mut self, req: SyncRequest, ctx: egui::Context) {
        if self.busy {
            return;
        }
        let tx = self.tx.clone();
        match std::thread::Builder::new()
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
            }) {
            Ok(_) => self.busy = true,
            Err(e) => {
                let _ = self
                    .tx
                    .send(SyncEvent::SyncResult(Err(format!("spawn thread: {e}"))));
            }
        }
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
