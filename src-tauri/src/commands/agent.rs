use serde::Serialize;
use tauri::{ipc::Channel, State};

use crate::error::AuraError;
use crate::modules::agent_core::AgentCore;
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
