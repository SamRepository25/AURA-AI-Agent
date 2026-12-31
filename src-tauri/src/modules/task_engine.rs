use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};
use crate::modules::permission_engine::AutonomyMode;

const VALID_STATUSES: &[&str] = &[
    "pending",
    "awaiting_approval",
    "running",
    "completed",
    "failed",
    "cancelled",
];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TaskRecord {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub autonomy_mode: AutonomyMode,
    pub result_summary: Option<String>,
    pub created_at: String,
    pub updated_at: String,
}

pub struct TaskEngine;

impl TaskEngine {
    pub fn list(db: &Database) -> AuraResult<Vec<TaskRecord>> {
        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, title, description, status, autonomy_mode, result_summary, created_at, updated_at \
                 FROM tasks ORDER BY updated_at DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                let mode_str: String = r.get(4)?;
                Ok(TaskRecord {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    description: r.get(2)?,
                    status: r.get(3)?,
                    autonomy_mode: mode_str.parse().unwrap_or(AutonomyMode::Ask),
                    result_summary: r.get(5)?,
                    created_at: r.get(6)?,
                    updated_at: r.get(7)?,
                })
            })?;

            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn create(
        db: &Database,
        title: &str,
        description: &str,
        autonomy_mode: AutonomyMode,
    ) -> AuraResult<TaskRecord> {
        let clean_title = title.trim();
        if clean_title.is_empty() {
            return Err(AuraError::Validation("Task title cannot be empty.".into()));
        }
        if clean_title.len() > 160 {
            return Err(AuraError::Validation(
                "Task title exceeds maximum length (160 characters).".into(),
            ));
        }

        let clean_desc = description.trim();
        if clean_desc.len() > 4000 {
            return Err(AuraError::Validation(
                "Task description exceeds maximum length (4000 characters).".into(),
            ));
        }

        let now = Utc::now().to_rfc3339();
        let record = TaskRecord {
            id: Uuid::new_v4().to_string(),
            title: clean_title.to_string(),
            description: clean_desc.to_string(),
            status: "pending".into(),
            autonomy_mode,
            result_summary: None,
            created_at: now.clone(),
            updated_at: now,
        };

        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO tasks (id, title, description, status, autonomy_mode, result_summary, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, NULL, ?6, ?7)",
                params![
                    record.id,
                    record.title,
                    record.description,
                    record.status,
                    record.autonomy_mode.as_str(),
                    record.created_at,
                    record.updated_at
                ],
            )?;
            Ok(())
        })?;

        Ok(record)
    }

    pub fn update_status(db: &Database, id: &str, status: &str) -> AuraResult<()> {
        let clean_status = status.trim().to_ascii_lowercase();
        if !VALID_STATUSES.contains(&clean_status.as_str()) {
            return Err(AuraError::Validation(format!("Invalid task status: {status}")));
        }
        let now = Utc::now().to_rfc3339();
        db.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE tasks SET status = ?1, updated_at = ?2 WHERE id = ?3",
                params![clean_status, now, id],
            )?;
            if changed == 0 {
                return Err(AuraError::NotFound(format!("Task not found: {id}")));
            }
            Ok(())
        })
    }

    pub fn delete(db: &Database, id: &str) -> AuraResult<()> {
        db.with_conn(|conn| {
            let changed = conn.execute("DELETE FROM tasks WHERE id = ?1", [id])?;
            if changed == 0 {
                return Err(AuraError::NotFound(format!("Task not found: {id}")));
            }
            Ok(())
        })
    }
}
