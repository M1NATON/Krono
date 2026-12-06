use crate::config::normalize_github_repo;
use crate::i18n::Lang;
use crate::storage::vault::{delete_note, list_vault_files, write_note_bytes_atomic};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use krono_core::{
    hash::{git_blob_sha1, normalize_lf_bytes},
    path::{conflict_path, encode_url_path, is_syncable, validate_vault_path, VaultFileKind},
    sync_plan::{optimize_plan_transfers, plan_sync, SyncOp},
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeSet, HashMap, HashSet, VecDeque},
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const BLOB_CONCURRENCY: usize = 4;

#[derive(Clone, Debug)]
pub struct RepoInfo {
    pub full_name: String,
    pub private: bool,
    pub default_branch: String,
}

#[derive(Clone, Debug)]
pub struct SyncSummary {
    pub new_base_hashes: HashMap<String, String>,
    pub pushed: usize,
    pub pulled: usize,
    pub deleted_local: usize,
    pub deleted_remote: usize,
    pub conflicts: Vec<String>,
    pub head_sha: String,
}

#[derive(Deserialize)]
struct GhRepoResp {
    full_name: String,
    private: bool,
    default_branch: String,
    permissions: Option<GhPermissions>,
}

#[derive(Deserialize)]
struct GhPermissions {
    push: bool,
}

#[derive(Deserialize)]
struct GhRefResp {
    object: GhObject,
}

#[derive(Deserialize)]
struct GhObject {
    sha: String,
}

#[derive(Deserialize)]
struct GhCommitResp {
    tree: GhObject,
}

#[derive(Deserialize)]
struct GhTreeResp {
    tree: Vec<GhTreeEntry>,
    #[serde(default)]
    truncated: bool,
}

#[derive(Deserialize)]
struct GhTreeEntry {
    path: String,
    #[serde(rename = "type")]
    entry_type: String,
    sha: String,
}

#[derive(Deserialize)]
struct GhBlobResp {
    content: String,
    encoding: String,
}

#[derive(Serialize)]
struct GhCreateBlobReq<'a> {
    content: &'a str,
    encoding: &'a str,
}

#[derive(Deserialize)]
struct GhShaResp {
    sha: String,
}

#[derive(Serialize)]
struct GhCreateTreeReq<'a> {
    base_tree: &'a str,
    tree: Vec<GhTreeUpdateEntry<'a>>,
}

#[derive(Serialize)]
struct GhTreeUpdateEntry<'a> {
    path: &'a str,
    mode: &'a str,
    #[serde(rename = "type")]
    entry_type: &'a str,
    sha: Option<&'a str>,
}

#[derive(Serialize)]
struct GhCreateCommitReq<'a> {
    message: &'a str,
    tree: &'a str,
    parents: Vec<&'a str>,
}

#[derive(Serialize)]
struct GhUpdateRefReq<'a> {
    sha: &'a str,
    force: bool,
}

#[derive(Serialize)]
struct GhPutContentsReq<'a> {
    message: &'a str,
    content: &'a str,
    branch: &'a str,
}

#[derive(Deserialize)]
struct GhPutContentsResp {
    commit: GhObject,
}

#[derive(Deserialize)]
struct GhErrBody {
    message: Option<String>,
}

enum PendingDiskOp {
    Write {
        rel_path: String,
        blob: StagedBlob,
        /// `None` means: compute the Git blob SHA of the bytes actually written.
        committed_sha: Option<String>,
        check_local_race: bool,
    },
    SoftDelete {
        rel_path: String,
    },
}

enum PushPayload {
    /// Re-read from the vault immediately before upload; a SHA mismatch aborts the sync.
    Local {
        expected_sha: String,
        is_binary: bool,
    },
    /// Immutable bytes already staged on disk (conflict backup or redirected pull).
    Staged(StagedBlob),
}

struct PushItem {
    rel_path: String,
    payload: PushPayload,
}

/// Immutable blob snapshot staged on disk inside `.krono/sync_staging/`.
#[derive(Clone, Debug)]
struct StagedBlob {
    path: PathBuf,
    is_binary: bool,
}

impl StagedBlob {
    fn read(&self) -> Result<Vec<u8>, String> {
        let raw = fs::read(&self.path)
            .map_err(|e| format!("read staged blob '{}': {e}", self.path.display()))?;
        Ok(normalize_blob(raw, self.is_binary))
    }
}

/// RAII staging directory: removed on drop whether the sync succeeded, failed or bailed out early.
struct SyncStaging {
    dir: PathBuf,
}

impl SyncStaging {
    fn create(vault_dir: &Path) -> Result<Self, String> {
        let root = vault_dir.join(".krono").join("sync_staging");
        fs::create_dir_all(&root).map_err(|e| format!("create sync staging root: {e}"))?;
        // Best-effort cleanup of directories orphaned by a crash/SIGKILL (Drop never ran),
        // without deleting active staging directories of other running processes.
        let own_prefix = format!("{}_", std::process::id());
        let stale_cutoff = SystemTime::now()
            .checked_sub(std::time::Duration::from_secs(3600))
            .unwrap_or(UNIX_EPOCH);
        if let Ok(entries) = fs::read_dir(&root) {
            for entry in entries.flatten() {
                let path = entry.path();
                if !path.is_dir() {
                    continue;
                }
                let is_own = entry
                    .file_name()
                    .to_str()
                    .is_some_and(|n| n.starts_with(&own_prefix));
                let is_stale = entry
                    .metadata()
                    .and_then(|m| m.modified())
                    .is_ok_and(|mtime| mtime < stale_cutoff);
                if is_own || is_stale {
                    let _ = fs::remove_dir_all(path);
                }
            }
        }
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = root.join(format!("{}_{}", std::process::id(), nanos));
        fs::create_dir_all(&dir).map_err(|e| format!("create sync staging dir: {e}"))?;
        Ok(Self { dir })
    }

    fn blob_path(&self, sha: &str) -> PathBuf {
        self.dir.join(format!("{sha}.blob"))
    }

    fn stage_bytes(&self, name: String, bytes: &[u8]) -> Result<PathBuf, String> {
        let path = self.dir.join(name);
        fs::write(&path, bytes).map_err(|e| format!("stage blob '{}': {e}", path.display()))?;
        Ok(path)
    }
}

impl Drop for SyncStaging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// LF normalizes text kinds and keeps asset bytes untouched, matching the scan/pull contract.
fn normalize_blob(raw: Vec<u8>, is_binary: bool) -> Vec<u8> {
    if is_binary {
        raw
    } else {
        normalize_lf_bytes(&raw)
    }
}

fn local_changed_error(rel_path: &str, lang: Lang) -> String {
    match lang {
        Lang::Ru => format!(
            "Файл '{rel_path}' изменился на диске во время синхронизации. Синхронизация отменена, повторите её."
        ),
        Lang::En => {
            format!("'{rel_path}' changed on disk during sync. Sync was cancelled; please retry.")
        }
    }
}

