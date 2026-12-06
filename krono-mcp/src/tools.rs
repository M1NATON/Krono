use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant, UNIX_EPOCH};

use krono_core::index_schema::{DirScope, NOTES_FTS_SELECT, NOTES_TABLE, SQLITE_BUSY_TIMEOUT_MS};
use krono_core::mcp_policy::{
    append_to_markdown, extract_search_snippet, slice_markdown_for_read, McpPolicy,
};
use krono_core::note::{parse_tags_value, NoteDocument};
use krono_core::path::{path_in_dir, vault_file_stem};
use krono_core::search::{
    build_fts5_match_expr, matches_path_filters, matches_status_filters, matches_tag_filters,
    parse_search_query, ParsedSearchQuery,
};
use rusqlite::{Connection, OpenFlags};
use serde::Serialize;
use serde_json::{json, Value};
use walkdir::WalkDir;

const MAX_READ_FILE_BYTES: u64 = 2 * 1024 * 1024;
const MAX_READ_RETURN_BYTES: usize = 64 * 1024;
const DEFAULT_SEARCH_LIMIT: usize = 15;
const HARD_SEARCH_LIMIT: usize = 50;
const STALE_SCAN_TTL: Duration = Duration::from_secs(5);

#[derive(Debug, Clone)]
struct DiskNoteStamp {
    path: String,
    modified_ms: i64,
    size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct FileEntry {
    pub path: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SearchResultItem {
    pub path: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    pub snippet: String,
}

struct StaleScanCache {
    checked_at: Instant,
    db_stamp: (u64, u64),
    folder_filter: Option<String>,
    stale_paths: Vec<String>,
}

pub struct VaultSandbox {
    canonical_vault: PathBuf,
    policy: McpPolicy,
    index_conn: Mutex<Option<Connection>>,
    dirty_written_paths: Mutex<HashSet<String>>,
    stale_scan_cache: Mutex<Option<StaleScanCache>>,
    #[cfg(test)]
    disk_walk_count: AtomicU64,
}

impl VaultSandbox {
    pub fn new(vault_root: PathBuf, policy: McpPolicy) -> Result<Self, String> {
        let canonical_vault = fs::canonicalize(&vault_root)
            .map_err(|e| format!("failed to resolve vault '{}': {e}", vault_root.display()))?;
        if !canonical_vault.is_dir() {
            return Err(format!(
                "vault path is not a directory: {}",
                canonical_vault.display()
            ));
        }
        Ok(Self {
            canonical_vault,
            policy,
            index_conn: Mutex::new(None),
            dirty_written_paths: Mutex::new(HashSet::new()),
            stale_scan_cache: Mutex::new(None),
            #[cfg(test)]
            disk_walk_count: AtomicU64::new(0),
        })
    }

    pub fn policy(&self) -> &McpPolicy {
        &self.policy
    }

    fn verify_canonical_inside_allowed(&self, canonical_target: &Path) -> Result<(), String> {
        if !canonical_target.starts_with(&self.canonical_vault) {
            return Err("access denied: path escapes vault root via symlink".to_string());
        }
        if self.policy.allow_all() {
            return Ok(());
        }
        for dir in self.policy.allowed_dirs() {
            if let Ok(canon_dir) = fs::canonicalize(self.canonical_vault.join(dir)) {
                if canonical_target.starts_with(&canon_dir) {
                    return Ok(());
                }
            }
        }
        Err("access denied: resolved path is outside --allow-dir".to_string())
    }

    fn resolve_existing_read_path(&self, raw_rel: &str) -> Result<(String, PathBuf), String> {
        let rel = self.policy.check_read_path(raw_rel)?;
        let candidate = self.canonical_vault.join(&rel);
        let canonical = fs::canonicalize(&candidate)
            .map_err(|e| format!("note not found or unreadable '{rel}': {e}"))?;
        self.verify_canonical_inside_allowed(&canonical)?;
        if !canonical.is_file() {
            return Err(format!("not a regular file: {rel}"));
        }
        Ok((rel, canonical))
    }

    fn reject_symlinks_along_rel(&self, rel: &str) -> Result<(), String> {
        let mut cur = self.canonical_vault.clone();
        for seg in rel.split('/') {
            cur.push(seg);
            if let Ok(meta) = fs::symlink_metadata(&cur) {
                if meta.file_type().is_symlink() {
                    return Err(format!("symlinks are not allowed in write path: {rel}"));
                }
            }
        }
        Ok(())
    }

    fn resolve_write_path(&self, raw_rel: &str) -> Result<(String, PathBuf), String> {
        let rel = self.policy.check_write_path(raw_rel)?;
        self.reject_symlinks_along_rel(&rel)?;
        let target = self.canonical_vault.join(&rel);
        if target.exists() {
            let canonical = fs::canonicalize(&target)
                .map_err(|e| format!("cannot resolve target '{rel}': {e}"))?;
            self.verify_canonical_inside_allowed(&canonical)?;
            if !canonical.is_file() {
                return Err(format!("target is not a regular file: {rel}"));
            }
            return Ok((rel, canonical));
        }

        // For new files, verify the nearest existing ancestor stays inside canonical_vault.
        let mut ancestor = target
            .parent()
            .unwrap_or(&self.canonical_vault)
            .to_path_buf();
        while !ancestor.exists() {
            let Some(parent) = ancestor.parent() else {
                break;
            };
            ancestor = parent.to_path_buf();
        }
        let canon_ancestor = fs::canonicalize(&ancestor)
            .map_err(|e| format!("cannot resolve parent directory for '{rel}': {e}"))?;
        if !canon_ancestor.starts_with(&self.canonical_vault) {
            return Err("access denied: target parent escapes vault root".to_string());
        }
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create parent dir: {e}"))?;
            let canon_parent = fs::canonicalize(parent)
                .map_err(|e| format!("cannot resolve created parent '{rel}': {e}"))?;
            self.verify_canonical_inside_allowed(&canon_parent)?;
        }
        Ok((rel, target))
    }

    fn collect_allowed_file_stamps(
        &self,
        folder: Option<&str>,
    ) -> Result<Vec<DiskNoteStamp>, String> {
        if self.policy.is_fail_closed() {
            return Ok(Vec::new());
        }

        let roots: Vec<PathBuf> = if let Some(f) = folder {
            let clean = self.policy.is_rel_dir_allowed(f)?;
            vec![self.canonical_vault.join(clean)]
        } else if self.policy.allow_all() {
            vec![self.canonical_vault.clone()]
        } else {
            self.policy
                .allowed_dirs()
                .iter()
                .map(|d| self.canonical_vault.join(d))
                .collect()
        };

        let mut entries: BTreeMap<String, (i64, u64)> = BTreeMap::new();
        for root in roots {
            if !root.is_dir() {
                continue;
            }
            let walker = WalkDir::new(&root)
                .follow_links(false)
                .into_iter()
                .filter_entry(|e| {
                    if e.depth() == 0 {
                        return true;
                    }
                    let name = e.file_name().to_string_lossy();
                    !name.starts_with('.')
                });

            for entry in walker.flatten() {
                if !entry.file_type().is_file() {
                    continue;
                }
                let Ok(rel_os) = entry.path().strip_prefix(&self.canonical_vault) else {
                    continue;
                };
                let rel = rel_os.to_string_lossy().replace('\\', "/");
                if !self.policy.is_rel_path_allowed(&rel) {
                    continue;
                }
                let Ok(canonical) = fs::canonicalize(entry.path()) else {
                    continue;
                };
                if self.verify_canonical_inside_allowed(&canonical).is_err() {
                    continue;
                }
                let (modified_ms, size) = entry
                    .metadata()
                    .map(|m| {
                        let ms = m
                            .modified()
                            .ok()
                            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                            .map(|d| d.as_millis() as i64)
                            .unwrap_or(0);
                        (ms, m.len())
                    })
                    .unwrap_or((0, 0));
                entries.insert(rel, (modified_ms, size));
            }
        }

        Ok(entries
            .into_iter()
            .map(|(path, (modified_ms, size))| DiskNoteStamp {
                path,
                modified_ms,
                size,
            })
            .collect())
    }

    fn collect_allowed_files(&self, folder: Option<&str>) -> Result<Vec<FileEntry>, String> {
        Ok(self
            .collect_allowed_file_stamps(folder)?
            .into_iter()
            .map(|s| FileEntry {
                path: s.path,
                size: s.size,
            })
            .collect())
    }

    pub fn list_files(&self, folder: Option<&str>) -> Result<Value, String> {
        if self.policy.is_fail_closed() {
            return Ok(json!({
                "files": [],
                "fail_closed": true,
                "note": "No directories allowed (pass --allow-dir or --allow-all)"
            }));
        }
        let files = self.collect_allowed_files(folder)?;
        Ok(json!({
            "count": files.len(),
            "files": files
        }))
    }

    pub fn read(&self, path: &str, max_lines: Option<usize>) -> Result<Value, String> {
        let (rel, canonical) = self.resolve_existing_read_path(path)?;
        let meta = fs::metadata(&canonical).map_err(|e| format!("stat '{rel}': {e}"))?;
        if meta.len() > MAX_READ_FILE_BYTES {
            return Err(format!(
                "file '{rel}' exceeds 2 MiB safety limit ({} bytes)",
                meta.len()
            ));
        }
        let raw = fs::read_to_string(&canonical)
            .map_err(|e| format!("failed to read '{rel}' as UTF-8: {e}"))?;
        let slice = slice_markdown_for_read(&raw, max_lines, MAX_READ_RETURN_BYTES);
        Ok(json!({
            "path": rel,
            "content": slice.content,
            "total_lines": slice.total_lines,
            "returned_lines": slice.returned_lines,
            "truncated": slice.truncated
        }))
    }

    pub fn append(
        &self,
        path: &str,
        content: &str,
        heading: Option<&str>,
    ) -> Result<Value, String> {
        let (rel, target) = self.resolve_write_path(path)?;
        let existing = if target.exists() {
            fs::read_to_string(&target)
                .map_err(|e| format!("failed to read '{rel}' before append: {e}"))?
        } else {
            String::new()
        };
        let updated = append_to_markdown(&existing, content, heading);
        write_file_atomic(&target, updated.as_bytes())?;
        if let Ok(mut dirty) = self.dirty_written_paths.lock() {
            dirty.insert(rel.clone());
        }
        Ok(json!({
            "path": rel,
            "bytes_written": updated.len(),
            "heading": heading
        }))
    }

    pub fn search(
        &self,
        query: &str,
        limit: Option<usize>,
        folder: Option<&str>,
    ) -> Result<Value, String> {
        let limit = limit
            .unwrap_or(DEFAULT_SEARCH_LIMIT)
            .clamp(1, HARD_SEARCH_LIMIT);
        let folder_filter = match folder {
            Some(f) if !f.trim().is_empty() => Some(self.policy.is_rel_dir_allowed(f)?),
            _ => None,
        };
        if self.policy.is_fail_closed() {
            return Ok(json!({ "hits": [], "source": "fail_closed" }));
        }

        let parsed = parse_search_query(query);
        if let Some(hits) = self.search_via_index(&parsed, limit, folder_filter.as_deref()) {
            return Ok(json!({
                "count": hits.len(),
                "source": "index.db",
                "hits": hits
            }));
        }

        let hits = self.search_via_walk(&parsed, limit, folder_filter.as_deref())?;
        Ok(json!({
            "count": hits.len(),
            "source": "vault_walk",
            "hits": hits
        }))
    }

    fn match_disk_file(
        &self,
        rel_path: &str,
        parsed: &ParsedSearchQuery,
    ) -> Option<SearchResultItem> {
        let (rel, canonical) = self.resolve_existing_read_path(rel_path).ok()?;
        if !matches_path_filters(&rel, &parsed.paths) {
            return None;
        }
        let meta = fs::metadata(&canonical).ok()?;
        if meta.len() > MAX_READ_FILE_BYTES {
            return None;
        }
        let raw = fs::read_to_string(&canonical).ok()?;
        let doc = NoteDocument::parse(&raw, vault_file_stem(&rel));
        let tags = &doc.frontmatter.tags;
        if !matches_tag_filters(tags, &parsed.tags, true) {
            return None;
        }
        let status_str = doc.frontmatter.status.map(|s| s.as_yaml_str().to_string());
        if !matches_status_filters(status_str.as_deref(), &parsed.statuses) {
            return None;
        }
        if !parsed.terms.is_empty() {
            let haystack = format!(
                "{}\n{}\n{}",
                doc.frontmatter.title,
                tags.join(" "),
                doc.body
            )
            .to_lowercase();
            if !parsed
                .terms
                .iter()
                .all(|t| haystack.contains(&t.to_lowercase()))
            {
                return None;
            }
        }
        let snippet = extract_search_snippet(&doc.body, &parsed.terms, 180);
        Some(SearchResultItem {
            path: rel,
            title: doc.frontmatter.title,
            status: status_str,
            tags: tags.clone(),
            snippet,
        })
    }

    fn load_db_note_stamps(
        conn: &Connection,
        dir_clause: &str,
        dir_params: &[rusqlite::types::Value],
    ) -> HashMap<String, (i64, Option<u64>)> {
        let mut map = HashMap::new();
        let sql_with_size = format!(
            "SELECT n.path, n.modified, n.size FROM {NOTES_TABLE} n WHERE n.encrypted = 0{dir_clause}"
        );
        if let Ok(mut stmt) = conn.prepare(&sql_with_size) {
            if let Ok(mut rows) = stmt.query(rusqlite::params_from_iter(dir_params.iter())) {
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(p), Ok(m), Ok(sz)) = (
                        row.get::<_, String>(0),
                        row.get::<_, i64>(1),
                        row.get::<_, i64>(2),
                    ) {
                        map.insert(p, (m, Some(sz.max(0) as u64)));
                    }
                }
                return map;
            }
        }
        let sql_no_size = format!(
            "SELECT n.path, n.modified FROM {NOTES_TABLE} n WHERE n.encrypted = 0{dir_clause}"
        );
        if let Ok(mut stmt) = conn.prepare(&sql_no_size) {
            if let Ok(mut rows) = stmt.query(rusqlite::params_from_iter(dir_params.iter())) {
                while let Ok(Some(row)) = rows.next() {
                    if let (Ok(p), Ok(m)) = (row.get::<_, String>(0), row.get::<_, i64>(1)) {
                        map.insert(p, (m, None));
                    }
                }
            }
        }
        map
    }

    fn search_via_index(
        &self,
        parsed: &ParsedSearchQuery,
        limit: usize,
        folder_filter: Option<&str>,
    ) -> Option<Vec<SearchResultItem>> {
        let db_path = self.canonical_vault.join(".krono").join("index.db");
        let mut conn_guard = self.index_conn.lock().ok()?;
        if !db_path.is_file() {
            *conn_guard = None;
            return None;
        }
        if conn_guard.is_none() {
            let opened = Connection::open_with_flags(
                &db_path,
                OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
            )
            .ok()?;
            let _ = opened.busy_timeout(Duration::from_millis(SQLITE_BUSY_TIMEOUT_MS));
            *conn_guard = Some(opened);
        }
        let res = {
            let conn = conn_guard.as_ref()?;
            self.run_index_query(conn, parsed, limit, folder_filter)
        };
        if res.is_none() {
            // Drop cached connection on SQL/schema failure so next call can reopen cleanly.
            *conn_guard = None;
        }
        res
    }

    fn index_db_stamp(&self) -> (u64, u64) {
        let krono_dir = self.canonical_vault.join(".krono");
        let file_stamp = |name: &str| -> (u64, u64) {
            let Ok(meta) = fs::metadata(krono_dir.join(name)) else {
                return (0, 0);
            };
            let mtime = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as u64);
            (mtime, meta.len())
        };
        let (m1, s1) = file_stamp("index.db");
        let (m2, s2) = file_stamp("index.db-wal");
        (m1.max(m2), s1.wrapping_add(s2))
    }

    fn run_index_query(
        &self,
        conn: &Connection,
        parsed: &ParsedSearchQuery,
        limit: usize,
        folder_filter: Option<&str>,
    ) -> Option<Vec<SearchResultItem>> {
        let dir_scope = match folder_filter {
            Some(dir) => DirScope::for_dirs(&[dir]),
            None if self.policy.allow_all() => DirScope::unrestricted(),
            None => {
                let allowed: Vec<&str> = self
                    .policy
                    .allowed_dirs()
                    .iter()
                    .map(String::as_str)
                    .collect();
                DirScope::for_dirs(&allowed)
            }
        };
        let dir_params: Vec<rusqlite::types::Value> = dir_scope
            .params
            .iter()
            .cloned()
            .map(rusqlite::types::Value::Text)
            .collect();

        let db_stamp = self.index_db_stamp();
        let cached_stale: Option<Vec<String>> = self.stale_scan_cache.lock().ok().and_then(|g| {
            let c = g.as_ref()?;
            if c.db_stamp == db_stamp
                && c.folder_filter.as_deref() == folder_filter
                && c.checked_at.elapsed() < STALE_SCAN_TTL
            {
                Some(c.stale_paths.clone())
            } else {
                None
            }
        });

        let mut stale_paths = HashSet::new();
        let mut hits = Vec::new();
        let mut seen_paths = HashSet::new();

        if let Some(cached_list) = cached_stale {
            for p in cached_list {
                stale_paths.insert(p);
            }
            if let Ok(dirty) = self.dirty_written_paths.lock() {
                for p in dirty.iter() {
                    if folder_filter.is_none_or(|dir| path_in_dir(p, dir)) {
                        stale_paths.insert(p.clone());
                    }
                }
            }
            for path in &stale_paths {
                if hits.len() >= limit {
                    break;
                }
                if let Some(item) = self.match_disk_file(path, parsed) {
                    seen_paths.insert(item.path.clone());
                    hits.push(item);
                }
            }
        } else {
            #[cfg(test)]
            self.disk_walk_count.fetch_add(1, Ordering::Relaxed);
            let disk_stamps = self.collect_allowed_file_stamps(folder_filter).ok()?;
            let db_stamps = Self::load_db_note_stamps(conn, &dir_scope.clause, &dir_params);

            for f in &disk_stamps {
                let is_stale = match db_stamps.get(&f.path) {
                    None => true,
                    Some(&(db_mod, db_size)) => {
                        f.modified_ms > db_mod || db_size.is_some_and(|s| s != f.size)
                    }
                };
                if is_stale {
                    stale_paths.insert(f.path.clone());
                    if hits.len() < limit {
                        if let Some(item) = self.match_disk_file(&f.path, parsed) {
                            seen_paths.insert(item.path.clone());
                            hits.push(item);
                        }
                    }
                }
            }

            if let Ok(mut dirty) = self.dirty_written_paths.lock() {
                dirty.retain(|p| stale_paths.contains(p));
            }
            if let Ok(mut cache) = self.stale_scan_cache.lock() {
                *cache = Some(StaleScanCache {
                    checked_at: Instant::now(),
                    db_stamp,
                    folder_filter: folder_filter.map(str::to_string),
                    stale_paths: stale_paths.iter().cloned().collect(),
                });
            }
        }

        if hits.len() >= limit {
            return Some(hits);
        }

        let fts_expr = build_fts5_match_expr(&parsed.terms);
        let mut query_params: Vec<rusqlite::types::Value> = Vec::new();
        let mut sql = if let Some(expr) = fts_expr {
            query_params.push(rusqlite::types::Value::Text(expr));
            String::from(NOTES_FTS_SELECT)
        } else {
            format!(
                "SELECT n.path, n.title, n.status, n.tags, n.excerpt
                 FROM {NOTES_TABLE} n
                 WHERE n.encrypted = 0"
            )
        };

        sql.push_str(&dir_scope.clause);
        query_params.extend(
            dir_scope
                .params
                .iter()
                .cloned()
                .map(rusqlite::types::Value::Text),
        );

        if !parsed.statuses.is_empty() {
            let placeholders = vec!["?"; parsed.statuses.len()].join(", ");
            sql.push_str(&format!(" AND LOWER(TRIM(n.status)) IN ({placeholders})"));
            for st in &parsed.statuses {
                query_params.push(rusqlite::types::Value::Text(st.to_lowercase()));
            }
        }

        if !query_params.is_empty() && !parsed.terms.is_empty() {
            sql.push_str(" ORDER BY bm25(notes_fts) ASC, n.modified DESC");
        } else {
            sql.push_str(" ORDER BY n.modified DESC");
        }

        let mut stmt = conn.prepare(&sql).ok()?;
        let mut rows = stmt
            .query(rusqlite::params_from_iter(query_params.iter()))
            .ok()?;

        while let Ok(Some(row)) = rows.next() {
            let Ok(path) = row.get::<_, String>(0) else {
                continue;
            };
            if stale_paths.contains(&path) || seen_paths.contains(&path) {
                continue;
            }
            let title = row.get::<_, String>(1).unwrap_or_default();
            let status = row.get::<_, String>(2).unwrap_or_default();
            let tags_raw = row.get::<_, String>(3).unwrap_or_default();
            let excerpt = row.get::<_, String>(4).unwrap_or_default();

            if !self.policy.is_rel_path_allowed(&path) {
                continue;
            }
            if let Some(dir) = folder_filter {
                if !path_in_dir(&path, dir) {
                    continue;
                }
            }
            if !matches_path_filters(&path, &parsed.paths) {
                continue;
            }
            let tags = parse_tags_value(&tags_raw);
            if !matches_tag_filters(&tags, &parsed.tags, true) {
                continue;
            }
            let status_opt = (!status.trim().is_empty()).then_some(status);
            if !matches_status_filters(status_opt.as_deref(), &parsed.statuses) {
                continue;
            }
            // Defense in depth: confirm file exists and does not escape via symlink.
            let Ok((_, canonical)) = self.resolve_existing_read_path(&path) else {
                continue;
            };
            let snippet = if parsed.terms.is_empty() {
                extract_search_snippet(&excerpt, &[], 180)
            } else if fs::metadata(&canonical).is_ok_and(|m| m.len() <= MAX_READ_FILE_BYTES) {
                match fs::read_to_string(&canonical) {
                    Ok(raw) => {
                        let doc = NoteDocument::parse(&raw, vault_file_stem(&path));
                        extract_search_snippet(&doc.body, &parsed.terms, 180)
                    }
                    Err(_) => extract_search_snippet(&excerpt, &parsed.terms, 180),
                }
            } else {
                extract_search_snippet(&excerpt, &parsed.terms, 180)
            };
            seen_paths.insert(path.clone());
            hits.push(SearchResultItem {
                path,
                title,
                status: status_opt,
                tags,
                snippet,
            });
            if hits.len() >= limit {
                break;
            }
        }
        Some(hits)
    }

    fn search_via_walk(
        &self,
        parsed: &ParsedSearchQuery,
        limit: usize,
        folder_filter: Option<&str>,
    ) -> Result<Vec<SearchResultItem>, String> {
        let files = self.collect_allowed_file_stamps(folder_filter)?;
        let mut hits = Vec::new();

        for file in files {
            if let Some(item) = self.match_disk_file(&file.path, parsed) {
                hits.push(item);
                if hits.len() >= limit {
                    break;
                }
            }
        }

        Ok(hits)
    }
}

