use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};

use crate::db::Database;
use crate::error::AuraResult;
use crate::modules::permission_engine::{AutonomyMode, RiskLevel};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ImplementationStatus {
    Implemented,
    Partial,
    Planned,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ToolDefinition {
    pub id: &'static str,
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub risk: RiskLevel,
    pub status: ImplementationStatus,
    pub default_enabled: bool,
    pub always_requires_approval: bool,
    pub default_max_autonomy: AutonomyMode,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolRegistryEntry {
    pub id: String,
    pub name: String,
    pub category: String,
    pub description: String,
    pub risk: RiskLevel,
    pub status: ImplementationStatus,
    pub enabled: bool,
    pub requires_approval: bool,
    pub max_autonomy_mode: AutonomyMode,
    pub locked_approval: bool,
}

pub struct ToolManager;

impl ToolManager {
    pub fn static_catalog() -> Vec<ToolDefinition> {
        vec![
            ToolDefinition {
                id: "system.info",
                name: "System Info",
                category: "Windows",
                description: "Read OS metadata, architecture, and runtime environment.",
                risk: RiskLevel::ReadOnly,
                status: ImplementationStatus::Implemented,
                default_enabled: true,
                always_requires_approval: false,
                default_max_autonomy: AutonomyMode::Autonomous,
            },
            ToolDefinition {
                id: "system.disk_usage",
                name: "Disk Usage Check",
                category: "Windows",
                description: "Check free and total capacity on mounted local drives.",
                risk: RiskLevel::ReadOnly,
                status: ImplementationStatus::Implemented,
                default_enabled: true,
                always_requires_approval: false,
                default_max_autonomy: AutonomyMode::Autonomous,
            },
            ToolDefinition {
                id: "files.search_name",
                name: "Search Files by Name",
                category: "Files",
                description: "Search authorised directories only by filename or extension.",
                risk: RiskLevel::ReadOnly,
                status: ImplementationStatus::Implemented,
                default_enabled: true,
                always_requires_approval: false,
                default_max_autonomy: AutonomyMode::Assist,
            },
            ToolDefinition {
                id: "files.search_content",
                name: "Search File Contents",
                category: "Files",
                description: "Search bounded plain-text content within user-authorised directories.",
                risk: RiskLevel::ReadOnly,
                status: ImplementationStatus::Implemented,
                default_enabled: false,
                always_requires_approval: false,
                default_max_autonomy: AutonomyMode::Assist,
            },
            ToolDefinition {
                id: "files.read_document",
                name: "Read Document / PDF",
                category: "Files",
                description: "Agent-mediated document extraction remains gated; direct Research extraction is user initiated.",
                risk: RiskLevel::ReadOnly,
                status: ImplementationStatus::Planned,
                default_enabled: false,
                always_requires_approval: true,
                default_max_autonomy: AutonomyMode::Assist,
            },
            ToolDefinition {
                id: "files.organize",
                name: "Organise Files",
                category: "Files",
                description: "Preview and perform single-file copy, move, or rename inside writable authorised directories with explicit approval.",
                risk: RiskLevel::Destructive,
                status: ImplementationStatus::Implemented,
                default_enabled: false,
                always_requires_approval: true,
                default_max_autonomy: AutonomyMode::Assist,
            },
            ToolDefinition {
                id: "tasks.manage",
                name: "Manage Tasks & Notes",
                category: "Productivity",
                description: "Create, update, and query local SQLite tasks.",
                risk: RiskLevel::ModifyLocal,
                status: ImplementationStatus::Implemented,
                default_enabled: true,
                always_requires_approval: false,
                default_max_autonomy: AutonomyMode::Assist,
            },
            ToolDefinition {
                id: "memory.manage",
                name: "Manage User Memory",
                category: "Memory",
                description: "Read user-approved local memories (tool access is read-only).",
                risk: RiskLevel::ReadOnly,
                status: ImplementationStatus::Implemented,
                default_enabled: true,
                always_requires_approval: false,
                default_max_autonomy: AutonomyMode::Autonomous,
            },
            ToolDefinition {
                id: "windows.run_command",
                name: "Approved Windows Command",
                category: "Windows",
                description: "Execute allow-listed Windows commands after explicit approval.",
                risk: RiskLevel::SystemSensitive,
                status: ImplementationStatus::Planned,
                default_enabled: false,
                always_requires_approval: true,
                default_max_autonomy: AutonomyMode::Assist,
            },
        ]
    }

    pub fn list_with_permissions(db: &Database) -> AuraResult<Vec<ToolRegistryEntry>> {
        let catalog = Self::static_catalog();
        db.with_conn(|conn| {
            let mut entries = Vec::with_capacity(catalog.len());
            for def in catalog {
                let row: Option<(i32, i32, String)> = conn
                    .query_row(
                        "SELECT enabled, requires_approval, max_autonomy_mode \
                         FROM tool_permissions WHERE tool_id = ?1",
                        [def.id],
                        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                    )
                    .optional()?;

                let (enabled, requires_approval, max_autonomy_mode) = match row {
                    Some((en, req, mode)) => {
                        if !matches!(en, 0 | 1) || !matches!(req, 0 | 1) {
                            return Err(crate::error::AuraError::Validation(
                                "Stored tool permission flags are invalid.".into(),
                            ));
                        }
                        let parsed_mode = mode.parse().map_err(|_| {
                            crate::error::AuraError::Validation(
                                "Stored tool autonomy mode is invalid.".into(),
                            )
                        })?;
                        (
                            en == 1,
                            req == 1 || def.always_requires_approval,
                            parsed_mode,
                        )
                    }
                    None => (
                        def.default_enabled,
                        def.always_requires_approval,
                        def.default_max_autonomy,
                    ),
                };

                entries.push(ToolRegistryEntry {
                    id: def.id.to_string(),
                    name: def.name.to_string(),
                    category: def.category.to_string(),
                    description: def.description.to_string(),
                    risk: def.risk,
                    status: def.status,
                    enabled,
                    requires_approval,
                    max_autonomy_mode,
                    locked_approval: def.always_requires_approval,
                });
            }
            Ok(entries)
        })
    }

    pub fn update_permission(
        db: &Database,
        tool_id: &str,
        enabled: bool,
        requires_approval: bool,
        max_autonomy_mode: AutonomyMode,
    ) -> AuraResult<()> {
        let catalog = Self::static_catalog();
        let def = catalog.iter().find(|t| t.id == tool_id).ok_or_else(|| {
            crate::error::AuraError::NotFound(format!("Unknown tool id: {tool_id}"))
        })?;

        // Enforce immutable approval requirement for high-risk tools outside the LLM & UI.
        let enforced_approval = requires_approval || def.always_requires_approval;
        let now = chrono::Utc::now().to_rfc3339();

        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO tool_permissions \
                 (tool_id, enabled, requires_approval, max_autonomy_mode, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5) \
                 ON CONFLICT(tool_id) DO UPDATE SET \
                   enabled = excluded.enabled, \
                   requires_approval = excluded.requires_approval, \
                   max_autonomy_mode = excluded.max_autonomy_mode, \
                   updated_at = excluded.updated_at",
                rusqlite::params![
                    tool_id,
                    i32::from(enabled),
                    i32::from(enforced_approval),
                    max_autonomy_mode.as_str(),
                    now
                ],
            )?;
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn database() -> (Database, PathBuf) {
        let path = std::env::temp_dir().join(format!("aura_tool_manager_{}.db", uuid::Uuid::new_v4()));
        (Database::open_at(&path).expect("database"), path)
    }

    fn cleanup(path: &PathBuf) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn rejects_corrupt_persisted_permission_values_instead_of_falling_back() {
        let (db, path) = database();
        db.with_conn(|conn| {
            // Simulate a damaged legacy database: bypass CHECK constraints only for
            // this test write, then restore normal enforcement before reading it.
            conn.pragma_update(None, "ignore_check_constraints", "ON")?;
            conn.execute(
                "UPDATE tool_permissions SET max_autonomy_mode = 'UNRECOGNISED' WHERE tool_id = 'system.info'",
                [],
            )?;
            conn.pragma_update(None, "ignore_check_constraints", "OFF")?;
            Ok(())
        })
        .unwrap();

        assert!(ToolManager::list_with_permissions(&db).is_err());
        drop(db);
        cleanup(&path);
    }
}