/// Reads a local file right before upload and re-checks it against the SHA captured by the scan.
fn read_local_blob_for_push(
    vault_dir: &Path,
    rel_path: &str,
    is_binary: bool,
    expected_sha: &str,
    lang: Lang,
) -> Result<Vec<u8>, String> {
    let full = crate::storage::vault::full_vault_path(vault_dir, rel_path)?;
    let raw = match fs::read(&full) {
        Ok(raw) => raw,
        Err(e) => return Err(format!("{} ({e})", local_changed_error(rel_path, lang))),
    };
    let bytes = normalize_blob(raw, is_binary);
    if git_blob_sha1(&bytes) != expected_sha {
        return Err(local_changed_error(rel_path, lang));
    }
    Ok(bytes)
}

/// Copies the current local file into staging, returning the snapshot and its Git blob SHA.
fn stage_local_file(
    vault_dir: &Path,
    staging: &SyncStaging,
    rel_path: &str,
) -> Result<(StagedBlob, String), String> {
    let is_binary = VaultFileKind::from_path(rel_path).is_some_and(VaultFileKind::is_binary);
    let full = crate::storage::vault::full_vault_path(vault_dir, rel_path)?;
    let raw = fs::read(&full).map_err(|e| format!("read '{rel_path}': {e}"))?;
    let bytes = normalize_blob(raw, is_binary);
    let sha = git_blob_sha1(&bytes);
    let path = staging.stage_bytes(format!("local-{sha}.blob"), &bytes)?;
    Ok((StagedBlob { path, is_binary }, sha))
}

pub(crate) fn sync_checkpoint_path(vault_dir: &Path) -> PathBuf {
    vault_dir.join(".krono").join("sync_checkpoint.json")
}

pub(crate) fn write_sync_checkpoint(
    vault_dir: &Path,
    base: &HashMap<String, String>,
) -> Result<(), String> {
    let cp_path = sync_checkpoint_path(vault_dir);
    let bytes = serde_json::to_vec(base).map_err(|e| format!("serialize sync checkpoint: {e}"))?;
    crate::config::write_file_atomic(&cp_path, &bytes)
}

pub(crate) fn load_sync_checkpoint(vault_dir: &Path) -> Option<HashMap<String, String>> {
    let cp_path = sync_checkpoint_path(vault_dir);
    let raw = fs::read_to_string(cp_path).ok()?;
    serde_json::from_str(&raw).ok()
}

pub(crate) fn clear_sync_checkpoint(vault_dir: &Path) {
    let _ = fs::remove_file(sync_checkpoint_path(vault_dir));
}

pub(crate) fn reconcile_sync_checkpoint(
    vault_dir: &Path,
    index: &mut crate::storage::index::VaultIndex,
) -> HashMap<String, String> {
    if let Some(cp) = load_sync_checkpoint(vault_dir) {
        if index.save_sync_state(&cp).is_ok() {
            clear_sync_checkpoint(vault_dir);
        }
        return cp;
    }
    index.load_sync_state().unwrap_or_default()
}

fn current_disk_blob_sha(vault_dir: &Path, rel_path: &str) -> Option<String> {
    let full = crate::storage::vault::full_vault_path(vault_dir, rel_path).ok()?;
    let raw = fs::read(&full).ok()?;
    let is_bin = VaultFileKind::from_path(rel_path).is_some_and(VaultFileKind::is_binary);
    let bytes = if is_bin {
        raw
    } else {
        normalize_lf_bytes(&raw)
    };
    Some(git_blob_sha1(&bytes))
}

fn apply_pending_disk_ops_with_checkpoint(
    vault_dir: &Path,
    pending_disk: Vec<PendingDiskOp>,
    committed_base: &mut HashMap<String, String>,
    snapshot_local_hashes: &HashMap<String, String>,
    conflict_ts: &str,
    conflicts: &mut Vec<String>,
    has_remote_commit: bool,
) -> Result<(), String> {
    let did_disk_ops = !pending_disk.is_empty();
    if has_remote_commit {
        write_sync_checkpoint(vault_dir, committed_base)?;
    }
    for op in pending_disk {
        match op {
            PendingDiskOp::Write {
                rel_path,
                blob,
                committed_sha,
                check_local_race,
            } => {
                let bytes = match blob.read() {
                    Ok(bytes) => bytes,
                    Err(e) => {
                        let _ = write_sync_checkpoint(vault_dir, committed_base);
                        return Err(e);
                    }
                };
                if check_local_race {
                    let expected = snapshot_local_hashes.get(&rel_path).cloned();
                    let current = current_disk_blob_sha(vault_dir, &rel_path);
                    if current != expected {
                        let copy = conflict_path(&rel_path, conflict_ts);
                        if let Err(e) = write_note_bytes_atomic(vault_dir, &copy, &bytes) {
                            let _ = write_sync_checkpoint(vault_dir, committed_base);
                            return Err(e);
                        }
                        conflicts.push(copy);
                        continue;
                    }
                }
                if let Err(e) = write_note_bytes_atomic(vault_dir, &rel_path, &bytes) {
                    let _ = write_sync_checkpoint(vault_dir, committed_base);
                    return Err(e);
                }
                let committed_sha = committed_sha.unwrap_or_else(|| git_blob_sha1(&bytes));
                committed_base.insert(rel_path, committed_sha);
            }
            PendingDiskOp::SoftDelete { rel_path } => {
                let expected = snapshot_local_hashes.get(&rel_path).cloned();
                let current = current_disk_blob_sha(vault_dir, &rel_path);
                if current.is_some() && current != expected {
                    conflicts.push(rel_path);
                    continue;
                }
                if let Err(e) = delete_note(vault_dir, &rel_path) {
                    let _ = write_sync_checkpoint(vault_dir, committed_base);
                    return Err(e);
                }
                committed_base.remove(&rel_path);
            }
        }
    }
    if has_remote_commit || did_disk_ops {
        let _ = write_sync_checkpoint(vault_dir, committed_base);
    }
    Ok(())
}

pub(crate) fn build_agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(12))
        .timeout(Duration::from_secs(35))
        .build()
}

pub(crate) fn apply_headers(req: ureq::Request, token: &str) -> ureq::Request {
    let auth = zeroize::Zeroizing::new(format!("Bearer {}", token.trim()));
    req.set("Authorization", &auth)
        .set("Accept", "application/vnd.github+json")
        .set("X-GitHub-Api-Version", "2022-11-28")
        .set(
            "User-Agent",
            concat!("Krono-Desktop/", env!("KRONO_APP_VERSION")),
        )
}

