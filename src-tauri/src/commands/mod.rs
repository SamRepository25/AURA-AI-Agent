pub mod agent;
pub mod chat;
use serde::{Deserialize, Serialize};
use tauri::State;

use crate::error::AuraError;
use crate::modules::activity_logger::{ActivityEntry, ActivityLogger};
use crate::modules::agent_core::{AgentCore, AgentStatus};
use crate::modules::document_extractor::{DocumentExtractor, DocumentText};
use crate::modules::file_intelligence::{AuthorizedPath, FileIntelligence};
use crate::modules::file_operations::{
    FileOperationManager, FileOperationPreview, FileOperationResult,
};
use crate::modules::memory_manager::{MemoryManager, MemoryRecord};
use crate::modules::model_manager::{ModelManager, OllamaStatus};
use crate::modules::permission_engine::AutonomyMode;
use crate::modules::task_engine::{TaskEngine, TaskRecord};
use crate::modules::tool_manager::{ToolManager, ToolRegistryEntry};
use crate::modules::windows_agent::{
    resource_snapshot, ResourceSnapshot, SystemSnapshot, WindowsAgent,
};
use crate::state::AppState;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    pub autonomy_mode: AutonomyMode,
    pub ollama_endpoint: String,
    pub selected_model: String,
    pub confirm_destructive: bool,
    pub db_path: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSnapshot {
    pub agent: AgentStatus,
    pub settings: AppSettings,
    pub ollama: OllamaStatus,
    pub system: SystemSnapshot,
    pub active_tasks_count: usize,
    pub pending_approvals_count: usize,
    pub memory_count: usize,
    pub authorized_paths_count: usize,
    pub recent_activity: Vec<ActivityEntry>,
}

pub(super) fn read_chat_settings(state: &AppState) -> Result<(String, String), String> {
    let endpoint = state
        .get_setting("ollama_endpoint", "http://127.0.0.1:11434")
        .map_err(String::from)?;
    let model = state
        .get_setting("selected_model", "")
        .map_err(String::from)?;
    Ok((endpoint, model))
}

fn read_settings(state: &AppState) -> Result<AppSettings, String> {
    let autonomy_mode = state.active_autonomy_mode();
    let ollama_endpoint = state
        .get_setting("ollama_endpoint", "http://127.0.0.1:11434")
        .map_err(String::from)?;
    let selected_model = state
        .get_setting("selected_model", "")
        .map_err(String::from)?;
    let confirm_destructive = state
        .get_setting("confirm_destructive", "true")
        .map_err(String::from)?
        != "false";

    Ok(AppSettings {
        autonomy_mode,
        ollama_endpoint,
        selected_model,
        confirm_destructive,
        db_path: state.db.path().to_string_lossy().to_string(),
    })
}

#[tauri::command]
pub async fn get_dashboard_snapshot(
    state: State<'_, AppState>,
) -> Result<DashboardSnapshot, String> {
    let settings = read_settings(&state)?;
    let ollama = state
        .model_manager
        .check_status(&settings.ollama_endpoint)
        .await;
    let agent = AgentCore::status(settings.autonomy_mode, state.is_emergency_stopped());

    let data_dir = state
        .db
        .path()
        .parent()
        .map(|p| p.to_string_lossy().to_string())
        .unwrap_or_default();
    let system = WindowsAgent::snapshot(&data_dir, &settings.db_path);

    let tasks = TaskEngine::list(&state.db).map_err(String::from)?;
    let active_tasks_count = tasks
        .iter()
        .filter(|t| {
            matches!(
                t.status.as_str(),
                "pending" | "running" | "awaiting_approval"
            )
        })
        .count();
    let pending_approvals_count = tasks
        .iter()
        .filter(|t| t.status == "awaiting_approval")
        .count();

    let memory_count = MemoryManager::list(&state.db).map_err(String::from)?.len();
    let authorized_paths_count = FileIntelligence::list_authorized_paths(&state.db)
        .map_err(String::from)?
        .len();
    let recent_activity = ActivityLogger::list_recent(&state.db, 10).map_err(String::from)?;

    Ok(DashboardSnapshot {
        agent,
        settings,
        ollama,
        system,
        active_tasks_count,
        pending_approvals_count,
        memory_count,
        authorized_paths_count,
        recent_activity,
    })
}

#[tauri::command]
pub fn get_system_resources() -> ResourceSnapshot {
    resource_snapshot()
}

#[tauri::command]
pub async fn check_ollama_status(
    endpoint: Option<String>,
    state: State<'_, AppState>,
) -> Result<OllamaStatus, String> {
    let url = match endpoint {
        Some(e) if !e.trim().is_empty() => e,
        _ => state
            .get_setting("ollama_endpoint", "http://127.0.0.1:11434")
            .map_err(String::from)?,
    };
    Ok(state.model_manager.check_status(&url).await)
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    read_settings(&state)
}

