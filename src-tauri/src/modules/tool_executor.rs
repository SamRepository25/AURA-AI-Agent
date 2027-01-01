use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::db::Database;
use crate::error::{AuraError, AuraResult};
use crate::modules::approval_manager::{Approval, ApprovalManager, ApprovalRisk, NewApproval};
use crate::modules::memory_manager::MemoryManager;
use crate::modules::permission_engine::{
    AutonomyMode, PermissionDecision, PermissionEngine, RiskLevel,
};
use crate::modules::task_engine::TaskEngine;
use crate::modules::tool_manager::ToolManager;
use crate::modules::verification_engine::{VerificationEngine, VerificationReport};
use crate::modules::windows_agent::WindowsAgent;

const APPROVAL_TTL_SECONDS: i64 = 300;
const MAX_TASK_LIST: usize = 200;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionStatus {
    Completed,
    ApprovalRequired,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolExecutionResult {
    pub tool_id: String,
    pub status: ExecutionStatus,
    pub output: Option<Value>,
    pub approval: Option<Approval>,
    pub verification: Option<VerificationReport>,
}

/// The only dispatch boundary for model-proposed tool calls. Tool IDs, schemas,
/// permissions, autonomy mode, emergency stop, and approvals are checked in Rust.
pub struct ToolExecutor;

impl ToolExecutor {
    /// Validate a model-proposed tool call without executing it. This is the
    /// shared allow-list and argument-schema boundary used by Planner.
    pub fn validate_proposed_call(tool_id: &str, arguments: &Value) -> AuraResult<()> {
        validate_tool_id(tool_id)?;
        if !arguments.is_object() {
            return Err(AuraError::InvalidPlan(
                "Tool arguments must be a JSON object.".into(),
            ));
        }
        let action = validate_action(tool_id, arguments)?;
        validate_action_arguments(tool_id, &action, arguments)
    }

    pub fn execute(
        db: &Database,
        mode: AutonomyMode,
        emergency_stop: bool,
        tool_id: &str,
        arguments: &Value,
        approval_id: Option<&str>,
    ) -> AuraResult<ToolExecutionResult> {
        Self::execute_with_context(db, mode, emergency_stop, tool_id, arguments, approval_id, None, 0)
    }

    /// Execute a step from a registered agent run so approval records retain
    /// the originating run and exact plan step index.
    pub fn execute_for_run(
        db: &Database,
        mode: AutonomyMode,
        emergency_stop: bool,
        tool_id: &str,
        arguments: &Value,
        run_id: &str,
        step_index: u32,
    ) -> AuraResult<ToolExecutionResult> {
        Self::execute_with_context(db, mode, emergency_stop, tool_id, arguments, None, Some(run_id), step_index)
    }

    fn execute_with_context(
        db: &Database,
        mode: AutonomyMode,
        emergency_stop: bool,
        tool_id: &str,
        arguments: &Value,
        approval_id: Option<&str>,
        run_id: Option<&str>,
        step_index: u32,
    ) -> AuraResult<ToolExecutionResult> {
        validate_tool_id(tool_id)?;
        if !arguments.is_object() {
            return Err(AuraError::InvalidPlan(
                "Tool arguments must be a JSON object.".into(),
            ));
        }

        let action = validate_action(tool_id, arguments)?;
        let entry = ToolManager::list_with_permissions(db)?
            .into_iter()
            .find(|item| item.id == tool_id)
            .ok_or_else(|| AuraError::NotFound("Tool is not registered.".into()))?;

        validate_action_arguments(tool_id, &action, arguments)?;
        let risk = action_risk(tool_id, &action)?;
        let requires_approval = entry.requires_approval;
        let max_autonomy_mode = entry.max_autonomy_mode;
        let decision = PermissionEngine::evaluate(
            mode,
            emergency_stop,
            entry.enabled,
            risk,
            requires_approval,
            max_autonomy_mode,
        );

        match decision {
            PermissionDecision::Deny { reason } => {
                return Err(if emergency_stop {
                    AuraError::EmergencyStop(reason)
                } else {
                    AuraError::PermissionDenied(reason)
                });
            }
            PermissionDecision::RequireApproval { reason } => {
                if let Some(id) = approval_id {
                    ApprovalManager::consume(
                        db,
                        id,
                        tool_id,
                        arguments,
                    )?;
                } else {
                    let approval = ApprovalManager::create(
                        db,
                        NewApproval {
                            task_id: None,
                            conversation_id: None,
                            run_id: run_id.map(str::to_owned).unwrap_or_else(|| uuid::Uuid::new_v4().to_string()),
                            step_index,
                            tool_id: tool_id.to_string(),
                            arguments: arguments.clone(),
                            reason,
                            risk_level: approval_risk(risk),
                            expires_in_seconds: APPROVAL_TTL_SECONDS,
                        },
                    )?;
                    return Ok(ToolExecutionResult {
                        tool_id: tool_id.to_string(),
                        status: ExecutionStatus::ApprovalRequired,
                        output: None,
                        approval: Some(approval),
                        verification: None,
                    });
                }
            }
            PermissionDecision::Allow => {
                if approval_id.is_some() {
                    return Err(AuraError::PermissionDenied(
                        "An approval was supplied for an action that does not require one."
                            .into(),
                    ));
                }
            }
        }

        // Re-check the emergency stop immediately before dispatch. The state is
        // supplied by the trusted Rust caller, never by the model arguments.
        if emergency_stop {
            return Err(AuraError::EmergencyStop(
                "Emergency stop became active before tool dispatch.".into(),
            ));
        }

        let output = dispatch(db, tool_id, &action, arguments)?;
        let verification = VerificationEngine::verify(db, tool_id, &action, &output)?;
        if !verification.verified {
            return Err(AuraError::Internal(format!(
                "Tool execution could not be verified: {}",
                verification.summary
            )));
        }

        Ok(ToolExecutionResult {
            tool_id: tool_id.to_string(),
            status: ExecutionStatus::Completed,
            output: Some(output),
            approval: None,
            verification: Some(verification),
        })
    }
}

fn validate_tool_id(tool_id: &str) -> AuraResult<()> {
    match tool_id {
        "system.info" | "system.disk_usage" | "tasks.manage" | "memory.manage" => Ok(()),
        _ => Err(AuraError::InvalidPlan(
            "Tool is not in the Milestone 2 safe execution allow-list.".into(),
        )),
    }
}

fn validate_action(tool_id: &str, args: &Value) -> AuraResult<String> {
    let action = match args.get("action") {
        None => "run",
        Some(Value::String(value)) => value.trim(),
        Some(_) => {
            return Err(AuraError::InvalidPlan(
                "Tool action must be a string.".into(),
            ));
        }
    }
    .to_ascii_lowercase();

    let valid = match tool_id {
        "system.info" | "system.disk_usage" => action == "run",
        "tasks.manage" => matches!(action.as_str(), "list" | "create" | "update_status" | "delete"),
        "memory.manage" => action == "list",
        _ => false,
    };
    if !valid {
        return Err(AuraError::InvalidPlan(
            "Unsupported action for the requested tool.".into(),
        ));
    }

    let allowed: &[&str] = match (tool_id, action.as_str()) {
        ("system.info", _) | ("system.disk_usage", _) => &["action"],
        ("tasks.manage", "list") | ("memory.manage", "list") => &["action"],
        ("tasks.manage", "create") => &["action", "title", "description", "autonomyMode"],
        ("tasks.manage", "update_status") => &["action", "id", "status"],
        ("tasks.manage", "delete") => &["action", "id"],
        _ => &[],
    };
    if args.as_object().is_some_and(|object| object.keys().any(|key| !allowed.contains(&key.as_str()))) {
        return Err(AuraError::InvalidPlan(
            "Tool arguments contain unsupported fields.".into(),
        ));
    }
    Ok(action)
}

fn validate_action_arguments(tool_id: &str, action: &str, args: &Value) -> AuraResult<()> {
    match (tool_id, action) {
        ("system.info", _) | ("system.disk_usage", _) | ("tasks.manage", "list")
        | ("memory.manage", "list") => Ok(()),
        ("tasks.manage", "create") => {
            let title = required_string(args, "title")?;
            if title.len() > 160 {
                return Err(AuraError::InvalidPlan("Task title exceeds 160 characters.".into()));
            }
            if let Some(description) = args.get("description") {
                let description = description.as_str().ok_or_else(|| {
                    AuraError::InvalidPlan("Task description must be a string.".into())
                })?;
                if description.len() > 4000 {
                    return Err(AuraError::InvalidPlan("Task description exceeds 4000 characters.".into()));
                }
            }
            let mode = match args.get("autonomyMode") {
                None => "ASK",
                Some(Value::String(value)) => value.as_str(),
                Some(_) => {
                    return Err(AuraError::InvalidPlan(
                        "Task autonomy mode must be a string.".into(),
                    ));
                }
            };
            mode.parse::<AutonomyMode>()?;
            Ok(())
        }
        ("tasks.manage", "update_status") => {
            required_string(args, "id")?;
            let status = required_string(args, "status")?.to_ascii_lowercase();
            if !["pending", "awaiting_approval", "running", "completed", "failed", "cancelled"]
                .contains(&status.as_str())
            {
                return Err(AuraError::InvalidPlan("Unsupported task status.".into()));
            }
            Ok(())
        }
        ("tasks.manage", "delete") => {
            required_string(args, "id")?;
            Ok(())
        }
        _ => Err(AuraError::InvalidPlan("Unsupported tool action.".into())),
    }
}

fn action_risk(tool_id: &str, action: &str) -> AuraResult<RiskLevel> {
    match (tool_id, action) {
        ("system.info", _) | ("system.disk_usage", _) | ("memory.manage", "list")
        | ("tasks.manage", "list") => Ok(RiskLevel::ReadOnly),
        ("tasks.manage", "create") | ("tasks.manage", "update_status") => {
            Ok(RiskLevel::ModifyLocal)
        }
        ("tasks.manage", "delete") => Ok(RiskLevel::Destructive),
        _ => Err(AuraError::InvalidPlan("Unsupported tool action.".into())),
    }
}

fn approval_risk(risk: RiskLevel) -> ApprovalRisk {
    match risk {
        RiskLevel::ReadOnly => ApprovalRisk::ReadOnly,
        RiskLevel::ModifyLocal => ApprovalRisk::ModifyLocal,
        RiskLevel::Destructive => ApprovalRisk::Destructive,
        RiskLevel::ExternalComm => ApprovalRisk::ExternalComm,
        RiskLevel::SystemSensitive => ApprovalRisk::SystemSensitive,
    }
}

fn required_string<'a>(args: &'a Value, key: &str) -> AuraResult<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| AuraError::InvalidPlan(format!("Missing or invalid '{key}' argument.")))
}