static MCP_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

fn write_file_atomic(target: &Path, bytes: &[u8]) -> Result<(), String> {
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .ok_or_else(|| "target path has no parent directory".to_string())?;
    fs::create_dir_all(parent).map_err(|e| format!("create parent dir: {e}"))?;
    let fname = target
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("note");
    let seq = MCP_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(".{fname}.tmp.{}.{seq}", std::process::id()));

    let write_res = (|| -> std::io::Result<()> {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(e) = write_res {
        let _ = fs::remove_file(&tmp);
        return Err(format!("write temp file: {e}"));
    }

    if let Err(e) = replace_file_atomic(&tmp, target) {
        let _ = fs::remove_file(&tmp);
        return Err(format!("rename temp file: {e}"));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
fn replace_file_atomic(tmp: &Path, target: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;

    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(
            lp_existing_file_name: *const u16,
            lp_new_file_name: *const u16,
            dw_flags: u32,
        ) -> i32;
    }

    let mut src_w: Vec<u16> = tmp.as_os_str().encode_wide().collect();
    let mut dst_w: Vec<u16> = target.as_os_str().encode_wide().collect();
    if src_w.contains(&0) || dst_w.contains(&0) {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "path contains interior NUL",
        ));
    }
    src_w.push(0);
    dst_w.push(0);

    const MAX_ATTEMPTS: u32 = 12;
    for attempt in 0..MAX_ATTEMPTS {
        // SAFETY: Both pointers refer to valid, NUL-terminated UTF-16 buffers with
        // no interior NULs that stay alive for the duration of `MoveFileExW`, and
        // Win32 `MoveFileExW` does not retain either pointer after returning.
        let ok = unsafe {
            MoveFileExW(
                src_w.as_ptr(),
                dst_w.as_ptr(),
                MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
            )
        };
        if ok != 0 {
            return Ok(());
        }
        let err = std::io::Error::last_os_error();
        let retryable = err.kind() == std::io::ErrorKind::PermissionDenied
            || matches!(err.raw_os_error(), Some(5 | 32));
        if retryable && attempt + 1 < MAX_ATTEMPTS {
            let backoff_ms = 5 * (attempt + 1).min(5) as u64;
            std::thread::sleep(std::time::Duration::from_millis(backoff_ms));
            continue;
        }
        return Err(err);
    }
    Err(std::io::Error::other("MoveFileExW retry exhausted"))
}

