use std::path::{Component, Path, PathBuf};

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AuthorizedPath {
    pub id: String,
    pub path: String,
    pub label: String,
    pub read_only: bool,
    pub created_at: String,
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
            return Err(AuraError::Validation(
                "Only absolute directory paths may be authorised.".into(),
            ));
        }

        if path.components().any(|c| matches!(c, Component::ParentDir)) {
            return Err(AuraError::Validation(
                "Path traversal segments ('..') are not allowed.".into(),
            ));
        }

        Ok(path.to_path_buf())
    }

    /// Ensure any future file operation resolves strictly inside an explicitly authorised root.
    pub fn is_within_authorized_root(target: &Path, authorized_root: &Path) -> bool {
        if target.components().any(|c| matches!(c, Component::ParentDir)) {
            return false;
        }
        let Ok(canon_root) = authorized_root.canonicalize() else {
            return false;
        };
        let Ok(canon_target) = target.canonicalize() else {
            return false;
        };
        canon_target.starts_with(&canon_root)
    }

    pub fn list_authorized_paths(db: &Database) -> AuraResult<Vec<AuthorizedPath>> {
        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, path, label, read_only, created_at \
                 FROM authorized_paths ORDER BY created_at DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(AuthorizedPath {
                    id: r.get(0)?,
                    path: r.get(1)?,
                    label: r.get(2)?,
                    read_only: r.get::<_, i32>(3)? != 0,
                    created_at: r.get(4)?,
                })
            })?;
            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn add_authorized_path(
        db: &Database,
        raw_path: &str,
        label: &str,
        read_only: bool,
    ) -> AuraResult<AuthorizedPath> {
        let validated = Self::validate_candidate_dir(raw_path)?;
        let normalized = validated.to_string_lossy().to_string();
        let clean_label = if label.trim().is_empty() {
            validated
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| normalized.clone())
        } else {
            label.trim().to_string()
        };

        let record = AuthorizedPath {
            id: Uuid::new_v4().to_string(),
            path: normalized,
            label: clean_label,
            read_only,
            created_at: Utc::now().to_rfc3339(),
        };

        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO authorized_paths (id, path, label, read_only, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    record.id,
                    record.path,
                    record.label,
                    i32::from(record.read_only),
                    record.created_at
                ],
            )?;
            Ok(())
        })?;

        Ok(record)
    }

    pub fn remove_authorized_path(db: &Database, id: &str) -> AuraResult<()> {
        db.with_conn(|conn| {
            let changed = conn.execute("DELETE FROM authorized_paths WHERE id = ?1", [id])?;
            if changed == 0 {
                return Err(AuraError::NotFound(format!("Authorised path not found: {id}")));
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_traversal_and_relative_paths() {
        assert!(FileIntelligence::validate_candidate_dir("relative/path").is_err());
        assert!(FileIntelligence::validate_candidate_dir("C:\\Users\\..\\Windows").is_err());
    }

    #[test]
    fn accepts_clean_absolute_path() {
        let p = if cfg!(windows) {
            "D:\\Documents\\Notes"
        } else {
            "/tmp/notes"
        };
        assert!(FileIntelligence::validate_candidate_dir(p).is_ok());
    }
}