pub(crate) fn format_ureq_err(err: ureq::Error, lang: Lang) -> String {
    match err {
        ureq::Error::Status(code, resp) => {
            let body = resp.into_string().unwrap_or_default();
            let gh_msg = serde_json::from_str::<GhErrBody>(&body)
                .ok()
                .and_then(|b| b.message)
                .unwrap_or(body);
            match code {
                401 => match lang {
                    Lang::Ru => "Ошибка 401: неверный или истёкший GitHub Token.".into(),
                    Lang::En => "HTTP 401: Invalid or expired GitHub token.".into(),
                },
                403 => match lang {
                    Lang::Ru => format!("Ошибка 403: нет прав доступа (проверьте Contents: Read and write). {gh_msg}"),
                    Lang::En => format!("HTTP 403: Access denied (verify Contents: Read and write). {gh_msg}"),
                },
                404 => match lang {
                    Lang::Ru => format!("Ошибка 404: репозиторий или ветка не найдены (либо нет доступа у токена). {gh_msg}"),
                    Lang::En => format!("HTTP 404: Repository or branch not found (or token lacks access). {gh_msg}"),
                },
                429 => match lang {
                    Lang::Ru => "Ошибка 429: превышен лимит запросов GitHub API. Попробуйте позже.".into(),
                    Lang::En => "HTTP 429: GitHub API rate limit exceeded. Try again later.".into(),
                },
                _ => format!("GitHub HTTP {code}: {gh_msg}"),
            }
        }
        ureq::Error::Transport(t) => match lang {
            Lang::Ru => format!("Сетевая ошибка: {t}"),
            Lang::En => format!("Network error: {t}"),
        },
    }
}

pub(crate) fn parse_owner_repo(repo_input: &str, lang: Lang) -> Result<(String, String), String> {
    normalize_github_repo(repo_input).ok_or_else(|| match lang {
        Lang::Ru => "Укажите репозиторий в формате owner/repo или ссылку GitHub.".into(),
        Lang::En => "Specify repository as owner/repo or a GitHub URL.".into(),
    })
}

pub fn test_connection(repo_input: &str, token: &str, lang: Lang) -> Result<RepoInfo, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err(match lang {
            Lang::Ru => "Укажите GitHub Personal Access Token.".into(),
            Lang::En => "Please provide a GitHub Personal Access Token.".into(),
        });
    }
    let (owner, repo) = parse_owner_repo(repo_input, lang)?;
    let agent = build_agent();
    let url = format!("https://api.github.com/repos/{owner}/{repo}");

    let resp = apply_headers(agent.get(&url), token)
        .call()
        .map_err(|e| format_ureq_err(e, lang))?;

    let info: GhRepoResp = resp.into_json().map_err(|e| e.to_string())?;
    let can_push = info.permissions.map(|p| p.push).unwrap_or(true);
    if !can_push {
        return Err(match lang {
            Lang::Ru => "У токена нет прав на запись (push) в этот репозиторий.".into(),
            Lang::En => "This token does not have push permission to the repository.".into(),
        });
    }

    Ok(RepoInfo {
        full_name: info.full_name,
        private: info.private,
        default_branch: info.default_branch,
    })
}

/// Detects remote pull paths that would collide with an active local/remote file differing only by case.
/// Returns a map from original remote `path` -> safe `conflict_path` fallback for colliding pulls.
pub(crate) fn compute_case_collision_redirects(
    surviving_local_paths: &[String],
    ops: &[SyncOp],
    conflict_ts: &str,
) -> HashMap<String, String> {
    let mut seen_lower: HashMap<String, String> = HashMap::new();
    for p in surviving_local_paths {
        seen_lower
            .entry(p.to_lowercase())
            .or_insert_with(|| p.clone());
    }

    let mut redirects = HashMap::new();
    for op in ops {
        if let SyncOp::Pull { path, .. } = op {
            let key = path.to_lowercase();
            if let Some(existing) = seen_lower.get(&key) {
                if existing != path {
                    redirects.insert(path.clone(), conflict_path(path, conflict_ts));
                }
            } else {
                seen_lower.insert(key, path.clone());
            }
        }
    }
    redirects
}

