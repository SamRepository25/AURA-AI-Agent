use std::collections::HashSet;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant, UNIX_EPOCH};

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};

const MAX_SEARCH_RESULTS: usize = 500;
const MAX_SEARCH_DEPTH: usize = 16;
const MAX_SEARCH_DURATION: Duration = Duration::from_secs(5);
const MAX_QUERY_BYTES: usize = 256;
const MAX_TEXT_FILE_BYTES: u64 = 1_048_576;
const MAX_CONTENT_SCAN_BYTES: u64 = 16 * 1_048_576;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorizedPath {
    pub id: String,
    pub path: String,
    pub label: String,
    pub read_only: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSearchResult {
    pub name: String,
    pub relative_path: String,
    pub size_bytes: u64,
    pub modified_at: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContentMatch {
    pub name: String,
    pub relative_path: String,
    pub snippet: String,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContentSearchResponse {
    pub root_id: String,
    pub root_label: String,
    pub query: String,
    pub results: Vec<FileContentMatch>,
    pub scanned_files: usize,
    pub skipped_oversized: usize,
    pub truncated: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileIndexSummary {
    pub root_id: String,
    pub indexed_files: usize,
    pub removed_stale: usize,
    pub truncated: bool,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSearchResponse {
    pub root_id: String,
    pub root_label: String,
    pub query: String,
    pub results: Vec<FileSearchResult>,
    pub scanned_entries: usize,
    pub truncated: bool,
    pub elapsed_ms: u64,
}

pub struct FileIntelligence;

impl FileIntelligence {
    /// Reject traversal segments and normalize a user-selected directory path.
    pub fn validate_candidate_dir(raw_path: &str) -> AuraResult<PathBuf> {
        let trimmed = raw_path.trim();
        if trimmed.is_empty() {
            return Err(AuraError::Validation("Directory path cannot be empty.".into()));
        }
        let path = Path::new(trimmed);
        if !path.is_absolute() {
            return Err(AuraError::Validation("Only absolute directory paths may be authorised.".into()));
        }
        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(AuraError::Validation("Path traversal segments ('..') are not allowed.".into()));
        }
        let canonical = path.canonicalize()?;
        if !canonical.is_dir() {
            return Err(AuraError::Validation("Only an existing directory may be authorised.".into()));
        }
        Ok(canonical)
    }

    /// Ensure any future file operation resolves strictly inside an explicitly authorised root.
    pub fn is_within_authorized_root(target: &Path, authorized_root: &Path) -> bool {
        if target.components().any(|c| matches!(c, Component::ParentDir)) {
            return false;
        }
        let Ok(canon_root) = authorized_root.canonicalize() else { return false; };
        let Ok(canon_target) = target.canonicalize() else { return false; };
        canon_target.starts_with(&canon_root)
    }

    pub fn list_authorized_paths(db: &Database) -> AuraResult<Vec<AuthorizedPath>> {
        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, path, label, read_only, created_at FROM authorized_paths ORDER BY created_at DESC",
            )?;
            let rows = stmt.query_map([], |r| Ok(AuthorizedPath {
                id: r.get(0)?, path: r.get(1)?, label: r.get(2)?,
                read_only: r.get::<_, i32>(3)? != 0, created_at: r.get(4)?,
            }))?;
            let mut out = Vec::new();
            for row in rows { out.push(row?); }
            Ok(out)
        })
    }

    pub fn add_authorized_path(
        db: &Database, raw_path: &str, label: &str, read_only: bool,
    ) -> AuraResult<AuthorizedPath> {
        let validated = Self::validate_candidate_dir(raw_path)?;
        let normalized = validated.to_string_lossy().to_string();
        let clean_label = if label.trim().is_empty() {
            validated.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| normalized.clone())
        } else {
            let value = label.trim();
            if value.len() > 120 || value.chars().any(char::is_control) {
                return Err(AuraError::Validation("Directory label must be at most 120 printable characters.".into()));
            }
            value.to_string()
        };
        let record = AuthorizedPath {
            id: Uuid::new_v4().to_string(), path: normalized, label: clean_label,
            read_only, created_at: Utc::now().to_rfc3339(),
        };
        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO authorized_paths (id, path, label, read_only, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![record.id, record.path, record.label, i32::from(record.read_only), record.created_at],
            )?;
            Ok(())
        })?;
        Ok(record)
    }

    pub fn remove_authorized_path(db: &Database, id: &str) -> AuraResult<()> {
        if Uuid::parse_str(id).is_err() {
            return Err(AuraError::Validation("Invalid authorised directory identifier.".into()));
        }
        db.with_conn(|conn| {
            let changed = conn.execute("DELETE FROM authorized_paths WHERE id = ?1", [id])?;
            if changed == 0 { return Err(AuraError::NotFound("Authorised directory not found.".into())); }
            Ok(())
        })
    }

    /// Incrementally refresh metadata for one authorised root. A partial scan never removes old index rows.
    pub fn refresh_index(db: &Database, root_id: &str) -> AuraResult<FileIndexSummary> {
        if Uuid::parse_str(root_id).is_err() {
            return Err(AuraError::Validation("Invalid authorised directory identifier.".into()));
        }
        let root_path = db.with_conn(|conn| {
            conn.query_row("SELECT path FROM authorized_paths WHERE id = ?1", [root_id], |r| r.get::<_, String>(0))
                .map_err(|_| AuraError::NotFound("Authorised directory not found.".into()))
        })?;
        let root = PathBuf::from(root_path).canonicalize()
            .map_err(|_| AuraError::PermissionDenied("Authorised directory is no longer accessible.".into()))?;
        if !root.is_dir() { return Err(AuraError::PermissionDenied("Authorised path is no longer a directory.".into())); }

        let started = Instant::now();
        let mut stack = vec![(root.clone(), 0usize)];
        let mut rows: Vec<(String, String, String, u64, Option<String>)> = Vec::new();
        let mut visited = 0usize;
        let mut truncated = false;
        while let Some((directory, depth)) = stack.pop() {
            if started.elapsed() >= MAX_SEARCH_DURATION || visited >= 20_000 {
                truncated = true; break;
            }
            let Ok(entries) = std::fs::read_dir(&directory) else { continue; };
            for entry in entries {
                if started.elapsed() >= MAX_SEARCH_DURATION || visited >= 20_000 {
                    truncated = true; break;
                }
                let Ok(entry) = entry else { continue; };
                visited += 1;
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') { continue; }
                let Ok(kind) = entry.file_type() else { continue; };
                if kind.is_symlink() { continue; }
                let path = entry.path();
                let Ok(canonical) = path.canonicalize() else { continue; };
                if !canonical.starts_with(&root) { continue; }
                if kind.is_dir() {
                    if depth < MAX_SEARCH_DEPTH { stack.push((canonical, depth + 1)); }
                    continue;
                }
                if !kind.is_file() { continue; }
                let Ok(metadata) = std::fs::metadata(&canonical) else { continue; };
                let relative = match canonical.strip_prefix(&root) { Ok(p) => p.to_string_lossy().to_string(), Err(_) => continue };
                let extension = path.extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase();
                let modified = metadata.modified().ok().and_then(|v| v.duration_since(UNIX_EPOCH).ok())
                    .map(|v| chrono::DateTime::<chrono::Utc>::from(UNIX_EPOCH + v).to_rfc3339());
                rows.push((relative, name, extension, metadata.len(), modified));
            }
        }

        let indexed_files = rows.len();
        let now = Utc::now().to_rfc3339();
        let removed_stale = db.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            let mut existing = HashSet::new();
            {
                let mut stmt = tx.prepare("SELECT relative_path FROM file_index WHERE root_id = ?1")?;
                let mapped = stmt.query_map([root_id], |r| r.get::<_, String>(0))?;
                for row in mapped { existing.insert(row?); }
            }
            let mut current = HashSet::new();
            for (relative, name, extension, size, modified) in &rows {
                current.insert(relative.clone());
                tx.execute(
                    "INSERT INTO file_index (root_id, relative_path, name, extension, size_bytes, modified_at, indexed_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) ON CONFLICT(root_id, relative_path) DO UPDATE SET name=excluded.name, extension=excluded.extension, size_bytes=excluded.size_bytes, modified_at=excluded.modified_at, indexed_at=excluded.indexed_at",
                    params![root_id, relative, name, extension, *size as i64, modified, now],
                )?;
            }
            let mut removed = 0usize;
            if !truncated {
                for stale in existing.difference(&current) {
                    removed += tx.execute("DELETE FROM file_index WHERE root_id = ?1 AND relative_path = ?2", params![root_id, stale])?;
                }
            }
            tx.commit()?;
            Ok(removed)
        })?;
        Ok(FileIndexSummary {
            root_id: root_id.to_owned(), indexed_files, removed_stale, truncated,
            elapsed_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        })
    }

    /// Search supported plain-text files in one authorised root with strict per-file and total-byte limits.
    /// Extracted text is returned only as a short untrusted snippet, never interpreted as instructions.
    pub fn search_text(
        db: &Database, root_id: &str, query: &str, max_results: usize,
    ) -> AuraResult<FileContentSearchResponse> {
        if Uuid::parse_str(root_id).is_err() {
            return Err(AuraError::Validation("Invalid authorised directory identifier.".into()));
        }
        let query = query.trim();
        if query.is_empty() || query.len() > MAX_QUERY_BYTES || query.chars().any(char::is_control) {
            return Err(AuraError::Validation("Search query must contain 1–256 printable bytes.".into()));
        }
        if !(1..=100).contains(&max_results) {
            return Err(AuraError::Validation("Content search result limit must be between 1 and 100.".into()));
        }
        let authorized = db.with_conn(|conn| {
            conn.query_row("SELECT path, label FROM authorized_paths WHERE id = ?1", [root_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
                .map_err(|_| AuraError::NotFound("Authorised directory not found.".into()))
        })?;
        let root = PathBuf::from(&authorized.0).canonicalize()
            .map_err(|_| AuraError::PermissionDenied("Authorised directory is no longer accessible.".into()))?;
        if !root.is_dir() { return Err(AuraError::PermissionDenied("Authorised path is no longer a directory.".into())); }

        let allowed = ["txt", "md", "markdown", "csv", "json", "log", "yaml", "yml", "toml"];
        let started = Instant::now();
        let needle = query.to_lowercase();
        let mut stack = vec![(root.clone(), 0usize)];
        let mut results = Vec::new();
        let mut scanned_files = 0usize;
        let mut skipped_oversized = 0usize;
        let mut total_bytes = 0u64;
        let mut visited = 0usize;
        let mut truncated = false;

        while let Some((directory, depth)) = stack.pop() {
            if started.elapsed() >= MAX_SEARCH_DURATION || results.len() >= max_results || visited >= 5_000 || total_bytes >= MAX_CONTENT_SCAN_BYTES {
                truncated = true; break;
            }
            let Ok(entries) = std::fs::read_dir(&directory) else { continue; };
            for entry in entries {
                if started.elapsed() >= MAX_SEARCH_DURATION || results.len() >= max_results || visited >= 5_000 || total_bytes >= MAX_CONTENT_SCAN_BYTES {
                    truncated = true; break;
                }
                let Ok(entry) = entry else { continue; };
                visited += 1;
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') { continue; }
                let Ok(kind) = entry.file_type() else { continue; };
                if kind.is_symlink() { continue; }
                let path = entry.path();
                let Ok(canonical) = path.canonicalize() else { continue; };
                if !canonical.starts_with(&root) { continue; }
                if kind.is_dir() {
                    if depth < MAX_SEARCH_DEPTH { stack.push((canonical, depth + 1)); }
                    continue;
                }
                if !kind.is_file() { continue; }
                let ext = path.extension().and_then(|v| v.to_str()).unwrap_or("").to_ascii_lowercase();
                if !allowed.contains(&ext.as_str()) { continue; }
                let Ok(metadata) = std::fs::metadata(&canonical) else { continue; };
                if metadata.len() > MAX_TEXT_FILE_BYTES {
                    skipped_oversized += 1; continue;
                }
                if total_bytes.saturating_add(metadata.len()) > MAX_CONTENT_SCAN_BYTES {
                    truncated = true; break;
                }
                let Ok(file) = std::fs::File::open(&canonical) else { continue; };
                let mut bytes = Vec::with_capacity(metadata.len().min(MAX_TEXT_FILE_BYTES) as usize);
                if file.take(MAX_TEXT_FILE_BYTES + 1).read_to_end(&mut bytes).is_err() { continue; }
                if bytes.len() as u64 > MAX_TEXT_FILE_BYTES {
                    skipped_oversized += 1;
                    continue;
                }
                total_bytes = total_bytes.saturating_add(bytes.len() as u64);
                scanned_files += 1;
                let Ok(text) = std::str::from_utf8(&bytes) else { continue; };
                if let Some(line) = text.lines().find(|line| line.to_lowercase().contains(&needle)) {
                    let snippet = line.chars().take(320).collect::<String>().replace('\0', "�");
                    let relative_path = match canonical.strip_prefix(&root) { Ok(p) => p.to_string_lossy().to_string(), Err(_) => continue };
                    results.push(FileContentMatch {
                        name, relative_path, snippet, size_bytes: metadata.len(),
                    });
                }
            }
        }
        results.sort_by(|a, b| a.relative_path.to_lowercase().cmp(&b.relative_path.to_lowercase()));
        Ok(FileContentSearchResponse {
            root_id: root_id.to_owned(), root_label: authorized.1, query: query.to_owned(), results,
            scanned_files, skipped_oversized, truncated,
            elapsed_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        })
    }

    /// Search filenames only, within one explicitly authorised root. Symlinks are never followed.
    pub fn search_names(
        db: &Database, root_id: &str, query: &str, extension: Option<&str>,
        max_results: usize, max_depth: usize,
    ) -> AuraResult<FileSearchResponse> {
        if Uuid::parse_str(root_id).is_err() {
            return Err(AuraError::Validation("Invalid authorised directory identifier.".into()));
        }
        let query = query.trim();
        if query.is_empty() || query.len() > MAX_QUERY_BYTES || query.chars().any(char::is_control) {
            return Err(AuraError::Validation("Search query must contain 1–256 printable bytes.".into()));
        }
        if !(1..=MAX_SEARCH_RESULTS).contains(&max_results) || max_depth > MAX_SEARCH_DEPTH {
            return Err(AuraError::Validation("Search limits are outside the supported range.".into()));
        }
        let extension = extension.map(str::trim).filter(|v| !v.is_empty());
        if extension.is_some_and(|v| v.len() > 32 || !v.bytes().all(|b| b.is_ascii_alphanumeric())) {
            return Err(AuraError::Validation("File extension filter must be alphanumeric and at most 32 characters.".into()));
        }

        let authorized = db.with_conn(|conn| {
            conn.query_row(
                "SELECT path, label FROM authorized_paths WHERE id = ?1",
                [root_id],
                |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
            ).map_err(|_| AuraError::NotFound("Authorised directory not found.".into()))
        })?;
        let root = PathBuf::from(&authorized.0).canonicalize()
            .map_err(|_| AuraError::PermissionDenied("Authorised directory is no longer accessible.".into()))?;
        if !root.is_dir() {
            return Err(AuraError::PermissionDenied("Authorised path is no longer a directory.".into()));
        }

        let started = Instant::now();
        let mut stack = vec![(root.clone(), 0usize)];
        let mut results = Vec::new();
        let mut scanned_entries = 0usize;
        let mut truncated = false;
        let needle = query.to_lowercase();

        while let Some((directory, depth)) = stack.pop() {
            if started.elapsed() >= MAX_SEARCH_DURATION || results.len() >= max_results || scanned_entries >= 20_000 {
                truncated = true;
                break;
            }
            let entries = match std::fs::read_dir(&directory) {
                Ok(entries) => entries,
                Err(_) => continue,
            };
            for entry in entries {
                if started.elapsed() >= MAX_SEARCH_DURATION || results.len() >= max_results || scanned_entries >= 20_000 {
                    truncated = true;
                    break;
                }
                let Ok(entry) = entry else { continue; };
                scanned_entries += 1;
                let name = entry.file_name().to_string_lossy().to_string();
                if name.starts_with('.') { continue; }
                let Ok(file_type) = entry.file_type() else { continue; };
                if file_type.is_symlink() { continue; }
                let candidate = entry.path();
                let Ok(canonical) = candidate.canonicalize() else { continue; };
                if !canonical.starts_with(&root) { continue; }

                if file_type.is_dir() {
                    if depth < max_depth { stack.push((canonical, depth + 1)); }
                    continue;
                }
                if !file_type.is_file() || !name.to_lowercase().contains(&needle) { continue; }
                if let Some(ext) = extension {
                    let actual = candidate.extension().and_then(|v| v.to_str()).unwrap_or("");
                    if !actual.eq_ignore_ascii_case(ext) { continue; }
                }
                let Ok(metadata) = std::fs::metadata(&canonical) else { continue; };
                let modified_at = metadata.modified().ok()
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|time| chrono::DateTime::<chrono::Utc>::from(UNIX_EPOCH + time).to_rfc3339());
                let relative_path = match canonical.strip_prefix(&root) {
                    Ok(path) => path.to_string_lossy().to_string(),
                    Err(_) => continue,
                };
                results.push(FileSearchResult {
                    name, relative_path, size_bytes: metadata.len(), modified_at,
                });
            }
        }

        results.sort_by(|a, b| a.relative_path.to_lowercase().cmp(&b.relative_path.to_lowercase()));
        Ok(FileSearchResponse {
            root_id: root_id.to_owned(), root_label: authorized.1, query: query.to_owned(),
            results, scanned_entries, truncated, elapsed_ms: started.elapsed().as_millis().min(u64::MAX as u128) as u64,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("aura_files_{label}_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        path
    }

    fn db() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aura_file_db_{}.db", Uuid::new_v4()));
        (Database::open_at(&path).unwrap(), path)
    }

    fn cleanup(path: &Path) {
        let _ = std::fs::remove_dir_all(path);
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn rejects_relative_traversal_and_nonexistent_roots() {
        assert!(FileIntelligence::validate_candidate_dir("relative/path").is_err());
        assert!(FileIntelligence::validate_candidate_dir("C:\\Users\\..\\Windows").is_err());
        assert!(FileIntelligence::validate_candidate_dir("/this/path/should/not/exist/aura").is_err());
    }

    #[test]
    fn searches_only_authorised_files_and_skips_hidden_entries() {
        let root = temp_dir("search");
        std::fs::create_dir(root.join("nested")).unwrap();
        std::fs::write(root.join("Report.txt"), "unread file contents").unwrap();
        std::fs::write(root.join("nested").join("report-final.md"), "secret").unwrap();
        std::fs::write(root.join(".hidden-report.txt"), "hidden").unwrap();
        let (db, db_path) = db();
        let authorized = FileIntelligence::add_authorized_path(&db, &root.to_string_lossy(), "Test root", true).unwrap();
        let result = FileIntelligence::search_names(&db, &authorized.id, "report", None, 20, 8).unwrap();
        assert_eq!(result.results.len(), 2);
        assert!(result.results.iter().all(|item| item.relative_path.starts_with("Report") || item.relative_path.starts_with("nested")));
        let markdown = FileIntelligence::search_names(&db, &authorized.id, "report", Some("md"), 20, 8).unwrap();
        assert_eq!(markdown.results.len(), 1);
        assert_eq!(markdown.results[0].relative_path.replace('\\\\', "/"), "nested/report-final.md");
        drop(db);
        cleanup(&root);
        cleanup(&db_path);
    }

    #[test]
    fn enforces_search_limits_and_revocation() {
        let root = temp_dir("limits");
        std::fs::write(root.join("one.txt"), "one").unwrap();
        let (db, db_path) = db();
        let authorized = FileIntelligence::add_authorized_path(&db, &root.to_string_lossy(), "", true).unwrap();
        assert!(FileIntelligence::search_names(&db, &authorized.id, "", None, 10, 2).is_err());
        assert!(FileIntelligence::search_names(&db, &authorized.id, "one", None, 501, 2).is_err());
        FileIntelligence::remove_authorized_path(&db, &authorized.id).unwrap();
        assert!(FileIntelligence::search_names(&db, &authorized.id, "one", None, 10, 2).is_err());
        drop(db);
        cleanup(&root);
        cleanup(&db_path);
    }

    #[test]
    fn metadata_index_refresh_updates_entries_and_removes_stale_files() {
        let root = temp_dir("index");
        std::fs::write(root.join("first.txt"), "first").unwrap();
        let (db, db_path) = db();
        let authorized = FileIntelligence::add_authorized_path(&db, &root.to_string_lossy(), "Index root", true).unwrap();
        let first = FileIntelligence::refresh_index(&db, &authorized.id).unwrap();
        assert_eq!(first.indexed_files, 1);
        std::fs::remove_file(root.join("first.txt")).unwrap();
        std::fs::write(root.join("second.md"), "second").unwrap();
        let second = FileIntelligence::refresh_index(&db, &authorized.id).unwrap();
        assert_eq!(second.indexed_files, 1);
        assert_eq!(second.removed_stale, 1);
        let count = db.with_conn(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM file_index WHERE root_id = ?1", [&authorized.id], |r| r.get::<_, i64>(0))?)).unwrap();
        assert_eq!(count, 1);
        FileIntelligence::remove_authorized_path(&db, &authorized.id).unwrap();
        let remaining = db.with_conn(|conn| Ok(conn.query_row("SELECT COUNT(*) FROM file_index", [], |r| r.get::<_, i64>(0))?)).unwrap();
        assert_eq!(remaining, 0);
        drop(db);
        cleanup(&root);
        cleanup(&db_path);
    }

    #[test]
    fn content_search_reads_only_bounded_text_and_returns_snippets() {
        let root = temp_dir("content");
        std::fs::write(root.join("notes.md"), "AURA local-first\nSearchable security note\n").unwrap();
        std::fs::write(root.join("binary.bin"), [0xff, 0xfe, 0xfd]).unwrap();
        let (db, db_path) = db();
        let authorized = FileIntelligence::add_authorized_path(&db, &root.to_string_lossy(), "Content root", true).unwrap();
        let result = FileIntelligence::search_text(&db, &authorized.id, "security", 10).unwrap();
        assert_eq!(result.results.len(), 1);
        assert_eq!(result.results[0].name, "notes.md");
        assert!(result.results[0].snippet.contains("security"));
        assert_eq!(result.scanned_files, 1);
        drop(db);
        cleanup(&root);
        cleanup(&db_path);
    }

    #[test]
    fn accepts_clean_absolute_existing_directory() {
        let root = temp_dir("valid");
        assert_eq!(FileIntelligence::validate_candidate_dir(&root.to_string_lossy()).unwrap(), root.canonicalize().unwrap());
        cleanup(&root);
    }
}
