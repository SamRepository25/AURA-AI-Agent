use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::db::Database;
use crate::error::AuraResult;
use crate::modules::memory_manager::MemoryManager;
use crate::modules::task_engine::TaskEngine;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationReport {
    pub verified: bool,
    pub summary: String,
    pub checks: Vec<String>,
}

/// Verifies tool output against independent observations of local state.
pub struct VerificationEngine;

impl VerificationEngine {
    pub fn unverified(reason: &str) -> VerificationReport {
        VerificationReport {
            verified: false,
            summary: reason.to_string(),
            checks: Vec::new(),
        }
    }

    pub fn verify(
        db: &Database,
        tool_id: &str,
        action: &str,
        output: &Value,
    ) -> AuraResult<VerificationReport> {
        let mut checks = Vec::new();
        let verified = match (tool_id, action) {
            ("system.info", _) => {
                let valid = output.get("os").and_then(Value::as_str) == Some(std::env::consts::OS)
                    && output.get("arch").and_then(Value::as_str) == Some(std::env::consts::ARCH)
                    && output.get("family").and_then(Value::as_str) == Some(std::env::consts::FAMILY);
                checks.push("OS, architecture, and platform family fields are present.".into());
                valid
            }
            ("system.disk_usage", _) => {
                let drives = output.get("drives").and_then(Value::as_array);
                let valid = drives.is_some_and(|items| {
                    !items.is_empty()
                        && items.iter().all(|drive| {
                            let total = drive.get("totalBytes").and_then(Value::as_u64).unwrap_or(0);
                            let free = drive.get("freeBytes").and_then(Value::as_u64).unwrap_or(u64::MAX);
                            let available = drive.get("availableBytes").and_then(Value::as_u64).unwrap_or(u64::MAX);
                            drive.get("drive").and_then(Value::as_str).is_some_and(|s| !s.is_empty())
                                && total > 0 && free <= total && available <= total
                        })
                });
                checks.push("Drive identifiers and capacity values are internally consistent.".into());
                valid
            }
            ("tasks.manage", "list") => {
                let current = TaskEngine::list(db)?;
                let expected = current.iter().take(200).map(|task| task.id.as_str()).collect::<Vec<_>>();
                let listed = output.get("tasks").and_then(Value::as_array);
                let valid = listed.is_some_and(|items| {
                    let returned = items.iter()
                        .filter_map(|item| item.get("id").and_then(Value::as_str))
                        .collect::<Vec<_>>();
                    returned == expected
                });
                checks.push("Every returned task ID exists in the current SQLite task store.".into());
                valid
            }
            ("tasks.manage", "create") => {
                let id = output.get("id").and_then(Value::as_str);
                let current = TaskEngine::list(db)?;
                let valid = id.is_some_and(|id| current.iter().any(|task| task.id == id));
                checks.push("Created task was re-read from the SQLite task store.".into());
                valid
            }
            ("tasks.manage", "update_status") => {
                let id = output.get("id").and_then(Value::as_str);
                let status = output.get("status").and_then(Value::as_str);
                let current = TaskEngine::list(db)?;
                let valid = id.zip(status).is_some_and(|(id, status)| {
                    current.iter().any(|task| task.id == id && task.status == status)
                });
                checks.push("Updated task status was re-read from the SQLite task store.".into());
                valid
            }
            ("tasks.manage", "delete") => {
                let id = output.get("id").and_then(Value::as_str);
                let current = TaskEngine::list(db)?;
                let valid = id.is_some_and(|id| current.iter().all(|task| task.id != id));
                checks.push("Deleted task ID is absent from the SQLite task store.".into());
                valid
            }
            ("memory.manage", "list") => {
                let current = MemoryManager::list(db)?
                    .into_iter()
                    .filter(|memory| memory.approved)
                    .take(200)
                    .map(|memory| memory.id)
                    .collect::<Vec<_>>();
                let listed = output.get("memories").and_then(Value::as_array);
                let valid = listed.is_some_and(|items| {
                    let returned = items.iter()
                        .filter_map(|item| item.get("id").and_then(Value::as_str))
                        .collect::<Vec<_>>();
                    returned == current.iter().map(String::as_str).collect::<Vec<_>>()
                });
                checks.push("Returned memory IDs match the current SQLite memory store.".into());
                valid
            }
            _ => {
                checks.push("No verifier is registered for this tool action.".into());
                false
            }
        };

        Ok(VerificationReport {
            verified,
            summary: if verified {
                "Tool result verified against the current local state.".into()
            } else {
                "Tool result could not be verified against the current local state.".into()
            },
            checks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::permission_engine::AutonomyMode;
    use crate::modules::task_engine::TaskEngine;
    use serde_json::json;
    use std::path::PathBuf;

    fn database() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aura_verify_{}.db", uuid::Uuid::new_v4()));
        (Database::open_at(&path).expect("database"), path)
    }

    fn cleanup(path: &PathBuf) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn verifies_task_creation_against_persisted_state() {
        let (db, path) = database();
        let task = TaskEngine::create(&db, "Verified task", "", AutonomyMode::Ask).unwrap();
        let report = VerificationEngine::verify(
            &db, "tasks.manage", "create", &serde_json::to_value(task).unwrap()
        ).unwrap();
        assert!(report.verified);
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn rejects_fabricated_task_and_invalid_disk_usage_results() {
        let (db, path) = database();
        let fabricated = VerificationEngine::verify(
            &db, "tasks.manage", "create", &json!({"id":"not-in-database"})
        ).unwrap();
        assert!(!fabricated.verified);
        let invalid_disk = VerificationEngine::verify(
            &db, "system.disk_usage",
            "run",
            &json!({"drives":[{"drive":"C:\\","totalBytes":10,"freeBytes":20,"availableBytes":20}]})
        ).unwrap();
        assert!(!invalid_disk.verified);
        drop(db);
        cleanup(&path);
    }
}