pub fn sync_with_github(
    vault_dir: &Path,
    base_hashes: &HashMap<String, String>,
    repo_input: &str,
    branch: &str,
    token: &str,
    lang: Lang,
) -> Result<SyncSummary, String> {
    let token = token.trim();
    if token.is_empty() {
        return Err(match lang {
            Lang::Ru => "Не задан GitHub Token в настройках.".into(),
            Lang::En => "GitHub token is not configured in settings.".into(),
        });
    }
    let branch = branch.trim();
    if branch.is_empty() {
        return Err(match lang {
            Lang::Ru => "Не задана ветка GitHub.".into(),
            Lang::En => "GitHub branch cannot be empty.".into(),
        });
    }

    let (owner, repo) = parse_owner_repo(repo_input, lang)?;
    let agent = build_agent();
    let api_base = format!("https://api.github.com/repos/{owner}/{repo}");

    // 1. Collect local vault file hashes (normalized LF for text; raw bytes for binary assets).
    // Each file is read, hashed and released one at a time so the whole vault never sits in RAM.
    let mut local_hashes = collect_local_hashes_from(&list_vault_files(vault_dir))?;

    let encoded_branch = encode_url_path(branch);
    let conflict_ts = chrono::Utc::now().format("%Y%m%d-%H%M%S").to_string();

    for attempt in 0..2 {
        // 2. Fetch or bootstrap branch reference
        let ref_url = format!("{api_base}/git/ref/heads/{encoded_branch}");
        let head_commit_sha = match apply_headers(agent.get(&ref_url), token).call() {
            Ok(resp) => {
                let parsed: GhRefResp = resp.into_json().map_err(|e| e.to_string())?;
                parsed.object.sha
            }
            Err(ureq::Error::Status(404 | 409, _)) => {
                let _repo_check: GhRepoResp = apply_headers(agent.get(&api_base), token)
                    .call()
                    .map_err(|e| format_ureq_err(e, lang))?
                    .into_json()
                    .map_err(|e| e.to_string())?;

                let (boot_path, boot_bytes) = match local_hashes.keys().next().cloned() {
                    Some(path) => {
                        let full = crate::storage::vault::full_vault_path(vault_dir, &path)?;
                        let raw = fs::read(&full)
                            .map_err(|e| format!("read '{path}' for bootstrap: {e}"))?;
                        let is_binary =
                            VaultFileKind::from_path(&path).is_some_and(VaultFileKind::is_binary);
                        let bytes = normalize_blob(raw, is_binary);
                        local_hashes.insert(path.clone(), git_blob_sha1(&bytes));
                        (path, bytes)
                    }
                    None => {
                        let starter =
                            b"---\ntitle: Welcome\nstatus: Todo\ntags: krono\n---\n\n# Krono Vault\n"
                                .to_vec();
                        let _ = write_note_bytes_atomic(vault_dir, "welcome.md", &starter);
                        local_hashes.insert("welcome.md".into(), git_blob_sha1(&starter));
                        ("welcome.md".to_string(), starter)
                    }
                };

                let encoded_boot = encode_url_path(&boot_path);
                let put_url = format!("{api_base}/contents/{encoded_boot}");
                let b64 = BASE64.encode(&boot_bytes);
                let put_resp: GhPutContentsResp = apply_headers(agent.put(&put_url), token)
                    .send_json(GhPutContentsReq {
                        message: "Initialize Krono vault",
                        content: &b64,
                        branch,
                    })
                    .map_err(|e| format_ureq_err(e, lang))?
                    .into_json()
                    .map_err(|e| e.to_string())?;
                put_resp.commit.sha
            }
            Err(e) => return Err(format_ureq_err(e, lang)),
        };

        // 3. Read head commit -> tree SHA -> recursive tree
        let commit_url = format!("{api_base}/git/commits/{head_commit_sha}");
        let commit_resp: GhCommitResp = apply_headers(agent.get(&commit_url), token)
            .call()
            .map_err(|e| format_ureq_err(e, lang))?
            .into_json()
            .map_err(|e| e.to_string())?;
        let base_tree_sha = commit_resp.tree.sha;

        let tree_url = format!("{api_base}/git/trees/{base_tree_sha}?recursive=1");
        let remote_hashes =
            fetch_remote_tree(&agent, &api_base, &base_tree_sha, &tree_url, token, lang)?;

        // 4. Plan 3-way merge
        let plan = plan_sync(base_hashes, &local_hashes, &remote_hashes);
        let transfer_opt = optimize_plan_transfers(&plan, &local_hashes, &remote_hashes);
        let mut committed_base = plan.unchanged.clone();

        // Guard against case-insensitive collisions on Windows / macOS
        let case_redirects = if cfg!(any(target_os = "windows", target_os = "macos")) {
            let deleted_set: HashSet<&str> = plan
                .ops
                .iter()
                .filter_map(|op| match op {
                    SyncOp::DeleteLocal(p) => Some(p.as_str()),
                    _ => None,
                })
                .collect();
            let surviving: Vec<String> = local_hashes
                .keys()
                .filter(|p| !deleted_set.contains(p.as_str()))
                .cloned()
                .collect();
            compute_case_collision_redirects(&surviving, &plan.ops, &conflict_ts)
        } else {
            HashMap::new()
        };

        // 5. Download remote blobs to the staging directory (reusing local renames where SHA matches)
        let staging = SyncStaging::create(vault_dir)?;
        let mut local_staged_by_sha: HashMap<String, PathBuf> = HashMap::new();
        for op in &plan.ops {
            if let SyncOp::Pull { path, remote_sha } = op {
                if local_staged_by_sha.contains_key(remote_sha) {
                    continue;
                }
                if let Some(src_path) = transfer_opt.local_copy_pulls.get(path) {
                    if let Ok((staged, actual_sha)) =
                        stage_local_file(vault_dir, &staging, src_path)
                    {
                        if actual_sha == *remote_sha {
                            local_staged_by_sha.insert(remote_sha.clone(), staged.path);
                        }
                    }
                }
            }
        }

        let mut needed_shas = BTreeSet::new();
        for op in &plan.ops {
            if let SyncOp::Pull { remote_sha, .. } | SyncOp::Conflict { remote_sha, .. } = op {
                if !local_staged_by_sha.contains_key(remote_sha) {
                    needed_shas.insert(remote_sha.clone());
                }
            }
        }
        let mut downloaded = fetch_blobs_parallel(
            &agent,
            &api_base,
            &needed_shas.into_iter().collect::<Vec<_>>(),
            token,
            lang,
            &staging,
        )?;
        downloaded.extend(local_staged_by_sha);

        // Prepare buffered disk operations + remote push/delete queues
        let mut pulled = 0usize;
        let mut deleted_local = 0usize;
        let mut conflicts = Vec::new();
        let mut push_queue: Vec<PushItem> = Vec::new();
        let mut reused_blobs: Vec<(String, String)> = Vec::new();
        let mut delete_remote_queue: Vec<String> = Vec::new();
        let mut pending_disk: Vec<PendingDiskOp> = Vec::new();

        for op in plan.ops {
            match op {
                SyncOp::Push(path) => {
                    if let Some(expected_sha) = local_hashes.get(&path) {
                        if let Some(reused_sha) = transfer_opt.reusable_push_shas.get(&path) {
                            let disk_sha = current_disk_blob_sha(vault_dir, &path);
                            if disk_sha.as_deref() != Some(reused_sha.as_str()) {
                                return Err(local_changed_error(&path, lang));
                            }
                            reused_blobs.push((path, reused_sha.clone()));
                        } else {
                            let is_binary = VaultFileKind::from_path(&path)
                                .is_some_and(VaultFileKind::is_binary);
                            push_queue.push(PushItem {
                                rel_path: path,
                                payload: PushPayload::Local {
                                    expected_sha: expected_sha.clone(),
                                    is_binary,
                                },
                            });
                        }
                    }
                }
                SyncOp::Pull { path, remote_sha } => {
                    let staged_path = downloaded
                        .get(&remote_sha)
                        .ok_or_else(|| format!("missing downloaded blob {remote_sha}"))?;
                    let is_bin =
                        VaultFileKind::from_path(&path).is_some_and(VaultFileKind::is_binary);
                    let blob = StagedBlob {
                        path: staged_path.clone(),
                        is_binary: is_bin,
                    };
                    if let Some(safe_conflict) = case_redirects.get(&path) {
                        pending_disk.push(PendingDiskOp::Write {
                            rel_path: safe_conflict.clone(),
                            blob: blob.clone(),
                            committed_sha: None,
                            check_local_race: false,
                        });
                        push_queue.push(PushItem {
                            rel_path: safe_conflict.clone(),
                            payload: PushPayload::Staged(blob),
                        });
                        conflicts.push(safe_conflict.clone());
                    } else {
                        if let Some(prev_sha) = base_hashes.get(&path) {
                            committed_base.insert(path.clone(), prev_sha.clone());
                        }
                        pending_disk.push(PendingDiskOp::Write {
                            rel_path: path.clone(),
                            blob,
                            committed_sha: Some(remote_sha),
                            check_local_race: true,
                        });
                        pulled += 1;
                    }
                }
                SyncOp::Conflict { path, remote_sha } => {
                    let (local_blob, local_sha) = stage_local_file(vault_dir, &staging, &path)?;
                    let backup = conflict_path(&path, &conflict_ts);
                    pending_disk.push(PendingDiskOp::Write {
                        rel_path: backup.clone(),
                        blob: local_blob.clone(),
                        committed_sha: Some(local_sha),
                        check_local_race: false,
                    });
                    push_queue.push(PushItem {
                        rel_path: backup.clone(),
                        payload: PushPayload::Staged(local_blob),
                    });
                    conflicts.push(backup);
                    let staged_path = downloaded
                        .get(&remote_sha)
                        .ok_or_else(|| format!("missing downloaded blob {remote_sha}"))?;
                    let is_bin =
                        VaultFileKind::from_path(&path).is_some_and(VaultFileKind::is_binary);
                    if let Some(prev_sha) = base_hashes.get(&path) {
                        committed_base.insert(path.clone(), prev_sha.clone());
                    }
                    pending_disk.push(PendingDiskOp::Write {
                        rel_path: path.clone(),
                        blob: StagedBlob {
                            path: staged_path.clone(),
                            is_binary: is_bin,
                        },
                        committed_sha: Some(remote_sha),
                        check_local_race: true,
                    });
                    pulled += 1;
                }
                SyncOp::DeleteLocal(path) => {
                    if let Some(prev_sha) = base_hashes.get(&path) {
                        committed_base.insert(path.clone(), prev_sha.clone());
                    }
                    pending_disk.push(PendingDiskOp::SoftDelete { rel_path: path });
                    deleted_local += 1;
                }
                SyncOp::DeleteRemote(path) => {
                    delete_remote_queue.push(path);
                }
            }
        }

        // 6. Commit remote changes BEFORE mutating local disk (retrying once on 422 non-fast-forward)
        let mut pushed = 0usize;
        let deleted_remote = delete_remote_queue.len();
        let mut final_head = head_commit_sha.clone();
        let mut did_remote_commit = false;

        if !push_queue.is_empty() || !reused_blobs.is_empty() || !delete_remote_queue.is_empty() {
            let mut all_pushed_blobs =
                upload_blobs_parallel(&agent, &api_base, vault_dir, &push_queue, token, lang)?;
            all_pushed_blobs.extend(reused_blobs);
            pushed = all_pushed_blobs.len();

            let mut tree_entries: Vec<GhTreeUpdateEntry<'_>> = Vec::new();
            for (path, sha) in &all_pushed_blobs {
                tree_entries.push(GhTreeUpdateEntry {
                    path: path.as_str(),
                    mode: "100644",
                    entry_type: "blob",
                    sha: Some(sha.as_str()),
                });
            }
            for path in &delete_remote_queue {
                tree_entries.push(GhTreeUpdateEntry {
                    path: path.as_str(),
                    mode: "100644",
                    entry_type: "blob",
                    sha: None,
                });
            }

            let new_tree_url = format!("{api_base}/git/trees");
            let new_tree: GhShaResp = apply_headers(agent.post(&new_tree_url), token)
                .send_json(GhCreateTreeReq {
                    base_tree: &base_tree_sha,
                    tree: tree_entries,
                })
                .map_err(|e| format_ureq_err(e, lang))?
                .into_json()
                .map_err(|e| e.to_string())?;

            let commit_msg = format!("Krono sync (+{pushed} updated, -{deleted_remote} removed)");
            let new_commit_url = format!("{api_base}/git/commits");
            let new_commit: GhShaResp = apply_headers(agent.post(&new_commit_url), token)
                .send_json(GhCreateCommitReq {
                    message: &commit_msg,
                    tree: &new_tree.sha,
                    parents: vec![head_commit_sha.as_str()],
                })
                .map_err(|e| format_ureq_err(e, lang))?
                .into_json()
                .map_err(|e| e.to_string())?;

            let update_ref_url = format!("{api_base}/git/refs/heads/{encoded_branch}");
            match apply_headers(agent.patch(&update_ref_url), token).send_json(GhUpdateRefReq {
                sha: &new_commit.sha,
                force: false,
            }) {
                Ok(_) => {
                    final_head = new_commit.sha;
                    did_remote_commit = true;
                    let pending_write_paths: HashSet<&str> = pending_disk
                        .iter()
                        .filter_map(|op| match op {
                            PendingDiskOp::Write { rel_path, .. } => Some(rel_path.as_str()),
                            PendingDiskOp::SoftDelete { .. } => None,
                        })
                        .collect();
                    for (path, sha) in &all_pushed_blobs {
                        if !pending_write_paths.contains(path.as_str()) {
                            committed_base.insert(path.clone(), sha.clone());
                        }
                    }
                }
                Err(ureq::Error::Status(422, _)) if attempt == 0 => {
                    // Remote branch advanced concurrently; re-plan safely before touching disk
                    continue;
                }
                Err(e) => return Err(format_ureq_err(e, lang)),
            }
        }

        // 7. Apply buffered local disk writes/deletes strictly after remote commit succeeds
        apply_pending_disk_ops_with_checkpoint(
            vault_dir,
            pending_disk,
            &mut committed_base,
            &local_hashes,
            &conflict_ts,
            &mut conflicts,
            did_remote_commit,
        )?;

        return Ok(SyncSummary {
            new_base_hashes: committed_base,
            pushed,
            pulled,
            deleted_local,
            deleted_remote,
            conflicts,
            head_sha: final_head,
        });
    }

    Err(match lang {
        Lang::Ru => "Ветка на GitHub изменилась во время синхронизации. Повторите попытку.".into(),
        Lang::En => "GitHub branch moved concurrently during sync. Please retry.".into(),
    })
}

