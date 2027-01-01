use chrono::Utc;
use rusqlite::params;
use serde::Serialize;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};
use crate::modules::agent_core::AgentRunResult;
use crate::modules::permission_engine::AutonomyMode;

const MAX_RUN_RESULT_BYTES: usize = 4 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAgentRun {
    pub run_id: String,
    pub goal: String,
    pub model_name: String,
    pub autonomy_mode: AutonomyMode,
    pub status: String,
    pub result: AgentRunResult,
    pub created_at: String,
    pub updated_at: String,
}

pub struct AgentRunStore;

impl AgentRunStore {
    pub fn save(db: &Database, goal: &str, model: &str, mode: AutonomyMode, result: &AgentRunResult) -> AuraResult<()> {
        if goal.trim().is_empty() || goal.len() > 4000 || model.len() > 256 {
            return Err(AuraError::Validation("Invalid agent run metadata.".into()));
        }
        let result_json = serde_json::to_string(result)?;
        if result_json.len() > MAX_RUN_RESULT_BYTES {
            return Err(AuraError::Validation("Agent run snapshot exceeds the 4 MiB limit.".into()));
        }
        let now = Utc::now().to_rfc3339();
        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO agent_runs (id, goal, model_name, autonomy_mode, status, result_json, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?7)
                 ON CONFLICT(id) DO UPDATE SET status=excluded.status, result_json=excluded.result_json, updated_at=excluded.updated_at",
                params![result.run_id, goal.trim(), model, mode.as_str(), status_name(result), result_json, now],
            )?;
            Ok(())
        })
    }

    pub fn get(db: &Database, run_id: &str) -> AuraResult<StoredAgentRun> {
        db.with_conn(|conn| {
            conn.query_row(
                "SELECT id, goal, model_name, autonomy_mode, status, result_json, created_at, updated_at FROM agent_runs WHERE id=?1",
                [run_id],
                |row| {
                    let mode_text: String = row.get(3)?;
                    let result_text: String = row.get(5)?;
                    let mode = mode_text.parse::<AutonomyMode>().map_err(|_| rusqlite::Error::InvalidQuery)?;
                    let result: AgentRunResult = serde_json::from_str(&result_text).map_err(|_| rusqlite::Error::InvalidQuery)?;
                    if result.run_id != run_id { return Err(rusqlite::Error::InvalidQuery); }
                    Ok(StoredAgentRun {
                        run_id: row.get(0)?, goal: row.get(1)?, model_name: row.get(2)?,
                        autonomy_mode: mode, status: row.get(4)?, result,
                        created_at: row.get(6)?, updated_at: row.get(7)?,
                    })
                },
            ).map_err(|error| match error {
                rusqlite::Error::QueryReturnedNoRows => AuraError::NotFound("Agent run not found.".into()),
                other => AuraError::Database(other),
            })
        })
    }

    pub fn list_recoverable(db: &Database, limit: usize) -> AuraResult<Vec<StoredAgentRun>> {
        if !(1..=100).contains(&limit) {
            return Err(AuraError::Validation("Run history limit must be between 1 and 100.".into()));
        }
        let ids = db.with_conn(|conn| {
            let mut statement = conn.prepare(
                "SELECT id FROM agent_runs WHERE status IN ('awaiting_approval','planned') ORDER BY updated_at DESC LIMIT ?1"
            )?;
            let rows = statement.query_map([limit as i64], |row| row.get::<_, String>(0))?;
            rows.collect::<Result<Vec<_>, _>>().map_err(AuraError::from)
        })?;
        ids.iter().map(|id| Self::get(db, id)).collect()
    }
}

fn status_name(result: &AgentRunResult) -> &'static str {
    match result.status {
        crate::modules::agent_core::AgentRunStatus::Planned => "planned",
        crate::modules::agent_core::AgentRunStatus::Completed => "completed",
        crate::modules::agent_core::AgentRunStatus::AwaitingApproval => "awaiting_approval",
        crate::modules::agent_core::AgentRunStatus::Cancelled => "cancelled",
        crate::modules::agent_core::AgentRunStatus::Halted => "halted",
        crate::modules::agent_core::AgentRunStatus::Failed => "failed",
    }
}
