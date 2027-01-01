use serde::Serialize;
use tauri::{ipc::Channel, State};

use crate::error::AuraError;
use crate::modules::agent_core::{AgentCore, AgentRunResult, AgentRunStatus};
use crate::modules::planner::ExecutionPlan;
use crate::modules::agent_run_store::{AgentRunStore, StoredAgentRun};
use crate::modules::approval_manager::{Approval, ApprovalManager};
use crate::modules::file_operations::FileOperationManager;
use crate::modules::tool_executor::{ExecutionStatus, ToolExecutionResult, ToolExecutor};
use crate::modules::permission_engine::AutonomyMode;
use crate::state::AppState;

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", rename_all_fields = "camelCase")]
pub enum AgentEvent {
    Started { run_id: String },
    Delta { text: String },
    Completed { result: crate::modules::agent_core::AgentRunResult },
    Failed { message: String },
}

#[tauri::command]
pub async fn run_agent(
    goal: String,
    on_event: Channel<AgentEvent>,
    state: State<'_, AppState>,
) -> Result<crate::modules::agent_core::AgentRunResult, String> {
    let raw_goal = goal.trim();
    if raw_goal.is_empty() || raw_goal.len() > 4_000
        || raw_goal.chars().any(|ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
    {
        return Err(AuraError::Validation("Goal must contain 1–4,000 bytes of text.".into()).into());
    }
    // Planner prompts are plain text; normalize line breaks/tabs before strict plan validation.
    let goal = raw_goal.split_whitespace().collect::<Vec<_>>().join(" ");
    if state.is_emergency_stopped() {
        return Err(AuraError::EmergencyStop("Emergency stop is active.".into()).into());
    }

    let endpoint = state.get_setting("ollama_endpoint", "http://127.0.0.1:11434").map_err(String::from)?;
    let model = state.get_setting("selected_model", "").map_err(String::from)?;
    if model.trim().is_empty() {
        return Err(AuraError::ModelNotSelected.into());
    }
    let mode = state.active_autonomy_mode();
    let (run_id, mut cancel_rx) = state.cancellation_registry.register().map_err(String::from)?;
    let _ = on_event.send(AgentEvent::Started { run_id: run_id.clone() });

    let result = AgentCore::run(
        &state.db,
        &state.model_manager,
        &endpoint,
        &model,
        &goal,
        mode,
        &state.emergency_stop,
        &run_id,
        &mut cancel_rx,
        |delta| {
            let _ = on_event.send(AgentEvent::Delta { text: delta.to_owned() });
        },
    ).await;

    let _ = state.cancellation_registry.finish(&run_id);
    match result {
        Ok(result) => {
            AgentRunStore::save(&state.db, &goal, &model, mode, &result).map_err(String::from)?;
            let _ = on_event.send(AgentEvent::Completed { result: result.clone() });
            Ok(result)
        }
        Err(error) => {
            let message = error.to_string();
            let status = match &error {
                AuraError::EmergencyStop(_) => AgentRunStatus::Halted,
                AuraError::Cancelled if state.is_emergency_stopped() => AgentRunStatus::Halted,
                AuraError::Cancelled => AgentRunStatus::Cancelled,
                _ => AgentRunStatus::Failed,
            };
            // Persist terminal outcomes so failed/cancelled runs remain
            // inspectable after the application restarts.
            let terminal_result = AgentRunResult {
                run_id: run_id.clone(),
                status,
                plan: ExecutionPlan {
                    goal: goal.clone(),
                    steps: Vec::new(),
                    rationale: "The run ended before a validated execution plan was available.".into(),
                },
                step_results: Vec::new(),
                summary: format!("Run terminated before a validated plan was available: {message}"),
            };
            if let Err(persist_error) = AgentRunStore::save(&state.db, &goal, &model, mode, &terminal_result) {
                let combined = format!("{message}; additionally failed to persist the run outcome: {persist_error}");
                let _ = on_event.send(AgentEvent::Failed { message: combined.clone() });
                return Err(combined);
            }
            let _ = on_event.send(AgentEvent::Failed { message: message.clone() });
            Err(message)
        }
    }
}

#[tauri::command]
pub fn cancel_agent_run(run_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state.cancellation_registry.cancel(&run_id).map_err(String::from)
}

#[tauri::command]
pub fn get_agent_mode(state: State<'_, AppState>) -> AutonomyMode {
    state.active_autonomy_mode()
}

#[tauri::command]
pub fn list_pending_approvals(state: State<'_, AppState>) -> Result<Vec<Approval>, String> {
    ApprovalManager::expire_pending(&state.db).map_err(String::from)?;
    ApprovalManager::list_pending(&state.db, 100).map_err(String::from)
}

#[tauri::command]
pub fn approve_tool_request(approval_id: String, state: State<'_, AppState>) -> Result<Approval, String> {
    if state.is_emergency_stopped() {
        return Err(AuraError::EmergencyStop("Reset emergency stop before resolving approvals.".into()).into());
    }
    ApprovalManager::approve(&state.db, &approval_id).map_err(String::from)
}

#[tauri::command]
pub fn reject_tool_request(approval_id: String, state: State<'_, AppState>) -> Result<Approval, String> {
    ApprovalManager::reject(&state.db, &approval_id).map_err(String::from)
}

#[tauri::command]
pub fn execute_approved_tool(approval_id: String, state: State<'_, AppState>) -> Result<ToolExecutionResult, String> {
    if state.is_emergency_stopped() {
        return Err(AuraError::EmergencyStop("Emergency stop is active.".into()).into());
    }
    let approval = ApprovalManager::get(&state.db, &approval_id).map_err(String::from)?;
    let arguments: serde_json::Value = serde_json::from_str(&approval.args_json)
        .map_err(|_| AuraError::Validation("Stored approval arguments are invalid.".into()).to_string())?;
    if approval.tool_id == "files.organize" {
        let file_result = FileOperationManager::execute_approved(
            &state.db,
            state.active_autonomy_mode(),
            state.is_emergency_stopped(),
            &approval.id,
        ).map_err(String::from)?;
        let consumed = ApprovalManager::get(&state.db, &approval.id).map_err(String::from)?;
        return Ok(ToolExecutionResult {
            tool_id: "files.organize".into(),
            status: ExecutionStatus::Completed,
            output: Some(serde_json::to_value(file_result).map_err(|error| error.to_string())?),
            approval: Some(consumed),
            verification: None,
        });
    }
    if let Some(run_id) = approval.run_id.as_deref() {
        match AgentRunStore::get(&state.db, run_id) {
            Ok(stored) => {
                if stored.result.status != crate::modules::agent_core::AgentRunStatus::AwaitingApproval
                    || stored.result.step_results.last().map(|step| step.index) != Some(approval.step_index as usize)
                {
                    return Err(AuraError::PermissionDenied("Approval is not for the current paused run step.".into()).into());
                }
                let planned = stored.result.plan.steps.iter()
                    .find(|step| step.index == approval.step_index as usize && step.tool_id == approval.tool_id)
                    .ok_or_else(|| AuraError::PermissionDenied("Approval does not match a persisted plan step.".into()).to_string())?;
                if serde_json::to_string(&planned.arguments).map_err(|error| error.to_string())? != approval.args_json {
                    return Err(AuraError::PermissionDenied("Approval arguments differ from the persisted plan.".into()).into());
                }
            }
            Err(AuraError::NotFound(_)) => {}
            Err(error) => return Err(String::from(error)),
        }
    }
    let result = ToolExecutor::execute(
        &state.db,
        state.active_autonomy_mode(),
        state.is_emergency_stopped(),
        &approval.tool_id,
        &arguments,
        Some(&approval.id),
    ).map_err(String::from)?;
    if let Some(run_id) = approval.run_id.as_deref() {
        if approval.tool_id != "files.organize" && AgentRunStore::get(&state.db, run_id).is_ok() {
            let consumed = ApprovalManager::get(&state.db, &approval.id).map_err(String::from)?;
            AgentRunStore::record_approved_step(&state.db, &consumed, result.clone()).map_err(String::from)?;
        }
    }
    Ok(result)
}


#[tauri::command]
pub fn list_recoverable_agent_runs(state: State<'_, AppState>) -> Result<Vec<StoredAgentRun>, String> {
    AgentRunStore::list_recoverable(&state.db, 50).map_err(String::from)
}

#[tauri::command]
pub fn get_stored_agent_run(run_id: String, state: State<'_, AppState>) -> Result<StoredAgentRun, String> {
    AgentRunStore::get(&state.db, &run_id).map_err(String::from)
}


#[tauri::command]
pub fn resume_agent_run(run_id: String, approval_id: String, state: State<'_, AppState>) -> Result<AgentRunResult, String> {
    if state.is_emergency_stopped() {
        return Err(AuraError::EmergencyStop("Emergency stop is active.".into()).into());
    }
    let approval = ApprovalManager::get(&state.db, &approval_id).map_err(String::from)?;
    if approval.status != crate::modules::approval_manager::ApprovalStatus::Executed
        || approval.run_id.as_deref() != Some(run_id.as_str())
    {
        return Err(AuraError::PermissionDenied("A consumed approval from this exact run is required.".into()).into());
    }
    let current_mode = state.active_autonomy_mode();
    if current_mode == AutonomyMode::Ask {
        return Err(AuraError::PermissionDenied("ASK mode cannot resume tool execution.".into()).into());
    }
    let stored = AgentRunStore::get(&state.db, &run_id).map_err(String::from)?;
    if stored.status != "awaiting_approval" {
        return Err(AuraError::PermissionDenied("This agent run is not awaiting approval.".into()).into());
    }
    let mut cancel_rx = state.cancellation_registry.register_existing(&run_id).map_err(String::from)?;
    if let Err(error) = AgentRunStore::claim_resume(&state.db, &run_id, &approval_id) {
        let _ = state.cancellation_registry.finish(&run_id);
        return Err(String::from(error));
    }
    let resumed = AgentCore::resume_after_approval(
        &state.db,
        stored.result,
        approval.step_index as usize,
        current_mode,
        &state.emergency_stop,
        &run_id,
        &mut cancel_rx,
    );
    let _ = state.cancellation_registry.finish(&run_id);
    let result = resumed.map_err(String::from)?;
    AgentRunStore::save(&state.db, &stored.goal, &stored.model_name, current_mode, &result).map_err(String::from)?;
    Ok(result)
}