fn collect_tree_entries(
    prefix: &str,
    entries: Vec<GhTreeEntry>,
    blobs: &mut HashMap<String, String>,
    subtrees: &mut Vec<(String, String)>,
) {
    for entry in entries {
        let full_path = if prefix.is_empty() {
            entry.path
        } else {
            format!("{prefix}/{}", entry.path)
        };
        if entry.entry_type == "blob" && is_syncable(&full_path) {
            if let Ok((clean_path, _kind)) = validate_vault_path(&full_path) {
                blobs.insert(clean_path, entry.sha);
            }
        } else if entry.entry_type == "tree" {
            let name = full_path.rsplit('/').next().unwrap_or("");
            if !name.is_empty() && !name.starts_with('.') {
                subtrees.push((full_path, entry.sha));
            }
        }
    }
}

fn fetch_remote_tree(
    agent: &ureq::Agent,
    api_base: &str,
    root_tree_sha: &str,
    recursive_url: &str,
    token: &str,
    lang: Lang,
) -> Result<HashMap<String, String>, String> {
    let tree_resp: GhTreeResp = apply_headers(agent.get(recursive_url), token)
        .call()
        .map_err(|e| format_ureq_err(e, lang))?
        .into_json()
        .map_err(|e| e.to_string())?;

    let mut remote_hashes: HashMap<String, String> = HashMap::new();
    if !tree_resp.truncated {
        let mut ignored = Vec::new();
        collect_tree_entries("", tree_resp.tree, &mut remote_hashes, &mut ignored);
        return Ok(remote_hashes);
    }

    // Fallback when `?recursive=1` is truncated on large repos: BFS per directory tree.
    const MAX_TREE_DEPTH: usize = 64;
    let mut queue: VecDeque<(String, String)> = VecDeque::new();
    let mut visited: HashSet<String> = HashSet::new();
    queue.push_back((String::new(), root_tree_sha.to_string()));
    visited.insert(root_tree_sha.to_string());

    while let Some((prefix, sha)) = queue.pop_front() {
        let dir_url = format!("{api_base}/git/trees/{sha}");
        let resp: GhTreeResp = apply_headers(agent.get(&dir_url), token)
            .call()
            .map_err(|e| format_ureq_err(e, lang))?
            .into_json()
            .map_err(|e| e.to_string())?;
        if resp.truncated {
            return Err(match lang {
                Lang::Ru => {
                    "Каталог в репозитории слишком велик (GitHub API обрезал дерево файлов).".into()
                }
                Lang::En => "Repository directory tree was truncated by GitHub API.".into(),
            });
        }
        let mut subtrees = Vec::new();
        collect_tree_entries(&prefix, resp.tree, &mut remote_hashes, &mut subtrees);
        for (sub_prefix, sub_sha) in subtrees {
            if sub_prefix.matches('/').count() <= MAX_TREE_DEPTH && visited.insert(sub_sha.clone())
            {
                queue.push_back((sub_prefix, sub_sha));
            }
        }
    }

    Ok(remote_hashes)
}

