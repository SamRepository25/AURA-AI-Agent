use serde::Serialize;
use tauri::{ipc::Channel, State};

use crate::error::AuraError;
use crate::modules::agent_core::AgentCore;
use crate::modules::agent_run_store::{AgentRunStore, StoredAgentRun};
use crate::modules::approval_manager::{Approval, ApprovalManager};
use crate::modules::tool_executor::{ToolExecutionResult, ToolExecutor};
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
    let goal = goal.trim();
    if goal.is_empty() || goal.len() > 4_000 || goal.chars().any(char::is_control) {
        return Err(AuraError::Validation("Goal must contain 1–4,000 non-control bytes.".into()).into());
    }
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
        goal,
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
            AgentRunStore::save(&state.db, goal, &model, mode, &result).map_err(String::from)?;
            let _ = on_event.send(AgentEvent::Completed { result: result.clone() });
            Ok(result)
        }
        Err(error) => {
            let message = error.to_string();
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
    ToolExecutor::execute(
        &state.db,
        state.active_autonomy_mode(),
        state.is_emergency_stopped(),
        &approval.tool_id,
        &arguments,
        Some(&approval.id),
    ).map_err(String::from)
}


#[tauri::command]
pub fn list_recoverable_agent_runs(state: State<'_, AppState>) -> Result<Vec<StoredAgentRun>, String> {
    AgentRunStore::list_recoverable(&state.db, 50).map_err(String::from)
}

#[tauri::command]
pub fn get_stored_agent_run(run_id: String, state: State<'_, AppState>) -> Result<StoredAgentRun, String> {
    AgentRunStore::get(&state.db, &run_id).map_err(String::from)
}
