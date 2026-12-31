use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::Database;
use crate::error::AuraResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ActivityEntry {
    pub id: String,
    pub module: String,
    pub action: String,
    pub severity: String,
    pub outcome: String,
    pub details: String,
    pub created_at: String,
}

pub struct ActivityLogger;

impl ActivityLogger {
    pub fn record(
        db: &Database,
        module: &str,
        action: &str,
        severity: &str,
        outcome: &str,
        details: &str,
    ) -> AuraResult<ActivityEntry> {
        let entry = ActivityEntry {
            id: Uuid::new_v4().to_string(),
            module: module.to_string(),
            action: action.to_string(),
            severity: severity.to_string(),
            outcome: outcome.to_string(),
            details: details.to_string(),
            created_at: Utc::now().to_rfc3339(),
        };

        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO activity_log (id, module, action, severity, outcome, details, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    entry.id,
                    entry.module,
                    entry.action,
                    entry.severity,
                    entry.outcome,
                    entry.details,
                    entry.created_at
                ],
            )?;
            Ok(())
        })?;

        Ok(entry)
    }

    pub fn list_recent(db: &Database, limit: usize) -> AuraResult<Vec<ActivityEntry>> {
        let capped = limit.clamp(1, 200) as i64;
        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, module, action, severity, outcome, details, created_at \
                 FROM activity_log ORDER BY created_at DESC LIMIT ?1",
            )?;
            let rows = stmt.query_map([capped], |r| {
                Ok(ActivityEntry {
                    id: r.get(0)?,
                    module: r.get(1)?,
                    action: r.get(2)?,
                    severity: r.get(3)?,
                    outcome: r.get(4)?,
                    details: r.get(5)?,
                    created_at: r.get(6)?,
                })
            })?;

            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }
}