fn fetch_blobs_parallel(
    agent: &ureq::Agent,
    api_base: &str,
    shas: &[String],
    token: &str,
    lang: Lang,
    staging: &SyncStaging,
) -> Result<HashMap<String, PathBuf>, String> {
    if shas.is_empty() {
        return Ok(HashMap::new());
    }
    let workers = BLOB_CONCURRENCY.min(shas.len());
    let chunk_sz = shas.len().div_ceil(workers);
    type BlobChunkResult = Result<Vec<(String, PathBuf)>, String>;
    let results: Vec<BlobChunkResult> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in shas.chunks(chunk_sz) {
            handles.push(scope.spawn(move || {
                let mut local = Vec::with_capacity(chunk.len());
                for sha in chunk {
                    let bytes = fetch_blob(agent, api_base, sha, token, lang)?;
                    let path = staging.blob_path(sha);
                    fs::write(&path, &bytes)
                        .map_err(|e| format!("stage downloaded blob {sha}: {e}"))?;
                    local.push((sha.clone(), path));
                }
                Ok::<_, String>(local)
            }));
        }
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("download worker panicked".to_string()))
            })
            .collect()
    });

    let mut out = HashMap::with_capacity(shas.len());
    for res in results {
        for (sha, path) in res? {
            out.insert(sha, path);
        }
    }
    Ok(out)
}

fn upload_blobs_parallel(
    agent: &ureq::Agent,
    api_base: &str,
    vault_dir: &Path,
    items: &[PushItem],
    token: &str,
    lang: Lang,
) -> Result<Vec<(String, String)>, String> {
    if items.is_empty() {
        return Ok(Vec::new());
    }

    // Deduplicate identical local blobs so duplicate files only upload once.
    let mut unique_items: Vec<&PushItem> = Vec::with_capacity(items.len());
    let mut dup_by_sha: HashMap<&str, Vec<&str>> = HashMap::new();
    let mut seen_local_sha: HashMap<&str, &str> = HashMap::new();
    for item in items {
        match &item.payload {
            PushPayload::Local { expected_sha, .. } => {
                if let Some(&primary_path) = seen_local_sha.get(expected_sha.as_str()) {
                    dup_by_sha
                        .entry(primary_path)
                        .or_default()
                        .push(item.rel_path.as_str());
                } else {
                    seen_local_sha.insert(expected_sha.as_str(), item.rel_path.as_str());
                    unique_items.push(item);
                }
            }
            PushPayload::Staged(_) => unique_items.push(item),
        }
    }

    let workers = BLOB_CONCURRENCY.min(unique_items.len());
    let chunk_sz = unique_items.len().div_ceil(workers);
    let results: Vec<Result<Vec<(String, String)>, String>> = std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for chunk in unique_items.chunks(chunk_sz) {
            handles.push(scope.spawn(move || {
                let blob_url = format!("{api_base}/git/blobs");
                let mut local = Vec::with_capacity(chunk.len());
                for item in chunk {
                    let bytes = match &item.payload {
                        PushPayload::Local {
                            expected_sha,
                            is_binary,
                        } => read_local_blob_for_push(
                            vault_dir,
                            &item.rel_path,
                            *is_binary,
                            expected_sha,
                            lang,
                        )?,
                        PushPayload::Staged(blob) => blob.read()?,
                    };
                    let b64 = BASE64.encode(&bytes);
                    let blob_resp: GhShaResp = apply_headers(agent.post(&blob_url), token)
                        .send_json(GhCreateBlobReq {
                            content: &b64,
                            encoding: "base64",
                        })
                        .map_err(|e| format_ureq_err(e, lang))?
                        .into_json()
                        .map_err(|e| e.to_string())?;
                    local.push((item.rel_path.clone(), blob_resp.sha));
                }
                Ok::<_, String>(local)
            }));
        }
        handles
            .into_iter()
            .map(|h| {
                h.join()
                    .unwrap_or_else(|_| Err("upload worker panicked".to_string()))
            })
            .collect()
    });

    let mut out = Vec::with_capacity(items.len());
    for res in results {
        for (path, sha) in res? {
            if let Some(dups) = dup_by_sha.get(path.as_str()) {
                for dup_path in dups {
                    out.push(((*dup_path).to_string(), sha.clone()));
                }
            }
            out.push((path, sha));
        }
    }
    Ok(out)
}

fn fetch_blob(
    agent: &ureq::Agent,
    api_base: &str,
    blob_sha: &str,
    token: &str,
    lang: Lang,
) -> Result<Vec<u8>, String> {
    let url = format!("{api_base}/git/blobs/{blob_sha}");
    let blob: GhBlobResp = apply_headers(agent.get(&url), token)
        .call()
        .map_err(|e| format_ureq_err(e, lang))?
        .into_json()
        .map_err(|e| e.to_string())?;

    if blob.encoding == "base64" {
        let compact: String = blob
            .content
            .chars()
            .filter(|c| !c.is_ascii_whitespace())
            .collect();
        BASE64
            .decode(compact.as_bytes())
            .map_err(|e| format!("base64 decode blob {blob_sha}: {e}"))
    } else {
        Ok(blob.content.into_bytes())
    }
}

