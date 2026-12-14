use super::super::storage::index::{prepare_disk_sync_batch, IndexFingerprints, PreparedDiskSync};
use eframe::egui;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc, Arc,
    },
    thread,
};

pub(crate) struct IndexRefreshJob {
    pub(crate) job_id: u64,
    pub(crate) vault_epoch: u64,
    pub(crate) base_mutation_seq: u64,
    pub(crate) vault_dir: PathBuf,
    pub(crate) existing: IndexFingerprints,
    pub(crate) hinted_paths: Vec<String>,
    pub(crate) force_full_hash_check: bool,
    pub(crate) reload_active_docs: bool,
    pub(crate) from_github_sync: bool,
}

pub(crate) struct IndexRefreshResult {
    pub(crate) job_id: u64,
    pub(crate) vault_epoch: u64,
    pub(crate) base_mutation_seq: u64,
    pub(crate) hinted_paths: Vec<String>,
    pub(crate) force_full_hash_check: bool,
    pub(crate) reload_active_docs: bool,
    pub(crate) from_github_sync: bool,
    pub(crate) result: Result<PreparedDiskSync, String>,
}

pub(crate) struct IndexRefreshWorker {
    tx: Option<mpsc::Sender<IndexRefreshJob>>,
    rx: mpsc::Receiver<IndexRefreshResult>,
    next_job_id: u64,
    latest_job_id: Arc<AtomicU64>,
    active_epoch: Arc<AtomicU64>,
}

impl IndexRefreshWorker {
    pub(crate) fn new(ctx: egui::Context) -> Self {
        let (tx, jrx) = mpsc::channel::<IndexRefreshJob>();
        let (rtx, rx) = mpsc::channel::<IndexRefreshResult>();
        let latest = Arc::new(AtomicU64::new(0));
        let epoch = Arc::new(AtomicU64::new(0));
        let latest_bg = Arc::clone(&latest);
        let epoch_bg = Arc::clone(&epoch);
        let spawned = thread::Builder::new()
            .name("krono-index-refresh".into())
            .spawn(move || {
                while let Ok(mut job) = jrx.recv() {
                    for next in jrx.try_iter() {
                        if next.vault_epoch == job.vault_epoch {
                            job.hinted_paths.extend(next.hinted_paths);
                            job.force_full_hash_check |= next.force_full_hash_check;
                            job.reload_active_docs |= next.reload_active_docs;
                            job.from_github_sync |= next.from_github_sync;
                            job.base_mutation_seq = next.base_mutation_seq;
                            job.existing = next.existing;
                            job.job_id = next.job_id;
                        } else if next.vault_epoch > job.vault_epoch {
                            job = next;
                        }
                    }
                    if job.vault_epoch < epoch_bg.load(Ordering::SeqCst)
                        || job.job_id < latest_bg.load(Ordering::SeqCst)
                    {
                        continue;
                    }
                    let result = prepare_disk_sync_batch(
                        &job.vault_dir,
                        &job.existing,
                        &job.hinted_paths,
                        job.force_full_hash_check,
                    );
                    if job.vault_epoch < epoch_bg.load(Ordering::SeqCst)
                        || job.job_id < latest_bg.load(Ordering::SeqCst)
                    {
                        continue;
                    }
                    let _ = rtx.send(IndexRefreshResult {
                        job_id: job.job_id,
                        vault_epoch: job.vault_epoch,
                        base_mutation_seq: job.base_mutation_seq,
                        hinted_paths: job.hinted_paths,
                        force_full_hash_check: job.force_full_hash_check,
                        reload_active_docs: job.reload_active_docs,
                        from_github_sync: job.from_github_sync,
                        result,
                    });
                    ctx.request_repaint();
                }
            })
            .is_ok();
        Self {
            tx: spawned.then_some(tx),
            rx,
            next_job_id: 0,
            latest_job_id: latest,
            active_epoch: epoch,
        }
    }

    pub(crate) fn schedule(&mut self, mut job: IndexRefreshJob) {
        self.next_job_id += 1;
        job.job_id = self.next_job_id;
        self.active_epoch.store(job.vault_epoch, Ordering::SeqCst);
        self.latest_job_id.store(job.job_id, Ordering::SeqCst);
        if let Some(ref tx) = self.tx {
            let _ = tx.send(job);
        }
    }

    pub(crate) fn poll(&mut self) -> Vec<IndexRefreshResult> {
        let min_epoch = self.active_epoch.load(Ordering::SeqCst);
        let min_job_id = self.latest_job_id.load(Ordering::SeqCst);
        self.rx
            .try_iter()
            .filter(|res| res.vault_epoch >= min_epoch && res.job_id >= min_job_id)
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn worker_prepares_disk_sync_batch_and_drops_stale_epochs_and_job_ids() {
        let dir = std::env::temp_dir().join(format!("krono_idx_refresh_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("hello.md"), "---\ntitle: Hello\n---\n\nBody\n").unwrap();

        let mut worker = IndexRefreshWorker::new(egui::Context::default());
        worker.schedule(IndexRefreshJob {
            job_id: 0,
            vault_epoch: 1,
            base_mutation_seq: 1,
            vault_dir: dir.clone(),
            existing: IndexFingerprints::default(),
            hinted_paths: vec![],
            force_full_hash_check: false,
            reload_active_docs: true,
            from_github_sync: false,
        });
        worker.schedule(IndexRefreshJob {
            job_id: 0,
            vault_epoch: 2,
            base_mutation_seq: 7,
            vault_dir: dir.clone(),
            existing: IndexFingerprints::default(),
            hinted_paths: vec!["hello.md".into()],
            force_full_hash_check: true,
            reload_active_docs: true,
            from_github_sync: false,
        });

        let deadline = Instant::now() + Duration::from_secs(5);
        let mut results = Vec::new();
        while Instant::now() < deadline && results.is_empty() {
            results.extend(worker.poll());
            if results.is_empty() {
                thread::sleep(Duration::from_millis(15));
            }
        }
        assert_eq!(results.len(), 1, "expected only latest job result");
        let res = results.pop().unwrap();
        assert_eq!(res.vault_epoch, 2);
        assert_eq!(res.base_mutation_seq, 7);
        assert_eq!(res.hinted_paths, vec!["hello.md"]);
        assert!(res.force_full_hash_check);
        let batch = res.result.unwrap();
        assert_eq!(batch.notes_to_upsert.len(), 1);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
