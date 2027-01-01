use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

use chrono::Utc;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};
use crate::modules::approval_manager::{ApprovalManager, ApprovalRisk, NewApproval};
use crate::modules::permission_engine::{AutonomyMode, PermissionDecision, PermissionEngine};
use crate::modules::tool_manager::ToolManager;

const MAX_MUTATION_FILE_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOperationPreview {
    pub approval_id: String,
    pub root_label: String,
    pub operation: String,
    pub source_relative: String,
    pub destination_relative: String,
    pub source_size_bytes: u64,
    pub approval_expires_at: String,
    pub requires_approval: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileOperationResult {
    pub operation: String,
    pub source_relative: String,
    pub destination_relative: String,
    pub bytes_affected: u64,
    pub completed_at: String,
}

pub struct FileOperationManager;

impl FileOperationManager {
    pub fn preview(
        db: &Database,
        mode: AutonomyMode,
        emergency_stop: bool,
        root_id: &str,
        operation: &str,
        source_relative: &str,
        destination_relative: &str,
    ) -> AuraResult<FileOperationPreview> {
        require_file_operation_permission(db, mode, emergency_stop)?;
        let operation = operation.trim().to_ascii_lowercase();
        if !["copy", "move", "rename"].contains(&operation.as_str()) {
            return Err(AuraError::Validation("Only copy, move, and rename are supported.".into()));
        }
        let (root, label, read_only) = authorised_root(db, root_id)?;
        if read_only {
            return Err(AuraError::PermissionDenied("This authorised folder is read-only.".into()));
        }
        let source_rel = safe_relative(source_relative)?;
        let destination_rel = safe_relative(destination_relative)?;
        let source = root.join(&source_rel).canonicalize()
            .map_err(|_| AuraError::NotFound("Source file not found.".into()))?;
        if !source.starts_with(&root) || !source.is_file() {
            return Err(AuraError::PermissionDenied("Source must be a regular file inside the authorised folder.".into()));
        }
        let metadata = std::fs::symlink_metadata(root.join(&source_rel))?;
        if metadata.file_type().is_symlink() || metadata.len() > MAX_MUTATION_FILE_BYTES {
            return Err(AuraError::Validation("Symlinks and files larger than 256 MiB are not supported.".into()));
        }
        let destination = root.join(&destination_rel);
        let parent = destination.parent().ok_or_else(|| AuraError::Validation("Destination parent is invalid.".into()))?;
        let canonical_parent = parent.canonicalize()
            .map_err(|_| AuraError::Validation("Destination parent must already exist inside the authorised folder.".into()))?;
        if !canonical_parent.starts_with(&root) || destination.exists() {
            return Err(AuraError::PermissionDenied("Destination must be new and remain inside the authorised folder.".into()));
        }
        if source == destination {
            return Err(AuraError::Validation("Source and destination must be different.".into()));
        }
        let modified = metadata.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|v| v.as_secs()).unwrap_or(0);
        let arguments = json!({
            "rootId": root_id,
            "operation": operation,
            "sourceRelative": source_rel.to_string_lossy(),
            "destinationRelative": destination_rel.to_string_lossy(),
            "expectedSizeBytes": metadata.len(),
            "expectedModifiedUnixSeconds": modified,
            "expectedSha256": sha256_file(&source)?
        });
        let approval = ApprovalManager::create(db, NewApproval {
            task_id: None,
            conversation_id: None,
            run_id: Uuid::new_v4().to_string(),
            step_index: 0,
            tool_id: "files.organize".into(),
            arguments,
            reason: format!("Review {operation} of {} to {}.", source_rel.display(), destination_rel.display()),
            risk_level: ApprovalRisk::Destructive,
            expires_in_seconds: 600,
        })?;
        Ok(FileOperationPreview {
            approval_id: approval.id,
            root_label: label,
            operation,
            source_relative: source_rel.to_string_lossy().replace('\\', "/"),
            destination_relative: destination_rel.to_string_lossy().replace('\\', "/"),
            source_size_bytes: metadata.len(),
            approval_expires_at: approval.expires_at,
            requires_approval: true,
        })
    }

    pub fn execute_approved(db: &Database, mode: AutonomyMode, emergency_stop: bool, approval_id: &str) -> AuraResult<FileOperationResult> {
        require_file_operation_permission(db, mode, emergency_stop)?;
        let approval = ApprovalManager::get(db, approval_id)?;
        if approval.tool_id != "files.organize" || approval.status != crate::modules::approval_manager::ApprovalStatus::Approved {
            return Err(AuraError::ApprovalRequired("A matching file-operation approval is required.".into()));
        }
        let args: Value = serde_json::from_str(&approval.args_json)?;
        let root_id = args.get("rootId").and_then(Value::as_str).ok_or_else(|| AuraError::Validation("Invalid stored file operation.".into()))?;
        let operation = args.get("operation").and_then(Value::as_str).ok_or_else(|| AuraError::Validation("Invalid stored file operation.".into()))?;
        let source_rel_text = args.get("sourceRelative").and_then(Value::as_str).ok_or_else(|| AuraError::Validation("Invalid stored source path.".into()))?;
        let destination_rel_text = args.get("destinationRelative").and_then(Value::as_str).ok_or_else(|| AuraError::Validation("Invalid stored destination path.".into()))?;
        let expected_size = args.get("expectedSizeBytes").and_then(Value::as_u64).ok_or_else(|| AuraError::Validation("Invalid stored file size.".into()))?;
        let expected_modified = args.get("expectedModifiedUnixSeconds").and_then(Value::as_u64).ok_or_else(|| AuraError::Validation("Invalid stored modification time.".into()))?;
        let expected_sha256 = args.get("expectedSha256").and_then(Value::as_str).ok_or_else(|| AuraError::Validation("Invalid stored file fingerprint.".into()))?;
        let (root, _, read_only) = authorised_root(db, root_id)?;
        if read_only { return Err(AuraError::PermissionDenied("This authorised folder is read-only.".into())); }
        let source_rel = safe_relative(source_rel_text)?;
        let destination_rel = safe_relative(destination_rel_text)?;
        let source_path = root.join(&source_rel).canonicalize()
            .map_err(|_| AuraError::NotFound("Source file is no longer available.".into()))?;
        if !source_path.starts_with(&root) || !source_path.is_file() {
            return Err(AuraError::PermissionDenied("Source is no longer inside the authorised folder.".into()));
        }
        let source_meta = std::fs::symlink_metadata(root.join(&source_rel))?;
        let modified = source_meta.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map(|v| v.as_secs()).unwrap_or(0);
        if source_meta.file_type().is_symlink() || source_meta.len() != expected_size || modified != expected_modified || sha256_file(&source_path)? != expected_sha256 {
            return Err(AuraError::PermissionDenied("Source changed after preview; create a new preview and approval.".into()));
        }
        let destination_path = root.join(&destination_rel);
        let parent = destination_path.parent().ok_or_else(|| AuraError::Validation("Destination parent is invalid.".into()))?.canonicalize()?;
        if !parent.starts_with(&root) || destination_path.exists() {
            return Err(AuraError::PermissionDenied("Destination changed or is outside the authorised folder.".into()));
        }
        let consumed = ApprovalManager::consume(db, approval_id, "files.organize", &args)?;
        if consumed.status != crate::modules::approval_manager::ApprovalStatus::Executed {
            return Err(AuraError::PermissionDenied("Approval could not be consumed.".into()));
        }
        match operation {
            "copy" => {
                let temp = parent.join(format!(".aura-copy-{}.tmp", Uuid::new_v4()));
                let copy_result = std::fs::copy(&source_path, &temp).and_then(|_| std::fs::rename(&temp, &destination_path));
                if copy_result.is_err() { let _ = std::fs::remove_file(&temp); }
                copy_result?;
            }
            "move" | "rename" => std::fs::rename(&source_path, &destination_path)?,
            _ => return Err(AuraError::Validation("Unsupported stored file operation.".into())),
        }
        let destination_metadata = std::fs::metadata(&destination_path)?;
        if !destination_metadata.is_file() || destination_metadata.len() != expected_size {
            return Err(AuraError::Internal("File operation result did not pass destination verification.".into()));
        }
        if sha256_file(&destination_path)? != expected_sha256 {
            if operation == "copy" {
                let _ = std::fs::remove_file(&destination_path);
            } else {
                let _ = std::fs::rename(&destination_path, &source_path);
            }
            return Err(AuraError::PermissionDenied("File contents changed during the operation; rollback was attempted.".into()));
        }
        if operation != "copy" && source_path.exists() {
            return Err(AuraError::Internal("Moved source still exists after file operation.".into()));
        }
        if operation == "copy" && !source_path.exists() {
            return Err(AuraError::Internal("Copy operation unexpectedly removed the source.".into()));
        }
        Ok(FileOperationResult {
            operation: operation.to_owned(),
            source_relative: source_rel.to_string_lossy().replace('\\', "/"),
            destination_relative: destination_rel.to_string_lossy().replace('\\', "/"),
            bytes_affected: expected_size,
            completed_at: Utc::now().to_rfc3339(),
        })
    }
}



