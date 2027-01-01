use std::sync::atomic::{AtomicBool, Ordering};

use crate::db::Database;
use crate::error::AuraResult;
use crate::modules::cancellation_registry::CancellationRegistry;
use crate::modules::chat_request_registry::ChatRequestRegistry;
use crate::modules::model_manager::ModelManager;
use crate::modules::permission_engine::AutonomyMode;

pub struct AppState {
    pub db: Database,
    pub model_manager: ModelManager,
    pub emergency_stop: AtomicBool,
    pub cancellation_registry: CancellationRegistry,
    pub chat_request_registry: ChatRequestRegistry,
}

impl AppState {
    pub fn new(db: Database) -> Self {
        Self {
            db,
            model_manager: ModelManager::new(),
            emergency_stop: AtomicBool::new(false),
            cancellation_registry: CancellationRegistry::default(),
            chat_request_registry: ChatRequestRegistry::default(),
        }
    }

    pub fn is_emergency_stopped(&self) -> bool {
        self.emergency_stop.load(Ordering::SeqCst)
    }

    pub fn set_emergency_stop(&self, active: bool) {
        self.emergency_stop.store(active, Ordering::SeqCst);
        if active {
            let _ = self.cancellation_registry.cancel_all();
        }
    }

    pub fn get_setting(&self, key: &str, default: &str) -> AuraResult<String> {
        self.db.with_conn(|conn| {
            let val: Option<String> = conn
                .query_row("SELECT value FROM settings WHERE key = ?1", [key], |r| {
                    r.get(0)
                })
                .ok();
            Ok(val.unwrap_or_else(|| default.to_string()))
        })
    }

    pub fn set_setting(&self, key: &str, value: &str) -> AuraResult<()> {
        let now = chrono::Utc::now().to_rfc3339();
        self.db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO settings (key, value, updated_at) VALUES (?1, ?2, ?3) \
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at = excluded.updated_at",
                rusqlite::params![key, value, now],
            )?;
            Ok(())
        })
    }

    pub fn active_autonomy_mode(&self) -> AutonomyMode {
        self.get_setting("autonomy_mode", "ASK")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(AutonomyMode::Ask)
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emergency_stop_cancels_active_runs_and_reset_does_not_revive_them() {
        let path = std::env::temp_dir().join(format!("aura_state_{}.db", uuid::Uuid::new_v4()));
        let db = Database::open_at(&path).unwrap();
        let state = AppState::new(db);
        let (run_id, mut cancel_rx) = state.cancellation_registry.register().unwrap();

        state.set_emergency_stop(true);
        assert!(state.is_emergency_stopped());
        assert!(*cancel_rx.borrow_and_update());

        state.set_emergency_stop(false);
        assert!(!state.is_emergency_stopped());
        assert!(*cancel_rx.borrow());
        assert!(state.cancellation_registry.finish(&run_id).unwrap());

        drop(state);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(path.with_extension("db-wal"));
        let _ = std::fs::remove_file(path.with_extension("db-shm"));
    }
}