#[cfg(not(target_os = "windows"))]
fn replace_file_atomic(tmp: &Path, target: &Path) -> std::io::Result<()> {
    fs::rename(tmp, target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_COUNTER: AtomicU64 = AtomicU64::new(0);

    fn temp_vault() -> PathBuf {
        let id = TEST_COUNTER.fetch_add(1, Ordering::Relaxed);
        let dir =
            std::env::temp_dir().join(format!("krono_mcp_test_{}_{}", std::process::id(), id));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("notes")).unwrap();
        fs::create_dir_all(dir.join("notes-secret")).unwrap();
        fs::create_dir_all(dir.join(".krono")).unwrap();
        fs::create_dir_all(dir.join(".git")).unwrap();

        fs::write(
            dir.join("notes/plan.md"),
            "---\ntitle: План\nstatus: todo\ntags: [work, mcp]\n---\nЛокальный MCP сервер на stdio.\n",
        )
        .unwrap();
        fs::write(dir.join("notes/secret.md.enc"), "ENCRYPTED_BLOB").unwrap();
        fs::write(dir.join("notes-secret/private.md"), "Чужая папка").unwrap();
        fs::write(dir.join(".krono/internal.md"), "Internal").unwrap();
        fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        dir
    }

    #[test]
    fn sandbox_enforces_fail_closed_allowlist_and_hides_secrets() {
        let vault = temp_vault();

        let closed_policy = McpPolicy::new(&[], false, false).unwrap();
        let closed = VaultSandbox::new(vault.clone(), closed_policy).unwrap();
        let list = closed.list_files(None).unwrap();
        assert_eq!(list["files"].as_array().unwrap().len(), 0);
        assert!(closed.read("notes/plan.md", None).is_err());

        let policy = McpPolicy::new(&["notes".to_string()], false, false).unwrap();
        let sb = VaultSandbox::new(vault.clone(), policy).unwrap();
        let list = sb.list_files(None).unwrap();
        let files = list["files"].as_array().unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0]["path"], "notes/plan.md");

        assert!(sb.read("notes/secret.md.enc", None).is_err());
        assert!(sb.read("notes-secret/private.md", None).is_err());
        assert!(sb.read("../outside.md", None).is_err());
        assert!(sb.read(".krono/internal.md", None).is_err());

        let read_res = sb.read("notes/plan.md", Some(2)).unwrap();
        assert_eq!(read_res["returned_lines"], 2);
        assert_eq!(read_res["truncated"], true);

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn search_uses_readonly_index_and_filters_encrypted_and_disallowed() {
        let vault = temp_vault();
        let db_path = vault.join(".krono").join("index.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE notes (
                path TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                status TEXT NOT NULL,
                tags TEXT NOT NULL,
                excerpt TEXT NOT NULL,
                modified INTEGER NOT NULL,
                encrypted INTEGER NOT NULL DEFAULT 0
             );
             CREATE VIRTUAL TABLE notes_fts USING fts5(path UNINDEXED, title, tags, body, tokenize='unicode61');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, ?5, 100, 0)",
            rusqlite::params![
                "notes/plan.md",
                "План",
                "todo",
                "[\"work\",\"mcp\"]",
                "Локальный MCP"
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes_fts VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                "notes/plan.md",
                "План",
                "work mcp",
                "Локальный MCP сервер на stdio"
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, ?5, 100, 1)",
            rusqlite::params![
                "notes/secret.md.enc",
                "Secret",
                "todo",
                "[\"mcp\"]",
                "hidden"
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, ?5, 100, 0)",
            rusqlite::params![
                "notes-secret/private.md",
                "Private",
                "todo",
                "[\"mcp\"]",
                "outside"
            ],
        )
        .unwrap();
        drop(conn);

        let policy = McpPolicy::new(&["notes".to_string()], false, false).unwrap();
        let sb = VaultSandbox::new(vault.clone(), policy).unwrap();
        let res = sb.search("tag:mcp протокол?", None, None).unwrap();
        assert_eq!(res["source"], "index.db");
        // "протокол?" is not in notes/plan.md, check matching query:
        let res2 = sb.search("tag:mcp stdio", None, None).unwrap();
        let hits = res2["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["path"], "notes/plan.md");
        assert!(res["hits"].as_array().unwrap().is_empty());

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn append_requires_allow_write_and_writes_atomically() {
        let vault = temp_vault();
        let ro_policy = McpPolicy::new(&["notes".to_string()], false, false).unwrap();
        let ro = VaultSandbox::new(vault.clone(), ro_policy).unwrap();
        assert!(ro.append("notes/plan.md", "test", None).is_err());

        let rw_policy = McpPolicy::new(&["notes".to_string()], false, true).unwrap();
        let rw = VaultSandbox::new(vault.clone(), rw_policy).unwrap();
        rw.append("notes/plan.md", "- [ ] Проверить", Some("## Итоги"))
            .unwrap();
        let content = fs::read_to_string(vault.join("notes/plan.md")).unwrap();
        assert!(content.contains("## Итоги\n- [ ] Проверить\n"));

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn search_finds_newly_appended_text_even_when_sqlite_index_is_stale() {
        let vault = temp_vault();
        let db_path = vault.join(".krono").join("index.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE notes (
                path TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                status TEXT NOT NULL,
                tags TEXT NOT NULL,
                excerpt TEXT NOT NULL,
                modified INTEGER NOT NULL,
                encrypted INTEGER NOT NULL DEFAULT 0
             );
             CREATE VIRTUAL TABLE notes_fts USING fts5(path UNINDEXED, title, tags, body, tokenize='unicode61');",
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, ?5, 100, 0)",
            rusqlite::params![
                "notes/plan.md",
                "План",
                "todo",
                "[\"work\",\"mcp\"]",
                "Старый текст"
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes_fts VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params!["notes/plan.md", "План", "work mcp", "Старый текст"],
        )
        .unwrap();
        drop(conn);

        let policy = McpPolicy::new(&["notes".to_string()], false, true).unwrap();
        let sb = VaultSandbox::new(vault.clone(), policy).unwrap();
        sb.append("notes/plan.md", "уникальный_токен_mcp", None)
            .unwrap();

        let res = sb.search("уникальный_токен_mcp", None, None).unwrap();
        assert_eq!(res["source"], "index.db");
        let hits = res["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["path"], "notes/plan.md");

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn search_with_allow_dir_is_not_starved_by_unrelated_recent_notes() {
        let vault = temp_vault();
        fs::create_dir_all(vault.join("work")).unwrap();
        fs::create_dir_all(vault.join("daily")).unwrap();
        fs::write(
            vault.join("work/roadmap.md"),
            "---\ntitle: Roadmap\nstatus: todo\ntags: [roadmap]\n---\nCore milestone\n",
        )
        .unwrap();

        let db_path = vault.join(".krono").join("index.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(
            "CREATE TABLE notes (
                path TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                status TEXT NOT NULL,
                tags TEXT NOT NULL,
                excerpt TEXT NOT NULL,
                modified INTEGER NOT NULL,
                encrypted INTEGER NOT NULL DEFAULT 0
             );
             CREATE VIRTUAL TABLE notes_fts USING fts5(path UNINDEXED, title, tags, body, tokenize='unicode61');",
        )
        .unwrap();

        // Insert work/roadmap.md with real file mtime so it isn't treated as stale,
        // and 200 newer daily notes that would starve a naive pre-filter LIMIT.
        let disk_mtime = fs::metadata(vault.join("work/roadmap.md"))
            .unwrap()
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        conn.execute(
            "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
            rusqlite::params![
                "work/roadmap.md",
                "Roadmap",
                "todo",
                "[\"roadmap\"]",
                "Core milestone",
                disk_mtime
            ],
        )
        .unwrap();
        for i in 0..200 {
            let p = format!("daily/2026-11-{i:03}.md");
            conn.execute(
                "INSERT INTO notes VALUES (?1, ?2, ?3, ?4, ?5, ?6, 0)",
                rusqlite::params![
                    p,
                    format!("Daily {i}"),
                    "todo",
                    "[\"daily\"]",
                    "Recent note",
                    disk_mtime + 10_000 + i as i64
                ],
            )
            .unwrap();
        }
        drop(conn);

        let policy = McpPolicy::new(&["work".to_string()], false, false).unwrap();
        let sb = VaultSandbox::new(vault.clone(), policy).unwrap();
        let res = sb.search("tag:roadmap", Some(5), None).unwrap();
        let hits = res["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["path"], "work/roadmap.md");

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn reads_index_built_with_shared_contract_without_disk_fallback() {
        use krono_core::index_schema::{NOTES_DDL, NOTES_FTS_DDL};

        let vault = temp_vault();
        let db_path = vault.join(".krono").join("index.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(NOTES_DDL).unwrap();
        conn.execute_batch(NOTES_FTS_DDL).unwrap();

        // Fresh stamp (same mtime+size) so the hit must come from SQL, not the disk walk.
        let meta = fs::metadata(vault.join("notes/plan.md")).unwrap();
        let modified = meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        conn.execute(
            &format!(
                "INSERT INTO {NOTES_TABLE} (path, title, status, tags, excerpt, modified, size, word_count, pinned, board_order, blob_sha, encrypted)
                 VALUES (?1, ?2, 'todo', '[\"work\"]', '', ?3, ?4, 3, 0, 0, '', 0)"
            ),
            rusqlite::params!["notes/plan.md", "План", modified, meta.len() as i64],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes_fts (path, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                "notes/plan.md",
                "План",
                "work",
                "Локальный MCP сервер на stdio"
            ],
        )
        .unwrap();
        drop(conn);

        let policy = McpPolicy::new(&["notes".to_string()], false, false).unwrap();
        let sb = VaultSandbox::new(vault.clone(), policy).unwrap();

        let res = sb.search("stdio", None, None).unwrap();
        assert_eq!(res["source"], "index.db", "{res}");
        let hits = res["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["path"], "notes/plan.md");

        // Folder filter exercises the shared dir scope end-to-end.
        let filtered = sb.search("stdio", None, Some("notes")).unwrap();
        assert_eq!(filtered["source"], "index.db");
        assert_eq!(filtered["hits"].as_array().unwrap().len(), 1);

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn index_search_parses_csv_tags_from_krono_desktop_schema() {
        use krono_core::index_schema::{NOTES_DDL, NOTES_FTS_DDL};

        let vault = temp_vault();
        let db_path = vault.join(".krono").join("index.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(NOTES_DDL).unwrap();
        conn.execute_batch(NOTES_FTS_DDL).unwrap();

        let meta = fs::metadata(vault.join("notes/plan.md")).unwrap();
        let modified = meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        conn.execute(
            &format!(
                "INSERT INTO {NOTES_TABLE} (path, title, status, tags, excerpt, modified, size, word_count, pinned, board_order, blob_sha, encrypted)
                 VALUES (?1, ?2, 'todo', 'work, mcp', '', ?3, ?4, 3, 0, 0, '', 0)"
            ),
            rusqlite::params!["notes/plan.md", "План", modified, meta.len() as i64],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes_fts (path, title, tags, body) VALUES (?1, ?2, ?3, ?4)",
            rusqlite::params![
                "notes/plan.md",
                "План",
                "work, mcp",
                "Локальный MCP сервер на stdio"
            ],
        )
        .unwrap();
        drop(conn);

        let policy = McpPolicy::new(&["notes".to_string()], false, false).unwrap();
        let sb = VaultSandbox::new(vault.clone(), policy).unwrap();

        let res = sb.search("#work", None, None).unwrap();
        assert_eq!(res["source"], "index.db", "{res}");
        let hits = res["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1, "expected CSV tag 'work' to match: {res}");
        assert_eq!(hits[0]["path"], "notes/plan.md");

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn write_file_atomic_handles_concurrent_same_stem_and_overwrite() {
        let vault = temp_vault();
        let p_md = vault.join("notes/shared.md");
        let p_txt = vault.join("notes/shared.txt");
        write_file_atomic(&p_md, b"initial md").unwrap();
        write_file_atomic(&p_txt, b"initial txt").unwrap();

        let handles: Vec<_> = (0..8)
            .map(|i| {
                let target = if i % 2 == 0 {
                    p_md.clone()
                } else {
                    p_txt.clone()
                };
                std::thread::spawn(move || {
                    for iter in 0..10 {
                        let data = format!("worker {i} iter {iter}");
                        write_file_atomic(&target, data.as_bytes()).unwrap();
                    }
                })
            })
            .collect();
        for h in handles {
            h.join().unwrap();
        }

        let md_content = fs::read_to_string(&p_md).unwrap();
        let txt_content = fs::read_to_string(&p_txt).unwrap();
        assert!(md_content.starts_with("worker "));
        assert!(txt_content.starts_with("worker "));
        let leftover: Vec<_> = fs::read_dir(vault.join("notes"))
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp."))
            .collect();
        assert!(leftover.is_empty(), "leftover tmp files: {leftover:?}");

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn index_search_skips_full_read_above_max_file_bytes() {
        use krono_core::index_schema::{NOTES_DDL, NOTES_FTS_DDL};

        let vault = temp_vault();
        let big_path = vault.join("notes/huge.md");
        let big_body = "x".repeat(MAX_READ_FILE_BYTES as usize + 64);
        fs::write(&big_path, big_body).unwrap();

        let db_path = vault.join(".krono").join("index.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(NOTES_DDL).unwrap();
        conn.execute_batch(NOTES_FTS_DDL).unwrap();

        let meta = fs::metadata(&big_path).unwrap();
        let modified = meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        conn.execute(
            &format!(
                "INSERT INTO {NOTES_TABLE} (path, title, status, tags, excerpt, modified, size, word_count, pinned, board_order, blob_sha, encrypted)
                 VALUES (?1, ?2, '', '[]', 'fallback excerpt for huge', ?3, ?4, 1, 0, 0, '', 0)"
            ),
            rusqlite::params!["notes/huge.md", "Huge", modified, meta.len() as i64],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes_fts (path, title, tags, body) VALUES (?1, ?2, '', ?3)",
            rusqlite::params!["notes/huge.md", "Huge", "oversized needle"],
        )
        .unwrap();
        drop(conn);

        let policy = McpPolicy::new(&["notes".to_string()], false, false).unwrap();
        let sb = VaultSandbox::new(vault.clone(), policy).unwrap();

        let res = sb.search("needle", None, None).unwrap();
        let hits = res["hits"].as_array().unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0]["snippet"], "fallback excerpt for huge");

        let _ = fs::remove_dir_all(&vault);
    }

    #[test]
    fn repeated_search_reuses_freshness_cache_while_append_surfaces_immediately() {
        use krono_core::index_schema::{NOTES_DDL, NOTES_FTS_DDL};

        let vault = temp_vault();
        let note_path = vault.join("notes/alpha.md");
        fs::write(&note_path, "# Alpha\n\ninitial body").unwrap();

        let db_path = vault.join(".krono").join("index.db");
        let conn = Connection::open(&db_path).unwrap();
        conn.execute_batch(NOTES_DDL).unwrap();
        conn.execute_batch(NOTES_FTS_DDL).unwrap();

        let meta = fs::metadata(&note_path).unwrap();
        let modified = meta
            .modified()
            .unwrap()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        conn.execute(
            &format!(
                "INSERT INTO {NOTES_TABLE} (path, title, status, tags, excerpt, modified, size, word_count, pinned, board_order, blob_sha, encrypted)
                 VALUES (?1, 'Alpha', '', '[]', 'initial body', ?2, ?3, 2, 0, 0, '', 0)"
            ),
            rusqlite::params!["notes/alpha.md", modified, meta.len() as i64],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO notes_fts (path, title, tags, body) VALUES ('notes/alpha.md', 'Alpha', '', 'initial body')",
            [],
        )
        .unwrap();
        drop(conn);

        let policy = McpPolicy::new(&["notes".to_string()], false, true).unwrap();
        let sb = VaultSandbox::new(vault.clone(), policy).unwrap();

        let r1 = sb.search("initial", None, None).unwrap();
        assert_eq!(r1["hits"].as_array().unwrap().len(), 1);
        assert_eq!(sb.disk_walk_count.load(Ordering::Relaxed), 1);

        let r2 = sb.search("initial", None, None).unwrap();
        assert_eq!(r2["hits"].as_array().unwrap().len(), 1);
        assert_eq!(
            sb.disk_walk_count.load(Ordering::Relaxed),
            1,
            "second search within TTL must reuse freshness scan cache"
        );

        sb.append("notes/alpha.md", "fresh_mcp_append_token", None)
            .unwrap();
        let r3 = sb.search("fresh_mcp_append_token", None, None).unwrap();
        assert_eq!(r3["hits"].as_array().unwrap().len(), 1);

        let _ = fs::remove_dir_all(&vault);
    }
}