fn sha256_file(path: &Path) -> AuraResult<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 { break; }
        hasher.update(&buffer[..read]);
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect::<Vec<_>>().join(""))
}

fn require_file_operation_permission(db: &Database, mode: AutonomyMode, emergency_stop: bool) -> AuraResult<()> {
    let tool = ToolManager::list_with_permissions(db)?.into_iter()
        .find(|entry| entry.id == "files.organize")
        .ok_or_else(|| AuraError::NotFound("File organisation tool is not registered.".into()))?;
    match PermissionEngine::evaluate(
        mode,
        emergency_stop,
        tool.enabled,
        tool.risk,
        tool.requires_approval,
        tool.max_autonomy_mode,
    ) {
        PermissionDecision::Deny { reason } => Err(AuraError::PermissionDenied(reason)),
        PermissionDecision::RequireApproval { .. } => Ok(()),
        PermissionDecision::Allow => Err(AuraError::PermissionDenied("File mutations must always require explicit approval.".into())),
    }
}

fn safe_relative(raw: &str) -> AuraResult<PathBuf> {
    let path = Path::new(raw.trim());
    if path.as_os_str().is_empty() || path.is_absolute()
        || path.components().any(|part| matches!(part, Component::ParentDir | Component::RootDir | Component::Prefix(_)))
    {
        return Err(AuraError::Validation("File paths must be relative and cannot contain traversal.".into()));
    }
    Ok(path.to_path_buf())
}