fn dispatch(db: &Database, tool_id: &str, action: &str, args: &Value) -> AuraResult<Value> {
    match (tool_id, action) {
        ("system.info", _) => {
            let snapshot = WindowsAgent::snapshot("", "");
            Ok(serde_json::to_value(snapshot)?)
        }
        ("system.disk_usage", _) => disk_usage(),
        ("tasks.manage", "list") => {
            let tasks = TaskEngine::list(db)?;
            Ok(json!({ "tasks": tasks.into_iter().take(MAX_TASK_LIST).collect::<Vec<_>>() }))
        }
        ("tasks.manage", "create") => {
            let title = required_string(args, "title")?;
            let description = args.get("description").and_then(Value::as_str).unwrap_or("");
            let mode = args
                .get("autonomyMode")
                .and_then(Value::as_str)
                .unwrap_or("ASK")
                .parse::<AutonomyMode>()?;
            Ok(serde_json::to_value(TaskEngine::create(db, title, description, mode)?)?)
        }
        ("tasks.manage", "update_status") => {
            let id = required_string(args, "id")?;
            let status = required_string(args, "status")?;
            TaskEngine::update_status(db, id, status)?;
            Ok(json!({ "id": id, "status": status.trim().to_ascii_lowercase() }))
        }
        ("tasks.manage", "delete") => {
            let id = required_string(args, "id")?;
            TaskEngine::delete(db, id)?;
            Ok(json!({ "id": id, "deleted": true }))
        }
        ("memory.manage", "list") => {
            Ok(json!({ "memories": MemoryManager::list(db)?.into_iter().filter(|memory| memory.approved).take(MAX_TASK_LIST).collect::<Vec<_>>() }))
        }
        _ => Err(AuraError::InvalidPlan("Tool action is not implemented.".into())),
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct DiskUsage {
    drive: String,
    total_bytes: u64,
    free_bytes: u64,
    available_bytes: u64,
}

#[cfg(windows)]
fn disk_usage() -> AuraResult<Value> {
    #[link(name = "Kernel32")]
    extern "system" {
        fn GetLogicalDrives() -> u32;
        fn GetDiskFreeSpaceExW(
            directory_name: *const u16,
            free_bytes_available: *mut u64,
            total_number_of_bytes: *mut u64,
            total_number_of_free_bytes: *mut u64,
        ) -> i32;
    }

    let mask = unsafe { GetLogicalDrives() };
    if mask == 0 {
        return Err(AuraError::Io(std::io::Error::last_os_error()));
    }

    let mut drives = Vec::new();
    for index in 0..26 {
        if mask & (1 << index) == 0 {
            continue;
        }
        let letter = (b'A' + index as u8) as char;
        let drive = format!("{letter}:\\");
        let wide = drive.encode_utf16().chain(std::iter::once(0)).collect::<Vec<_>>();
        let (mut available, mut total, mut free) = (0u64, 0u64, 0u64);
        let ok = unsafe {
            GetDiskFreeSpaceExW(wide.as_ptr(), &mut available, &mut total, &mut free)
        };
        if ok != 0 && total > 0 {
            drives.push(DiskUsage {
                drive,
                total_bytes: total,
                free_bytes: free,
                available_bytes: available,
            });
        }
    }
    Ok(json!({ "drives": drives }))
}

#[cfg(not(windows))]
fn disk_usage() -> AuraResult<Value> {
    Err(AuraError::Internal(
        "Disk usage inspection is currently supported on Windows only.".into(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn database() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aura_executor_{}.db", uuid::Uuid::new_v4()));
        (Database::open_at(&path).expect("database"), path)
    }

    fn cleanup(path: &PathBuf) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn rejects_unknown_tools_and_invalid_argument_shapes() {
        let (db, path) = database();
        assert!(ToolExecutor::execute(
            &db, AutonomyMode::Autonomous, false, "windows.run_command", &json!({}), None
        ).is_err());
        assert!(ToolExecutor::execute(
            &db, AutonomyMode::Autonomous, false, "tasks.manage", &json!({"action":"shell"}), None
        ).is_err());
        assert!(ToolExecutor::execute(
            &db, AutonomyMode::Autonomous, false, "tasks.manage", &json!({"action":"list","sql":"DROP TABLE tasks"}), None
        ).is_err());
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn rejects_non_string_action_and_autonomy_mode_values() {
        assert!(validate_action("system.info", &json!({"action": true})).is_err());
        assert!(validate_action_arguments(
            "tasks.manage",
            "create",
            &json!({"title":"Task","autonomyMode":42})
        ).is_err());
    }

    #[test]
    fn ask_mode_and_emergency_stop_never_dispatch_tools() {
        let (db, path) = database();
        assert!(ToolExecutor::execute(
            &db, AutonomyMode::Ask, false, "system.info", &json!({}), None
        ).is_err());
        assert!(ToolExecutor::execute(
            &db, AutonomyMode::Autonomous, true, "system.info", &json!({}), None
        ).is_err());
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn autonomous_system_info_is_executed_and_verified() {
        let (db, path) = database();
        let result = ToolExecutor::execute(
            &db, AutonomyMode::Autonomous, false, "system.info", &json!({}), None
        ).expect("safe system info should execute");
        assert_eq!(result.status, ExecutionStatus::Completed);
        assert_eq!(result.verification.as_ref().unwrap().verified, true);
        assert!(result.output.as_ref().unwrap()["os"].is_string());
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn assist_task_creation_requires_bound_single_use_approval() {
        let (db, path) = database();
        let args = json!({
            "action": "create",
            "title": "Review AURA plan",
            "description": "Check approval flow",
            "autonomyMode": "ASK"
        });
        let pending = ToolExecutor::execute(
            &db, AutonomyMode::Assist, false, "tasks.manage", &args, None
        ).expect("approval should be created");
        assert_eq!(pending.status, ExecutionStatus::ApprovalRequired);
        let approval = pending.approval.expect("approval record");
        ApprovalManager::approve(&db, &approval.id).expect("explicit approval");
        let completed = ToolExecutor::execute(
            &db, AutonomyMode::Assist, false, "tasks.manage", &args, Some(&approval.id)
        ).expect("approved tool call should execute");
        assert_eq!(completed.status, ExecutionStatus::Completed);
        assert!(completed.verification.unwrap().verified);
        assert!(ToolExecutor::execute(
            &db, AutonomyMode::Assist, false, "tasks.manage", &args, Some(&approval.id)
        ).is_err());
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn destructive_task_delete_requires_approval_in_autonomous_mode() {
        let (db, path) = database();
        let task = TaskEngine::create(&db, "Delete me", "", AutonomyMode::Ask).unwrap();
        let args = json!({ "action": "delete", "id": task.id });
        let result = ToolExecutor::execute(
            &db, AutonomyMode::Autonomous, false, "tasks.manage", &args, None
        ).unwrap();
        assert_eq!(result.status, ExecutionStatus::ApprovalRequired);
        assert_eq!(result.approval.unwrap().risk_level, ApprovalRisk::Destructive);
        drop(db);
        cleanup(&path);
    }

    #[test]
    fn memory_tool_is_read_only_and_unknown_actions_are_blocked() {
        let (db, path) = database();
        let result = ToolExecutor::execute(
            &db, AutonomyMode::Autonomous, false, "memory.manage", &json!({"action":"list"}), None
        ).unwrap();
        assert!(result.verification.unwrap().verified);
        assert!(ToolExecutor::execute(
            &db, AutonomyMode::Autonomous, false, "memory.manage",
            &json!({"action":"delete","id":"anything"}), None
        ).is_err());
        drop(db);
        cleanup(&path);
    }
    #[test]
    fn agent_run_approval_preserves_run_and_step_context() {
        let (db, path) = database();
        let args = json!({
            "action": "create",
            "title": "Context-bound approval",
            "description": "Verify approval linkage",
            "autonomyMode": "ASSIST"
        });
        let pending = ToolExecutor::execute_for_run(
            &db,
            AutonomyMode::Assist,
            false,
            "tasks.manage",
            &args,
            "agent-run-123",
            4,
        ).expect("approval should be created");
        let approval = pending.approval.expect("approval record");
        assert_eq!(approval.run_id.as_deref(), Some("agent-run-123"));
        assert_eq!(approval.step_index, 4);
        drop(db);
        cleanup(&path);
    }

}