#[tauri::command]
pub fn update_settings(
    autonomy_mode: AutonomyMode,
    ollama_endpoint: String,
    selected_model: String,
    confirm_destructive: bool,
    state: State<'_, AppState>,
) -> Result<AppSettings, String> {
    let validated_url =
        ModelManager::validate_local_endpoint(&ollama_endpoint).map_err(String::from)?;

    state
        .set_setting("autonomy_mode", autonomy_mode.as_str())
        .map_err(String::from)?;
    state
        .set_setting("ollama_endpoint", &validated_url)
        .map_err(String::from)?;
    state
        .set_setting("selected_model", selected_model.trim())
        .map_err(String::from)?;
    state
        .set_setting(
            "confirm_destructive",
            if confirm_destructive { "true" } else { "false" },
        )
        .map_err(String::from)?;

    let _ = ActivityLogger::record(
        &state.db,
        "Settings",
        "settings.updated",
        "info",
        "success",
        &format!(
            "Mode={}, endpoint={}, model={}",
            autonomy_mode.as_str(),
            validated_url,
            if selected_model.trim().is_empty() {
                "(none)"
            } else {
                selected_model.trim()
            }
        ),
    );

    read_settings(&state)
}

#[tauri::command]
pub fn set_emergency_stop(active: bool, state: State<'_, AppState>) -> Result<bool, String> {
    state.set_emergency_stop(active);
    let _ = ActivityLogger::record(
        &state.db,
        "Permission Engine",
        if active {
            "emergency_stop.engaged"
        } else {
            "emergency_stop.reset"
        },
        "security",
        "success",
        if active {
            "Emergency stop engaged by user. All tool execution is blocked."
        } else {
            "Emergency stop reset by user."
        },
    );
    Ok(active)
}

#[tauri::command]
pub fn list_activity(
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<ActivityEntry>, String> {
    ActivityLogger::list_recent(&state.db, limit.unwrap_or(50)).map_err(String::from)
}

#[tauri::command]
pub fn list_memories(state: State<'_, AppState>) -> Result<Vec<MemoryRecord>, String> {
    MemoryManager::list(&state.db).map_err(String::from)
}

#[tauri::command]
pub fn create_memory(
    category: String,
    content: String,
    state: State<'_, AppState>,
) -> Result<MemoryRecord, String> {
    let record = MemoryManager::create(&state.db, &category, &content).map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "Memory Manager",
        "memory.created",
        "info",
        "success",
        &format!("Saved {} memory record.", record.category),
    );
    Ok(record)
}

#[tauri::command]
pub fn update_memory(
    id: String,
    category: String,
    content: String,
    approved: bool,
    state: State<'_, AppState>,
) -> Result<MemoryRecord, String> {
    let record = MemoryManager::update(&state.db, &id, &category, &content, approved)
        .map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "Memory Manager",
        "memory.updated",
        "info",
        "success",
        &format!(
            "Updated memory {} (approved={}).",
            record.id, record.approved
        ),
    );
    Ok(record)
}

#[tauri::command]
pub fn delete_memory(id: String, state: State<'_, AppState>) -> Result<(), String> {
    MemoryManager::delete(&state.db, &id).map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "Memory Manager",
        "memory.deleted",
        "info",
        "success",
        &format!("Deleted memory {id}."),
    );
    Ok(())
}

#[tauri::command]
pub fn list_tasks(state: State<'_, AppState>) -> Result<Vec<TaskRecord>, String> {
    TaskEngine::list(&state.db).map_err(String::from)
}

#[tauri::command]
pub fn create_task(
    title: String,
    description: String,
    state: State<'_, AppState>,
) -> Result<TaskRecord, String> {
    let mode = state.active_autonomy_mode();
    let record = TaskEngine::create(&state.db, &title, &description, mode).map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "Task Engine",
        "task.created",
        "info",
        "success",
        &format!("Created task '{}' ({}).", record.title, mode.as_str()),
    );
    Ok(record)
}

#[tauri::command]
pub fn update_task_status(
    id: String,
    status: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    TaskEngine::update_status(&state.db, &id, &status).map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "Task Engine",
        "task.status_changed",
        "info",
        "success",
        &format!("Task {id} -> {status}."),
    );
    Ok(())
}

#[tauri::command]
pub fn delete_task(id: String, state: State<'_, AppState>) -> Result<(), String> {
    TaskEngine::delete(&state.db, &id).map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "Task Engine",
        "task.deleted",
        "info",
        "success",
        &format!("Deleted task {id}."),
    );
    Ok(())
}

#[tauri::command]
pub fn list_tools(state: State<'_, AppState>) -> Result<Vec<ToolRegistryEntry>, String> {
    ToolManager::list_with_permissions(&state.db).map_err(String::from)
}

