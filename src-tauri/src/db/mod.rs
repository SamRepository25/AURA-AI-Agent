use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::Utc;
use rusqlite::{params, Connection};

use crate::error::{AuraError, AuraResult};
use crate::modules::tool_manager::ToolManager;

const SCHEMA_V1_SQL: &str = include_str!("schema.sql");
const MIGRATION_V2_SQL: &str = include_str!("migration_v2.sql");
const MIGRATION_V3_SQL: &str = include_str!("migration_v3.sql");
const MIGRATION_V4_SQL: &str = include_str!("migration_v4.sql");
const MIGRATION_V5_SQL: &str = include_str!("migration_v5.sql");
pub const CURRENT_SCHEMA_VERSION: i64 = 5;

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

        let mut conn = Connection::open(path)?;
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.busy_timeout(std::time::Duration::from_secs(5))?;

        let now = Utc::now().to_rfc3339();
        Self::run_migrations(&mut conn, &now)?;
        Self::seed_defaults(&conn, &now)?;

        Ok(Self {
            conn: Mutex::new(conn),
            path: path.to_path_buf(),
        })
    }

    fn has_migration(conn: &Connection, version: i64) -> AuraResult<bool> {
        let exists: bool = conn
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'schema_migrations')",
                [],
                |r| r.get(0),
            )?;
        if !exists {
            return Ok(false);
        }
        let applied: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
            [version],
            |r| r.get(0),
        )?;
        Ok(applied)
    }

    fn run_migrations(conn: &mut Connection, now: &str) -> AuraResult<()> {
        // v1 baseline schema (idempotent CREATE TABLE IF NOT EXISTS)
        if !Self::has_migration(conn, 1)? {
            let tx = conn.transaction()?;
            tx.execute_batch(SCHEMA_V1_SQL)?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![1i64, now],
            )?;
            tx.commit()?;
        }

        // v2 additive migration: single-use argument-bound approvals table
        if !Self::has_migration(conn, 2)? {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_V2_SQL)?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![2i64, now],
            )?;
            tx.commit()?;
        }

        // v3 additive migration: local metadata-only file index.
        if !Self::has_migration(conn, 3)? {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_V3_SQL)?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![3i64, now],
            )?;
            tx.commit()?;
        }

        // v4 additive migration: durable agent run snapshots for restart recovery.
        if !Self::has_migration(conn, 4)? {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_V4_SQL)?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![4i64, now],
            )?;
            tx.commit()?;
        }

        // v5 additive migration: single-use resume claims prevent replay after restart.
        if !Self::has_migration(conn, 5)? {
            let tx = conn.transaction()?;
            tx.execute_batch(MIGRATION_V5_SQL)?;
            tx.execute(
                "INSERT OR IGNORE INTO schema_migrations (version, applied_at) VALUES (?1, ?2)",
                params![5i64, now],
            )?;
            tx.commit()?;
        }

        Ok(())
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

    pub fn schema_version(&self) -> AuraResult<i64> {
        self.with_conn(|conn| {
            let version: Option<i64> = conn.query_row(
                "SELECT MAX(version) FROM schema_migrations",
                [],
                |r| r.get(0),
            )?;
            Ok(version.unwrap_or(0))
        })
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

    fn temp_db_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!("aura_db_{label}_{}.db", uuid::Uuid::new_v4()))
    }

    fn cleanup(path: &Path) {
        let _ = std::fs::remove_file(path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }

    #[test]
    fn opens_and_initializes_schema_in_temp_dir() {
        let temp_path = temp_db_path("init");
        let db = Database::open_at(&temp_path).expect("db should initialize");

        let count: i64 = db
            .with_conn(|conn| {
                Ok(conn.query_row("SELECT COUNT(*) FROM settings", [], |r| r.get(0))?)
            })
            .expect("query should succeed");

        assert!(count >= 5);
        assert_eq!(db.schema_version().expect("version query"), CURRENT_SCHEMA_VERSION);

        let approvals_exists: bool = db
            .with_conn(|conn| {
                Ok(conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'approvals')",
                    [],
                    |r| r.get(0),
                )?)
            })
            .expect("approvals table check");
        assert!(approvals_exists);

        drop(db);
        cleanup(&temp_path);
    }

    #[test]
    fn upgrades_existing_v1_database_preserving_data() {
        let temp_path = temp_db_path("v1_upgrade");
        let now = Utc::now().to_rfc3339();

        // Simulate an existing Milestone 1 database at schema version 1.
        {
            let conn = Connection::open(&temp_path).expect("create v1 db");
            conn.execute_batch(SCHEMA_V1_SQL).expect("apply v1 schema");
            conn.execute(
                "INSERT INTO schema_migrations (version, applied_at) VALUES (1, ?1)",
                [&now],
            )
            .expect("record v1");
            conn.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES ('selected_model', 'qwen3:4b', ?1)",
                [&now],
            )
            .expect("insert setting");
            conn.execute(
                "INSERT INTO memories (id, category, content, source, approved, created_at, updated_at) \
                 VALUES ('mem-1', 'preference', 'Keep responses concise', 'user', 1, ?1, ?1)",
                [&now],
            )
            .expect("insert memory");
            conn.execute(
                "INSERT INTO tasks (id, title, description, status, autonomy_mode, created_at, updated_at) \
                 VALUES ('task-1', 'Existing Task', 'Must survive upgrade', 'pending', 'ASK', ?1, ?1)",
                [&now],
            )
            .expect("insert task");
            conn.execute(
                "INSERT INTO conversations (id, title, model_name, autonomy_mode, created_at, updated_at) \
                 VALUES ('conv-1', 'Old Chat', 'qwen3:4b', 'ASK', ?1, ?1)",
                [&now],
            )
            .expect("insert conversation");
            conn.execute(
                "INSERT INTO messages (id, conversation_id, role, content, created_at) \
                 VALUES ('msg-1', 'conv-1', 'user', 'Hello AURA', ?1)",
                [&now],
            )
            .expect("insert message");
        }

        // Reopen with the current migration runner.
        let db = Database::open_at(&temp_path).expect("upgrade v1 -> current schema");
        assert_eq!(db.schema_version().expect("version"), CURRENT_SCHEMA_VERSION);

        let (model, mem_content, task_title, msg_content): (String, String, String, String) = db
            .with_conn(|conn| {
                let model = conn.query_row(
                    "SELECT value FROM settings WHERE key = 'selected_model'",
                    [],
                    |r| r.get(0),
                )?;
                let mem_content = conn.query_row(
                    "SELECT content FROM memories WHERE id = 'mem-1'",
                    [],
                    |r| r.get(0),
                )?;
                let task_title = conn.query_row(
                    "SELECT title FROM tasks WHERE id = 'task-1'",
                    [],
                    |r| r.get(0),
                )?;
                let msg_content = conn.query_row(
                    "SELECT content FROM messages WHERE id = 'msg-1'",
                    [],
                    |r| r.get(0),
                )?;
                Ok((model, mem_content, task_title, msg_content))
            })
            .expect("existing data must remain intact");

        assert_eq!(model, "qwen3:4b");
        assert_eq!(mem_content, "Keep responses concise");
        assert_eq!(task_title, "Existing Task");
        assert_eq!(msg_content, "Hello AURA");

        drop(db);
        cleanup(&temp_path);
    }

    #[test]
    fn migration_is_idempotent_on_reopen() {
        let temp_path = temp_db_path("idempotent");

        let db1 = Database::open_at(&temp_path).expect("first open");
        assert_eq!(db1.schema_version().expect("v5"), CURRENT_SCHEMA_VERSION);
        drop(db1);

        let db2 = Database::open_at(&temp_path).expect("second open");
        let migration_count: i64 = db2
            .with_conn(|conn| {
                Ok(conn.query_row("SELECT COUNT(*) FROM schema_migrations", [], |r| r.get(0))?)
            })
            .expect("count migrations");
        assert_eq!(migration_count, CURRENT_SCHEMA_VERSION);

        drop(db2);
        cleanup(&temp_path);
    }

    #[test]
    fn approvals_table_enforces_constraints_and_set_null_fk() {
        let temp_path = temp_db_path("approvals");
        let db = Database::open_at(&temp_path).expect("open db");
        let now = Utc::now().to_rfc3339();
        let valid_sha = "a".repeat(64);

        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO tasks (id, title, description, status, autonomy_mode, created_at, updated_at) \
                 VALUES ('t1', 'Check disk', '', 'awaiting_approval', 'ASSIST', ?1, ?1)",
                [&now],
            )?;
            conn.execute(
                "INSERT INTO conversations (id, title, model_name, autonomy_mode, created_at, updated_at) \
                 VALUES ('c1', 'Chat', 'qwen3:4b', 'ASSIST', ?1, ?1)",
                [&now],
            )?;

            // Reject invalid status
            let bad_status = conn.execute(
                "INSERT INTO approvals (id, step_index, tool_id, args_json, args_sha256, reason, risk_level, status, created_at, expires_at) \
                 VALUES ('bad1', 0, 'system.disk_usage', '{}', ?1, 'test', 'read_only', 'bogus', ?2, ?2)",
                params![valid_sha, now],
            );
            assert!(bad_status.is_err());

            // Reject invalid risk_level
            let bad_risk = conn.execute(
                "INSERT INTO approvals (id, step_index, tool_id, args_json, args_sha256, reason, risk_level, status, created_at, expires_at) \
                 VALUES ('bad2', 0, 'system.disk_usage', '{}', ?1, 'test', 'unknown_risk', 'pending', ?2, ?2)",
                params![valid_sha, now],
            );
            assert!(bad_risk.is_err());

            // Reject short args_sha256 digest
            let bad_hash = conn.execute(
                "INSERT INTO approvals (id, step_index, tool_id, args_json, args_sha256, reason, risk_level, status, created_at, expires_at) \
                 VALUES ('bad3', 0, 'system.disk_usage', '{}', 'short', 'test', 'read_only', 'pending', ?1, ?1)",
                [&now],
            );
            assert!(bad_hash.is_err());

            // Reject negative step_index
            let bad_step = conn.execute(
                "INSERT INTO approvals (id, step_index, tool_id, args_json, args_sha256, reason, risk_level, status, created_at, expires_at) \
                 VALUES ('bad4', -1, 'system.disk_usage', '{}', ?1, 'test', 'read_only', 'pending', ?2, ?2)",
                params![valid_sha, now],
            );
            assert!(bad_step.is_err());

            // Accept valid approval linked to task & conversation
            conn.execute(
                "INSERT INTO approvals (id, task_id, conversation_id, run_id, step_index, tool_id, args_json, args_sha256, reason, risk_level, status, created_at, expires_at) \
                 VALUES ('ap1', 't1', 'c1', 'run-1', 0, 'system.disk_usage', '{}', ?1, 'ASSIST approval', 'read_only', 'pending', ?2, ?2)",
                params![valid_sha, now],
            )?;

            // Deleting task & conversation preserves approval audit row with NULL foreign keys
            conn.execute("DELETE FROM tasks WHERE id = 't1'", [])?;
            conn.execute("DELETE FROM conversations WHERE id = 'c1'", [])?;

            let (task_id, conv_id): (Option<String>, Option<String>) = conn.query_row(
                "SELECT task_id, conversation_id FROM approvals WHERE id = 'ap1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            assert!(task_id.is_none());
            assert!(conv_id.is_none());

            Ok(())
        })
        .expect("approval constraint checks");

        drop(db);
        cleanup(&temp_path);
    }
}
