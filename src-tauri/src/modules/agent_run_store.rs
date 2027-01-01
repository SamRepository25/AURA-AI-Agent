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
    pub last_executed_approval_id: Option<String>,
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
                "SELECT id, goal, model_name, autonomy_mode, status, result_json, created_at, updated_at,
                 (SELECT id FROM approvals WHERE run_id=agent_runs.id AND status='executed' ORDER BY resolved_at DESC LIMIT 1)
                 FROM agent_runs WHERE id=?1",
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
                        last_executed_approval_id: row.get(8)?,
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
    pub fn claim_resume(db: &Database, run_id: &str, approval_id: &str) -> AuraResult<()> {
        let now = Utc::now().to_rfc3339();
        db.with_conn(|conn| {
            let changed = conn.execute(
                "INSERT OR IGNORE INTO agent_resume_claims (approval_id, run_id, claimed_at)
                 SELECT ?1, ?2, ?3 WHERE EXISTS (
                    SELECT 1 FROM agent_runs WHERE id=?2 AND status='awaiting_approval'
                 )",
                params![approval_id, run_id, now],
            )?;
            if changed != 1 {
                return Err(AuraError::PermissionDenied("This approval has already been used to resume a run, or the run is not paused.".into()));
            }
            Ok(())
        })
    }

    pub fn record_approved_step(
        db: &Database,
        approval: &crate::modules::approval_manager::Approval,
        execution: crate::modules::tool_executor::ToolExecutionResult,
    ) -> AuraResult<StoredAgentRun> {
        if approval.status != crate::modules::approval_manager::ApprovalStatus::Executed {
            return Err(AuraError::PermissionDenied("Approval must be consumed before recording execution.".into()));
        }
        let run_id = approval.run_id.as_deref().ok_or_else(|| AuraError::Validation("Approval is not attached to an agent run.".into()))?;
        let mut stored = Self::get(db, run_id)?;
        if stored.status != "awaiting_approval" || execution.status != crate::modules::tool_executor::ExecutionStatus::Completed {
            return Err(AuraError::PermissionDenied("Agent run is not ready to continue.".into()));
        }
        let planned = stored.result.plan.steps.iter()
            .find(|step| step.index == approval.step_index as usize && step.tool_id == approval.tool_id)
            .ok_or_else(|| AuraError::PermissionDenied("Approval does not match a paused plan step.".into()))?;
        if serde_json::to_string(&planned.arguments)? != approval.args_json {
            return Err(AuraError::PermissionDenied("Approval arguments differ from the persisted plan.".into()));
        }
        if stored.result.step_results.last().map(|step| step.index) != Some(approval.step_index as usize) {
            return Err(AuraError::PermissionDenied("Approval is not for the current paused step.".into()));
        }
        let step = stored.result.step_results.iter_mut()
            .find(|step| step.index == approval.step_index as usize && step.tool_id == approval.tool_id)
            .ok_or_else(|| AuraError::PermissionDenied("Approval does not match a paused plan result.".into()))?;
        if step.result.as_ref().map_or(true, |result| result.status != crate::modules::tool_executor::ExecutionStatus::ApprovalRequired) {
            return Err(AuraError::PermissionDenied("Plan step is not awaiting approval.".into()));
        }
        step.result = Some(execution);
        step.error = None;
        Self::save(db, &stored.goal, &stored.model_name, stored.autonomy_mode, &stored.result)?;
        stored = Self::get(db, run_id)?;
        Ok(stored)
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


#[cfg(test)]
mod tests {
    use super::*;
    use crate::modules::agent_core::AgentRunStatus;
    use crate::modules::planner::ExecutionPlan;
    use std::path::PathBuf;

    fn fixture(status: AgentRunStatus) -> (Database, PathBuf, AgentRunResult) {
        let path = std::env::temp_dir().join(format!("aura_run_store_{}.db", uuid::Uuid::new_v4()));
        let db = Database::open_at(&path).unwrap();
        let result = AgentRunResult {
            run_id: uuid::Uuid::new_v4().to_string(),
            status,
            plan: ExecutionPlan { goal: "Inspect system".into(), steps: Vec::new(), rationale: "Read-only".into() },
            step_results: Vec::new(),
            summary: "Persisted test run".into(),
        };
        (db, path, result)
    }

    fn cleanup(path: &PathBuf) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn persists_and_reloads_run_snapshot() {
        let (db, path, result) = fixture(AgentRunStatus::AwaitingApproval);
        AgentRunStore::save(&db, "Inspect system", "qwen3:4b", AutonomyMode::Assist, &result).unwrap();
        let stored = AgentRunStore::get(&db, &result.run_id).unwrap();
        assert_eq!(stored.result.run_id, result.run_id);
        assert_eq!(stored.status, "awaiting_approval");
        assert_eq!(AgentRunStore::list_recoverable(&db, 10).unwrap().len(), 1);
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn resume_approval_claim_is_single_use() {
        let (db, path, result) = fixture(AgentRunStatus::AwaitingApproval);
        AgentRunStore::save(&db, "Inspect system", "qwen3:4b", AutonomyMode::Assist, &result).unwrap();
        let approval_id = uuid::Uuid::new_v4().to_string();
        AgentRunStore::claim_resume(&db, &result.run_id, &approval_id).unwrap();
        assert!(AgentRunStore::claim_resume(&db, &result.run_id, &approval_id).is_err());
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn persists_terminal_failure_for_post_restart_diagnostics() {
        let (db, path, mut result) = fixture(AgentRunStatus::Failed);
        result.summary = "Local model returned an invalid execution plan.".into();
        AgentRunStore::save(&db, "Inspect system", "qwen3:4b", AutonomyMode::Assist, &result).unwrap();

        let stored = AgentRunStore::get(&db, &result.run_id).unwrap();
        assert_eq!(stored.status, "failed");
        assert_eq!(stored.result.status, AgentRunStatus::Failed);
        assert_eq!(stored.result.summary, "Local model returned an invalid execution plan.");
        assert!(AgentRunStore::list_recoverable(&db, 10).unwrap().is_empty());

        drop(db);
        cleanup(&path);
    }
}