fn collect_local_hashes_from(
    files: &[crate::storage::vault::DiskFileInfo],
) -> Result<HashMap<String, String>, String> {
    let mut local_hashes: HashMap<String, String> = HashMap::new();
    for info in files {
        let raw =
            fs::read(&info.full_path).map_err(|e| format!("read '{}': {e}", info.rel_path))?;
        let prepared = normalize_blob(raw, info.kind.is_binary());
        local_hashes.insert(info.rel_path.clone(), git_blob_sha1(&prepared));
    }
    Ok(local_hashes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn staged(dir: &Path, name: &str, bytes: &[u8]) -> StagedBlob {
        let path = dir.join("staging").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, bytes).unwrap();
        StagedBlob {
            path,
            is_binary: false,
        }
    }

    #[test]
    fn redirects_case_colliding_pulls() {
        let surviving = vec!["docs/Note.md".to_string()];
        let ops = vec![
            SyncOp::Pull {
                path: "docs/note.md".to_string(),
                remote_sha: "abc".to_string(),
            },
            SyncOp::Pull {
                path: "docs/other.md".to_string(),
                remote_sha: "def".to_string(),
            },
        ];
        let redirects = compute_case_collision_redirects(&surviving, &ops, "20261119-2300");
        assert_eq!(
            redirects.get("docs/note.md").map(String::as_str),
            Some("docs/note.conflict-20261119-2300.md")
        );
        assert!(!redirects.contains_key("docs/other.md"));
    }

    #[test]
    fn sync_checkpoint_recovers_after_partial_step7_without_conflicts() {
        let dir = std::env::temp_dir().join(format!("krono_sync_cp_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let pushed_bytes = b"# Pushed locally\n".to_vec();
        let pushed_sha = git_blob_sha1(&pushed_bytes);
        let mut committed_base = HashMap::new();
        committed_base.insert("pushed.md".to_string(), pushed_sha.clone());

        let pulled_bytes = b"# Pulled from remote\n".to_vec();
        let pulled_sha = git_blob_sha1(&pulled_bytes);
        let pending = vec![
            PendingDiskOp::Write {
                rel_path: "ok_pulled.md".to_string(),
                blob: staged(&dir, "pulled.md", &pulled_bytes),
                committed_sha: Some(pulled_sha.clone()),
                check_local_race: false,
            },
            PendingDiskOp::Write {
                rel_path: "../bad_path.md".to_string(),
                blob: staged(&dir, "bad_path.md", b"boom"),
                committed_sha: Some("deadbeef".to_string()),
                check_local_race: false,
            },
        ];

        let snapshot_local_hashes = HashMap::new();
        let mut conflicts = Vec::new();
        let err = apply_pending_disk_ops_with_checkpoint(
            &dir,
            pending,
            &mut committed_base,
            &snapshot_local_hashes,
            "20261203-1200",
            &mut conflicts,
            true,
        )
        .unwrap_err();
        assert!(!err.is_empty());

        let recovered =
            load_sync_checkpoint(&dir).expect("checkpoint must exist after partial step 7");
        assert_eq!(recovered.get("pushed.md"), Some(&pushed_sha));
        assert_eq!(recovered.get("ok_pulled.md"), Some(&pulled_sha));

        let mut local = HashMap::new();
        local.insert("pushed.md".to_string(), pushed_sha.clone());
        local.insert("ok_pulled.md".to_string(), pulled_sha.clone());

        let mut remote = local.clone();
        let missing_remote_sha = git_blob_sha1(b"# Remaining remote\n");
        remote.insert("remaining.md".to_string(), missing_remote_sha.clone());

        let next_plan = plan_sync(&recovered, &local, &remote);
        assert_eq!(next_plan.unchanged.get("pushed.md"), Some(&pushed_sha));
        assert!(next_plan
            .ops
            .iter()
            .all(|op| !matches!(op, SyncOp::Conflict { .. })));
        assert!(next_plan.ops.iter().any(|op| matches!(
            op,
            SyncOp::Pull { path, remote_sha } if path == "remaining.md" && remote_sha == &missing_remote_sha
        )));

        clear_sync_checkpoint(&dir);
        assert!(load_sync_checkpoint(&dir).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn user_edits_during_sync_preserve_local_and_save_conflict_copy() {
        let dir = std::env::temp_dir().join(format!("krono_sync_race_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let base_note = b"base\n";
        let base_del = b"to delete\n";
        write_note_bytes_atomic(&dir, "note.md", base_note).unwrap();
        write_note_bytes_atomic(&dir, "del.md", base_del).unwrap();

        let mut snapshot_hashes = HashMap::new();
        snapshot_hashes.insert("note.md".to_string(), git_blob_sha1(base_note));
        snapshot_hashes.insert("del.md".to_string(), git_blob_sha1(base_del));

        // User edits both files while sync is in flight
        write_note_bytes_atomic(&dir, "note.md", b"local edit during sync\n").unwrap();
        write_note_bytes_atomic(&dir, "del.md", b"kept edit\n").unwrap();

        let remote_bytes = b"remote\n".to_vec();
        let remote_sha = git_blob_sha1(&remote_bytes);
        let mut committed_base = snapshot_hashes.clone();
        let mut conflicts = Vec::new();
        let pending = vec![
            PendingDiskOp::Write {
                rel_path: "note.md".to_string(),
                blob: staged(&dir, "remote.md", &remote_bytes),
                committed_sha: Some(remote_sha.clone()),
                check_local_race: true,
            },
            PendingDiskOp::SoftDelete {
                rel_path: "del.md".to_string(),
            },
        ];

        apply_pending_disk_ops_with_checkpoint(
            &dir,
            pending,
            &mut committed_base,
            &snapshot_hashes,
            "20261203-1200",
            &mut conflicts,
            false,
        )
        .unwrap();

        assert_eq!(
            fs::read(dir.join("note.md")).unwrap(),
            b"local edit during sync\n"
        );
        assert_eq!(
            fs::read(dir.join("note.conflict-20261203-1200.md")).unwrap(),
            b"remote\n"
        );
        assert_eq!(fs::read(dir.join("del.md")).unwrap(), b"kept edit\n");
        assert!(conflicts.contains(&"note.conflict-20261203-1200.md".to_string()));
        assert!(conflicts.contains(&"del.md".to_string()));
        assert_ne!(committed_base.get("note.md"), Some(&remote_sha));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_rejects_file_changed_after_scan() {
        let dir =
            std::env::temp_dir().join(format!("krono_sync_toctou_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        write_note_bytes_atomic(&dir, "note.md", b"original\r\n").unwrap();
        let scanned_sha = git_blob_sha1(&normalize_lf_bytes(b"original\r\n"));

        // User edits the file after the scan but before the blob upload.
        write_note_bytes_atomic(&dir, "note.md", b"edited\n").unwrap();

        let err =
            read_local_blob_for_push(&dir, "note.md", false, &scanned_sha, Lang::En).unwrap_err();
        assert!(err.contains("changed on disk during sync"), "{err}");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn push_reads_and_normalizes_matching_file() {
        let dir =
            std::env::temp_dir().join(format!("krono_sync_push_ok_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        write_note_bytes_atomic(&dir, "note.md", b"a\r\nb\r").unwrap();
        let sha = git_blob_sha1(b"a\nb\n");
        let bytes = read_local_blob_for_push(&dir, "note.md", false, &sha, Lang::Ru).unwrap();
        assert_eq!(bytes, b"a\nb\n");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn staging_is_removed_on_drop_and_on_error() {
        let dir =
            std::env::temp_dir().join(format!("krono_sync_staging_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let staging = SyncStaging::create(&dir).unwrap();
        let staged_path = staging.blob_path("deadbeef");
        fs::write(&staged_path, b"x").unwrap();
        assert!(staged_path.exists());
        drop(staging);
        assert!(!staged_path.exists());

        let result: Result<(), String> = (|| {
            let staging = SyncStaging::create(&dir)?;
            fs::write(staging.blob_path("cafebabe"), b"y").map_err(|e| e.to_string())?;
            Err("simulated download failure".to_string())
        })();
        assert!(result.is_err());
        let root = dir.join(".krono").join("sync_staging");
        let leftovers = fs::read_dir(&root).unwrap().flatten().count();
        assert_eq!(leftovers, 0, "staging dirs must be removed on error");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn staging_cleans_orphaned_directories() {
        let dir =
            std::env::temp_dir().join(format!("krono_sync_orphan_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let root = dir.join(".krono").join("sync_staging");
        let orphan = root.join(format!("{}_orphan", std::process::id()));
        fs::create_dir_all(&orphan).unwrap();
        fs::write(orphan.join("x.blob"), b"x").unwrap();

        let staging = SyncStaging::create(&dir).unwrap();
        assert!(!orphan.exists(), "orphaned staging dirs must be cleaned");
        assert!(staging.dir.exists());
        drop(staging);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn collects_nested_tree_entries_and_skips_hidden_dirs() {
        let entries = vec![
            GhTreeEntry {
                path: "note.md".into(),
                entry_type: "blob".into(),
                sha: "sha1".into(),
            },
            GhTreeEntry {
                path: ".git".into(),
                entry_type: "tree".into(),
                sha: "t_git".into(),
            },
            GhTreeEntry {
                path: "projects".into(),
                entry_type: "tree".into(),
                sha: "t_proj".into(),
            },
            GhTreeEntry {
                path: "ignored.exe".into(),
                entry_type: "blob".into(),
                sha: "sha_exe".into(),
            },
        ];
        let mut blobs = HashMap::new();
        let mut subtrees = Vec::new();
        collect_tree_entries("work", entries, &mut blobs, &mut subtrees);

        assert_eq!(blobs.get("work/note.md").map(String::as_str), Some("sha1"));
        assert_eq!(blobs.len(), 1);
        assert_eq!(subtrees, vec![("work/projects".into(), "t_proj".into())]);
    }

    #[test]
    fn pull_rename_stages_before_soft_delete_even_when_delete_runs_first() {
        let dir = std::env::temp_dir().join(format!(
            "krono_sync_pull_rename_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();

        let content = b"hello\nrename\n";
        fs::write(dir.join("a.md"), content).unwrap();
        let sha = git_blob_sha1(content);

        let base = HashMap::from([("a.md".to_string(), sha.clone())]);
        let local = HashMap::from([("a.md".to_string(), sha.clone())]);
        let remote = HashMap::from([("b.md".to_string(), sha.clone())]);

        let plan = plan_sync(&base, &local, &remote);
        let opt = optimize_plan_transfers(&plan, &local, &remote);
        assert_eq!(
            opt.local_copy_pulls.get("b.md").map(String::as_str),
            Some("a.md")
        );

        // Stage BEFORE pending_disk runs (mirrors sync_with_github step 5 -> step 7).
        let staging = SyncStaging::create(&dir).unwrap();
        let src = opt.local_copy_pulls.get("b.md").unwrap();
        let (staged_blob, actual_sha) = stage_local_file(&dir, &staging, src).unwrap();
        assert_eq!(actual_sha, sha);

        // Execute in BTreeSet plan.ops order: DeleteLocal("a.md") runs BEFORE Pull("b.md").
        let mut committed_base = plan.unchanged.clone();
        let mut pending_disk = Vec::new();
        for op in &plan.ops {
            match op {
                SyncOp::DeleteLocal(p) => {
                    committed_base.insert(p.clone(), sha.clone());
                    pending_disk.push(PendingDiskOp::SoftDelete {
                        rel_path: p.clone(),
                    });
                }
                SyncOp::Pull { path, .. } => {
                    pending_disk.push(PendingDiskOp::Write {
                        rel_path: path.clone(),
                        blob: staged_blob.clone(),
                        committed_sha: Some(sha.clone()),
                        check_local_race: true,
                    });
                }
                _ => {}
            }
        }

        let mut conflicts = Vec::new();
        apply_pending_disk_ops_with_checkpoint(
            &dir,
            pending_disk,
            &mut committed_base,
            &local,
            "20261206-000000",
            &mut conflicts,
            false,
        )
        .unwrap();

        assert!(!dir.join("a.md").exists(), "a.md should be moved to .trash");
        assert_eq!(
            fs::read_to_string(dir.join("b.md")).unwrap(),
            "hello\nrename\n"
        );
        assert_eq!(
            committed_base.get("b.md").map(String::as_str),
            Some(sha.as_str())
        );
        assert!(!committed_base.contains_key("a.md"));
        assert!(conflicts.is_empty());

        drop(staging);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn collect_local_hashes_returns_err_on_unreadable_file() {
        let missing = crate::storage::vault::DiskFileInfo {
            rel_path: "a.md".to_string(),
            full_path: PathBuf::from("nonexistent_dir_krono_test_12345/a.md"),
            modified: 0,
            size: 0,
            kind: VaultFileKind::Markdown,
        };
        assert!(
            collect_local_hashes_from(&[missing]).is_err(),
            "unreadable local file must fail instead of producing DeleteRemote"
        );
    }

    #[test]
    fn sync_staging_preserves_recent_sibling_pid_dir() {
        let dir =
            std::env::temp_dir().join(format!("krono_staging_iso_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let sibling = dir.join(".krono/sync_staging/99999999_12345");
        fs::create_dir_all(&sibling).unwrap();

        let staging = SyncStaging::create(&dir).unwrap();
        assert!(sibling.exists(), "sibling PID staging dir was deleted");
        drop(staging);
        let _ = fs::remove_dir_all(&dir);
    }
}
