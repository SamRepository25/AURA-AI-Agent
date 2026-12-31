use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::Utc;
use rusqlite::{params, Connection};

use crate::error::{AuraError, AuraResult};
use crate::modules::tool_manager::ToolManager;

const SCHEMA_SQL: &str = include_str!("schema.sql");
const CURRENT_SCHEMA_VERSION: i64 = 1;

pub struct Database {
    conn: Mutex<Connection>,
    path: PathBuf,
}

impl Database {
    pub fn open_default() -> AuraResult<Self> {
        let base_dir = dirs::data_local_dir()
            .ok_or_else(|| AuraError::Internal("Could not resolve local app data directory".into()))?;
        let app_dir = base_dir.join("AURA");
        std::fs::create_dir_all(&app_dir)?;
        let db_path = app_dir.join("aura.db");
        Self::open_at(&db_path)
    }

    pub fn open_at(path: &Path) -> AuraResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }

        let conn = Connection::open(path)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;

        conn.execute_batch(SCHEMA_SQL)?;

        let now = Utc::now().to_rfc3339();
        conn.execute(
            "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
            params![CURRENT_SCHEMA_VERSION, now],
        )?;

        Self::seed_defaults(&conn, &now)?;

        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_path_buf(),
        })
    }

    fn seed_defaults(conn: &Connection, now: &str) -> AuraResult<()> {
        let default_settings = [
            ("autonomy_mode", "ASK"),
            ("ollama_endpoint", "http://127.0.0.1:11434"),
            ("selected_model", ""),
            ("telemetry_enabled", "false"),
            ("confirm_destructive", "true"),
        ];

        for (key, value) in default_settings {
            conn.execute(
                "INSERT OR IGNORE INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3)",
                params![key, value, now],
            )?;
        }

        // Seed default least-privilege permissions for registered tools.
        for tool in ToolManager::static_catalog() {
            conn.execute(
                "INSERT OR IGNORE INTO tool_permissions \
                 (tool_id, enabled, requires_approval, max_autonomy_mode, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    tool.id,
                    i32::from(tool.default_enabled),
                    i32::from(tool.always_requires_approval),
                    tool.default_max_autonomy.as_str(),
                    now
                ],
            )?;
        }

        Ok(())
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn with_conn<F, T>(&self, f: F) -> AuraResult<T>
    where
        F: FnOnce(&Connection) -> AuraResult<T>,
    {
        let guard = self
            .conn
            .lock()
            .map_err(|_| AuraError::Internal("Database mutex poisoned".into()))?;
        f(&guard)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_and_initializes_schema_in_temp_dir() {
        let temp_path = std::env::temp_dir()
            .join(format!("aura_db_test_{}.db", uuid::Uuid::new_v4()));
        let db = Database::open_at(&temp_path).expect("db should initialize");

        let count: i64 = db
            .with_conn(|conn| {
                Ok(conn.query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))?)
            })
            .expect("query should succeed");

        assert!(count >= 5);
        let _ = std::fs::remove_file(&temp_path);
        let _ = std::fs::remove_file(temp_path.with_extension("db-wal"));
        let _ = std::fs::remove_file(temp_path.with_extension("db-shm"));
    }
}