#[tauri::command]
pub fn update_tool_permission(
    tool_id: String,
    enabled: bool,
    requires_approval: bool,
    max_autonomy_mode: AutonomyMode,
    state: State<'_, AppState>,
) -> Result<Vec<ToolRegistryEntry>, String> {
    if state.is_emergency_stopped() {
        return Err(AuraError::EmergencyStop(
            "Reset emergency stop before changing tool permissions.".into(),
        )
        .into());
    }

    ToolManager::update_permission(
        &state.db,
        &tool_id,
        enabled,
        requires_approval,
        max_autonomy_mode,
    )
    .map_err(String::from)?;

    let _ = ActivityLogger::record(
        &state.db,
        "Permission Engine",
        "tool_permission.updated",
        "security",
        "success",
        &format!(
            "Tool {tool_id}: enabled={enabled}, requires_approval={requires_approval}, max_mode={}",
            max_autonomy_mode.as_str()
        ),
    );

    ToolManager::list_with_permissions(&state.db).map_err(String::from)
}

#[tauri::command]
pub fn list_authorized_paths(state: State<'_, AppState>) -> Result<Vec<AuthorizedPath>, String> {
    FileIntelligence::list_authorized_paths(&state.db).map_err(String::from)
}

#[tauri::command]
pub fn add_authorized_path(
    path: String,
    label: String,
    read_only: bool,
    state: State<'_, AppState>,
) -> Result<AuthorizedPath, String> {
    let record = FileIntelligence::add_authorized_path(&state.db, &path, &label, read_only)
        .map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "File Intelligence",
        "authorized_path.added",
        "security",
        "success",
        &format!("Authorised '{}' (read_only={read_only}).", record.path),
    );
    Ok(record)
}

#[tauri::command]
pub fn remove_authorized_path(id: String, state: State<'_, AppState>) -> Result<(), String> {
    FileIntelligence::remove_authorized_path(&state.db, &id).map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "File Intelligence",
        "authorized_path.removed",
        "security",
        "success",
        &format!("Removed authorised directory {id}."),
    );
    Ok(())
}

#[tauri::command]
pub fn refresh_authorized_file_index(
    root_id: String,
    state: State<'_, AppState>,
) -> Result<crate::modules::file_intelligence::FileIndexSummary, String> {
    let summary = FileIntelligence::refresh_index(&state.db, &root_id).map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "File Intelligence",
        "files.index_refreshed",
        "info",
        "success",
        &format!(
            "Metadata index for authorised root {} contains {} file(s); stale entries removed: {}.",
            root_id, summary.indexed_files, summary.removed_stale
        ),
    );
    Ok(summary)
}

#[tauri::command]
pub fn search_authorized_content(
    root_id: String,
    query: String,
    max_results: Option<usize>,
    state: State<'_, AppState>,
) -> Result<crate::modules::file_intelligence::FileContentSearchResponse, String> {
    let result =
        FileIntelligence::search_text(&state.db, &root_id, &query, max_results.unwrap_or(50))
            .map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "File Intelligence",
        "files.search_content",
        "info",
        "success",
        &format!(
            "Text search in authorised root {} returned {} result(s); {} text file(s) scanned.",
            root_id,
            result.results.len(),
            result.scanned_files
        ),
    );
    Ok(result)
}

#[tauri::command]
pub fn search_authorized_filenames(
    root_id: String,
    query: String,
    extension: Option<String>,
    max_results: Option<usize>,
    max_depth: Option<usize>,
    state: State<'_, AppState>,
) -> Result<crate::modules::file_intelligence::FileSearchResponse, String> {
    let result = FileIntelligence::search_names(
        &state.db,
        &root_id,
        &query,
        extension.as_deref(),
        max_results.unwrap_or(100),
        max_depth.unwrap_or(8),
    )
    .map_err(String::from)?;
    let _ = ActivityLogger::record(
        &state.db,
        "File Intelligence",
        "files.search_names",
        "info",
        "success",
        &format!(
            "Filename search in authorised root {} returned {} result(s); {} entries scanned.",
            root_id,
            result.results.len(),
            result.scanned_entries
        ),
    );
    Ok(result)
}

#[tauri::command]
pub fn extract_authorized_document(
    root_id: String,
    relative_path: String,
    state: State<'_, AppState>,
) -> Result<DocumentText, String> {
    DocumentExtractor::extract_authorized(&state.db, &root_id, &relative_path).map_err(String::from)
}

#[tauri::command]
pub fn preview_file_operation(
    root_id: String,
    operation: String,
    source_relative: String,
    destination_relative: String,
    state: State<'_, AppState>,
) -> Result<FileOperationPreview, String> {
    if state.is_emergency_stopped() {
        return Err(AuraError::EmergencyStop("Emergency stop is active.".into()).into());
    }
    FileOperationManager::preview(
        &state.db,
        state.active_autonomy_mode(),
        state.is_emergency_stopped(),
        &root_id,
        &operation,
        &source_relative,
        &destination_relative,
    )
    .map_err(String::from)
}

#[tauri::command]
pub fn execute_approved_file_operation(
    approval_id: String,
    state: State<'_, AppState>,
) -> Result<FileOperationResult, String> {
    if state.is_emergency_stopped() {
        return Err(AuraError::EmergencyStop("Emergency stop is active.".into()).into());
    }
    FileOperationManager::execute_approved(
        &state.db,
        state.active_autonomy_mode(),
        state.is_emergency_stopped(),
        &approval_id,
    )
    .map_err(String::from)
}
