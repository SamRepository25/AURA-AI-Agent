use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};
use tokio::sync::watch;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};
use crate::modules::model_manager::ModelManager;
use crate::modules::permission_engine::AutonomyMode;
use crate::modules::planner::{ExecutionPlan, Planner};
use crate::modules::tool_executor::{ExecutionStatus, ToolExecutionResult, ToolExecutor};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub state: &'static str,
    pub autonomy_mode: AutonomyMode,
    pub emergency_stop_active: bool,
    pub milestone: &'static str,
    pub active_modules: Vec<ModuleBoundaryStatus>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleBoundaryStatus {
    pub name: &'static str,
    pub status: &'static str,
    pub summary: &'static str,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum AgentRunStatus {
    Planned,
    Completed,
    AwaitingApproval,
    Cancelled,
    Halted,
    Failed,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStepResult {
    pub index: usize,
    pub tool_id: String,
    pub result: Option<ToolExecutionResult>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentRunResult {
    pub run_id: String,
    pub status: AgentRunStatus,
    pub plan: ExecutionPlan,
    pub step_results: Vec<AgentStepResult>,
    pub summary: String,
}

/// Agent Core owns the plan-to-execution lifecycle. LLM output is treated as
/// untrusted input and must pass Planner and ToolExecutor validation.
pub struct AgentCore;

impl AgentCore {
    pub fn status(autonomy_mode: AutonomyMode, emergency_stop_active: bool) -> AgentStatus {
        let state = if emergency_stop_active { "halted" } else { "idle" };
        AgentStatus {
            state,
            autonomy_mode,
            emergency_stop_active,
            milestone: "Milestone 3 — Local Computer Intelligence & Safe Actions",
            active_modules: vec![
                ModuleBoundaryStatus {
                    name: "Agent Core",
                    status: "implemented",
                    summary: "Coordinates local planning, permission-gated tool execution, verification, and cancellation.",
                },
                ModuleBoundaryStatus {
                    name: "Planner",
                    status: "implemented",
                    summary: "Creates bounded JSON plans with the local model and validates every proposed tool call in Rust.",
                },
                ModuleBoundaryStatus {
                    name: "Cancellation Registry",
                    status: "implemented",
                    summary: "Tracks active runs and signals cooperative cancellation, including emergency-stop cancellation.",
                },
                ModuleBoundaryStatus {
                    name: "Model Manager",
                    status: "implemented",
                    summary: "Local loopback Ollama detection, model listing, and bounded streaming chat active.",
                },
                ModuleBoundaryStatus {
                    name: "Tool Manager",
                    status: "implemented",
                    summary: "Registered safe tools, strict persisted permissions, and Rust-only execution dispatch active.",
                },
                ModuleBoundaryStatus {
                    name: "Permission Engine",
                    status: "implemented",
                    summary: "ASK/ASSIST/AUTONOMOUS policy engine enforced outside the LLM.",
                },
                ModuleBoundaryStatus {
                    name: "Memory Manager",
                    status: "implemented",
                    summary: "SQLite user-controlled CRUD for approved memories.",
                },
                ModuleBoundaryStatus {
                    name: "File Intelligence",
                    status: "implemented",
                    summary: "Authorised-root filename and text search, incremental metadata indexing, bounded document/PDF extraction, and preview-first approved single-file operations.",
                },
                ModuleBoundaryStatus {
                    name: "Windows Agent",
                    status: "partial",
                    summary: "Read-only OS metadata, RAM, battery, and raw CPU counters are available; detailed process and GPU telemetry remain unsupported.",
                },
                ModuleBoundaryStatus {
                    name: "Task Engine",
                    status: "implemented",
                    summary: "SQLite-backed task records and status transitions.",
                },
                ModuleBoundaryStatus {
                    name: "Verification Engine",
                    status: "implemented",
                    summary: "Tool results are checked against fresh SQLite state and validated system snapshots.",
                },
                ModuleBoundaryStatus {
                    name: "Activity Logger",
                    status: "implemented",
                    summary: "Persistent SQLite execution and security audit log.",
                },
            ],
        }
    }

    /// Generate and validate a plan, then execute it only when the selected
    /// autonomy mode permits execution. Approval-required steps pause the run;
    /// subsequent steps are never executed while approval is pending.
    pub async fn run<F>(
        db: &Database,
        model_manager: &ModelManager,
        endpoint: &str,
        model: &str,
        goal: &str,
        mode: AutonomyMode,
        emergency_stop: &AtomicBool,
        run_id: &str,
        cancel_rx: &mut watch::Receiver<bool>,
        mut on_delta: F,
    ) -> AuraResult<AgentRunResult>
    where
        F: FnMut(&str),
    {
        if emergency_stop.load(Ordering::SeqCst) {
            return Err(AuraError::EmergencyStop("Emergency stop is active.".into()));
        }
        if *cancel_rx.borrow() {
            return Err(AuraError::Cancelled);
        }

        let plan = Planner::create_plan(
            model_manager,
            endpoint,
            model,
            goal,
            cancel_rx,
            |delta| on_delta(delta),
        ).await?;

        if emergency_stop.load(Ordering::SeqCst) {
            return Ok(AgentRunResult {
                run_id: run_id.to_owned(),
                status: AgentRunStatus::Halted,
                plan,
                step_results: Vec::new(),
                summary: "Emergency stop halted the run before tool execution.".into(),
            });
        }
        if *cancel_rx.borrow() {
            return Ok(AgentRunResult {
                run_id: run_id.to_owned(),
                status: AgentRunStatus::Cancelled,
                plan,
                step_results: Vec::new(),
                summary: "Run cancelled before tool execution.".into(),
            });
        }

        if mode == AutonomyMode::Ask {
            return Ok(AgentRunResult {
                run_id: run_id.to_owned(),
                status: AgentRunStatus::Planned,
                plan,
                step_results: Vec::new(),
                summary: "Plan created. ASK mode does not execute tools.".into(),
            });
        }

        let mut step_results = Vec::new();
        for step in plan.steps.clone() {
            if emergency_stop.load(Ordering::SeqCst) {
                return Ok(AgentRunResult {
                    run_id: run_id.to_owned(),
                    status: AgentRunStatus::Halted,
                    plan,
                    step_results,
                    summary: "Emergency stop halted the run.".into(),
                });
            }
            if *cancel_rx.borrow() {
                return Ok(AgentRunResult {
                    run_id: run_id.to_owned(),
                    status: AgentRunStatus::Cancelled,
                    plan,
                    step_results,
                    summary: "Run cancelled before the next tool step.".into(),
                });
            }

            match ToolExecutor::execute_for_run(
                db,
                mode,
                emergency_stop.load(Ordering::SeqCst),
                &step.tool_id,
                &step.arguments,
                run_id,
                step.index as u32,
            ) {
                Ok(result) if result.status == ExecutionStatus::ApprovalRequired => {
                    step_results.push(AgentStepResult {
                        index: step.index,
                        tool_id: step.tool_id.clone(),
                        result: Some(result),
                        error: None,
                    });
                    return Ok(AgentRunResult {
                        run_id: run_id.to_owned(),
                        status: AgentRunStatus::AwaitingApproval,
                        plan,
                        step_results,
                        summary: "Execution paused. Explicit approval is required before this step can run.".into(),
                    });
                }
                Ok(result) => {
                    step_results.push(AgentStepResult {
                        index: step.index,
                        tool_id: step.tool_id.clone(),
                        result: Some(result),
                        error: None,
                    });
                }
                Err(error) => {
                    let status = if emergency_stop.load(Ordering::SeqCst) {
                        AgentRunStatus::Halted
                    } else {
                        AgentRunStatus::Failed
                    };
                    step_results.push(AgentStepResult {
                        index: step.index,
                        tool_id: step.tool_id.clone(),
                        result: None,
                        error: Some(error.to_string()),
                    });
                    return Ok(AgentRunResult {
                        run_id: run_id.to_owned(),
                        status,
                        plan,
                        step_results,
                        summary: "Execution stopped because a tool step failed or was denied.".into(),
                    });
                }
            }
        }

        Ok(AgentRunResult {
            run_id: run_id.to_owned(),
            status: AgentRunStatus::Completed,
            plan,
            step_results,
            summary: "All planned tool steps completed and passed verification.".into(),
        })
    }
    /// Continue a persisted plan only after its paused approval step has been
    /// consumed and recorded. Every remaining step is rechecked by ToolExecutor.
    pub fn resume_after_approval(
        db: &Database,
        previous: AgentRunResult,
        approved_step_index: usize,
        mode: AutonomyMode,
        emergency_stop: &AtomicBool,
        run_id: &str,
        cancel_rx: &mut watch::Receiver<bool>,
    ) -> AuraResult<AgentRunResult> {
        if emergency_stop.load(Ordering::SeqCst) { return Err(AuraError::EmergencyStop("Emergency stop is active.".into())); }
        if *cancel_rx.borrow() { return Err(AuraError::Cancelled); }
        if mode == AutonomyMode::Ask {
            return Err(AuraError::PermissionDenied("ASK mode cannot resume tool execution.".into()));
        }
        if previous.run_id != run_id || previous.status != AgentRunStatus::AwaitingApproval {
            return Err(AuraError::PermissionDenied("Stored run is not awaiting approval.".into()));
        }
        if previous.step_results.last().map(|step| step.index) != Some(approved_step_index) {
            return Err(AuraError::PermissionDenied("Only the current paused step may resume this run.".into()));
        }
        let approved = previous.step_results.iter().find(|step| step.index == approved_step_index)
            .ok_or_else(|| AuraError::PermissionDenied("Approved step is not part of the stored run.".into()))?;
        if approved.result.as_ref().map_or(true, |result| result.status != ExecutionStatus::Completed) {
            return Err(AuraError::PermissionDenied("Approved step execution has not been verified.".into()));
        }
        let plan = previous.plan.clone();
        let mut step_results = previous.step_results.clone();
        for step in plan.steps.iter().filter(|step| step.index > approved_step_index) {
            if emergency_stop.load(Ordering::SeqCst) {
                return Ok(AgentRunResult { run_id: run_id.to_owned(), status: AgentRunStatus::Halted, plan: plan.clone(), step_results, summary: "Emergency stop halted the resumed run.".into() });
            }
            if *cancel_rx.borrow() {
                return Ok(AgentRunResult { run_id: run_id.to_owned(), status: AgentRunStatus::Cancelled, plan: plan.clone(), step_results, summary: "Resumed run was cancelled before the next step.".into() });
            }
            match ToolExecutor::execute_for_run(db, mode, emergency_stop.load(Ordering::SeqCst), &step.tool_id, &step.arguments, run_id, step.index as u32) {
                Ok(result) if result.status == ExecutionStatus::ApprovalRequired => {
                    step_results.push(AgentStepResult { index: step.index, tool_id: step.tool_id.clone(), result: Some(result), error: None });
                    return Ok(AgentRunResult { run_id: run_id.to_owned(), status: AgentRunStatus::AwaitingApproval, plan: plan.clone(), step_results, summary: "Run paused again; another explicit approval is required.".into() });
                }
                Ok(result) => step_results.push(AgentStepResult { index: step.index, tool_id: step.tool_id.clone(), result: Some(result), error: None }),
                Err(error) => {
                    step_results.push(AgentStepResult { index: step.index, tool_id: step.tool_id.clone(), result: None, error: Some(error.to_string()) });
                    return Ok(AgentRunResult { run_id: run_id.to_owned(), status: AgentRunStatus::Failed, plan: plan.clone(), step_results, summary: "Resumed run stopped because a tool step failed or was denied.".into() });
                }
            }
        }
        Ok(AgentRunResult { run_id: run_id.to_owned(), status: AgentRunStatus::Completed, plan, step_results, summary: "All remaining planned steps completed and passed verification.".into() })
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_reports_planner_and_cancellation_as_implemented() {
        let status = AgentCore::status(AutonomyMode::Ask, false);
        assert_eq!(status.state, "idle");
        assert!(status.active_modules.iter().any(|module| module.name == "Planner" && module.status == "implemented"));
        assert!(status.active_modules.iter().any(|module| module.name == "Cancellation Registry" && module.status == "implemented"));
    }

    #[test]
    fn emergency_stop_blocks_resuming_before_any_remaining_step() {
        let previous = AgentRunResult {
            run_id: "run-1".into(),
            status: AgentRunStatus::AwaitingApproval,
            plan: ExecutionPlan {
                goal: "Inspect system".into(),
                steps: Vec::new(),
                rationale: "Read-only inspection.".into(),
            },
            step_results: Vec::new(),
            summary: "Paused for approval.".into(),
        };
        let path = std::env::temp_dir().join(format!("aura_stop_{}.db", uuid::Uuid::new_v4()));
        let db = Database::open_at(&path).unwrap();
        let emergency_stop = AtomicBool::new(true);
        let (_sender, mut cancel_rx) = watch::channel(false);

        let result = AgentCore::resume_after_approval(
            &db, previous, 0, AutonomyMode::Assist, &emergency_stop, "run-1", &mut cancel_rx,
        );

        assert!(matches!(result, Err(crate::error::AuraError::EmergencyStop(_))));
        drop(db);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }
}