fn authorised_root(db: &Database, id: &str) -> AuraResult<(PathBuf, String, bool)> {
    db.with_conn(|conn| {
        conn.query_row("SELECT path, label, read_only FROM authorized_paths WHERE id=?1", [id],
            |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, i32>(2)? != 0)))
            .map_err(|_| AuraError::NotFound("Authorised directory not found.".into()))
    }).and_then(|(path, label, read_only)| {
        let root = PathBuf::from(path).canonicalize()
            .map_err(|_| AuraError::PermissionDenied("Authorised directory is unavailable.".into()))?;
        if !root.is_dir() { return Err(AuraError::PermissionDenied("Authorised path is not a directory.".into())); }
        Ok((root, label, read_only))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn setup(read_only: bool) -> (Database, PathBuf, String, PathBuf) {
        let base = std::env::temp_dir().join(format!("aura_file_ops_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let db = Database::open_at(&base.join("aura.db")).unwrap();
        let root = base.join("root");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("source.txt"), "source contents").unwrap();
        let authorized = crate::modules::file_intelligence::FileIntelligence::add_authorized_path(&db, root.to_str().unwrap(), "Ops", read_only).unwrap();
        ToolManager::update_permission(&db, "files.organize", true, true, AutonomyMode::Assist).unwrap();
        (db, base, authorized.id, root)
    }

    #[test]
    fn preview_requires_writable_root_and_rejects_traversal() {
        let (db, base, id, _) = setup(false);
        assert!(FileOperationManager::preview(&db, AutonomyMode::Ask, false, &id, "move", "source.txt", "ask.txt").is_err());
        assert!(FileOperationManager::preview(&db, AutonomyMode::Assist, true, &id, "move", "source.txt", "stopped.txt").is_err());
        ToolManager::update_permission(&db, "files.organize", false, true, AutonomyMode::Assist).unwrap();
        assert!(FileOperationManager::preview(&db, AutonomyMode::Assist, false, &id, "move", "source.txt", "disabled.txt").is_err());
        ToolManager::update_permission(&db, "files.organize", true, true, AutonomyMode::Assist).unwrap();
        assert!(FileOperationManager::preview(&db, AutonomyMode::Assist, false, &id, "move", "../source.txt", "dest.txt").is_err());
        assert!(FileOperationManager::preview(&db, AutonomyMode::Assist, false, &id, "move", "source.txt", "dest.txt").is_ok());
        drop(db);
        let _ = std::fs::remove_dir_all(base);
        let (db, base, id, _) = setup(true);
        assert!(FileOperationManager::preview(&db, AutonomyMode::Assist, false, &id, "copy", "source.txt", "copy.txt").is_err());
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn rejects_source_content_changes_after_preview() {
        let (db, base, id, root) = setup(false);
        let preview = FileOperationManager::preview(&db, AutonomyMode::Assist, false, &id, "copy", "source.txt", "copy.txt").unwrap();
        std::fs::write(root.join("source.txt"), "changed content").unwrap();
        ApprovalManager::approve(&db, &preview.approval_id).unwrap();
        assert!(FileOperationManager::execute_approved(&db, AutonomyMode::Assist, false, &preview.approval_id).is_err());
        assert!(!root.join("copy.txt").exists());
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn approval_gates_move_and_rejects_destination_conflict() {
        let (db, base, id, root) = setup(false);
        let preview = FileOperationManager::preview(&db, AutonomyMode::Assist, false, &id, "move", "source.txt", "moved.txt").unwrap();
        assert!(FileOperationManager::execute_approved(&db, AutonomyMode::Assist, false, &preview.approval_id).is_err());
        ApprovalManager::approve(&db, &preview.approval_id).unwrap();
        let result = FileOperationManager::execute_approved(&db, AutonomyMode::Assist, false, &preview.approval_id).unwrap();
        assert_eq!(result.operation, "move");
        assert!(root.join("moved.txt").exists());
        assert!(!root.join("source.txt").exists());
        drop(db);
        let _ = std::fs::remove_dir_all(base);
    }
}
