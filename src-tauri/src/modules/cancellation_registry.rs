use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use tokio::sync::watch;
use uuid::Uuid;

use crate::error::{AuraError, AuraResult};

/// Tracks active agent runs and provides cooperative cancellation signals.
/// A run is removed when its owner finishes; cancellation is idempotent.
#[derive(Clone, Default)]
pub struct CancellationRegistry {
    runs: Arc<Mutex<HashMap<String, watch::Sender<bool>>>>,
}

impl CancellationRegistry {
    pub fn register(&self) -> AuraResult<(String, watch::Receiver<bool>)> {
        let id = Uuid::new_v4().to_string();
        let (sender, receiver) = watch::channel(false);
        let mut runs = self.runs.lock().map_err(|_| {
            AuraError::Internal("Cancellation registry lock is unavailable.".into())
        })?;
        runs.insert(id.clone(), sender);
        Ok((id, receiver))
    }

    pub fn register_existing(&self, run_id: &str) -> AuraResult<watch::Receiver<bool>> {
        if Uuid::parse_str(run_id).is_err() {
            return Err(AuraError::Validation("Invalid agent run identifier.".into()));
        }
        let (sender, receiver) = watch::channel(false);
        let mut runs = self.runs.lock().map_err(|_| {
            AuraError::Internal("Cancellation registry lock is unavailable.".into())
        })?;
        if runs.contains_key(run_id) {
            return Err(AuraError::PermissionDenied("Agent run is already active.".into()));
        }
        runs.insert(run_id.to_owned(), sender);
        Ok(receiver)
    }

    pub fn cancel(&self, run_id: &str) -> AuraResult<bool> {
        let runs = self.runs.lock().map_err(|_| {
            AuraError::Internal("Cancellation registry lock is unavailable.".into())
        })?;
        let Some(sender) = runs.get(run_id) else {
            return Ok(false);
        };
        sender.send_replace(true);
        Ok(true)
    }

    pub fn cancel_all(&self) -> AuraResult<usize> {
        let runs = self.runs.lock().map_err(|_| {
            AuraError::Internal("Cancellation registry lock is unavailable.".into())
        })?;
        for sender in runs.values() {
            sender.send_replace(true);
        }
        Ok(runs.len())
    }

    pub fn finish(&self, run_id: &str) -> AuraResult<bool> {
        let mut runs = self.runs.lock().map_err(|_| {
            AuraError::Internal("Cancellation registry lock is unavailable.".into())
        })?;
        Ok(runs.remove(run_id).is_some())
    }

    pub fn active_count(&self) -> AuraResult<usize> {
        let runs = self.runs.lock().map_err(|_| {
            AuraError::Internal("Cancellation registry lock is unavailable.".into())
        })?;
        Ok(runs.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_is_visible_and_finish_removes_run() {
        let registry = CancellationRegistry::default();
        let (id, mut receiver) = registry.register().unwrap();
        assert_eq!(registry.active_count().unwrap(), 1);
        assert!(registry.cancel(&id).unwrap());
        assert!(*receiver.borrow_and_update());
        assert!(registry.finish(&id).unwrap());
        assert!(!registry.finish(&id).unwrap());
        assert_eq!(registry.active_count().unwrap(), 0);
    }

    #[test]
    fn cancel_all_signals_every_active_run() {
        let registry = CancellationRegistry::default();
        let (a, mut a_rx) = registry.register().unwrap();
        let (b, mut b_rx) = registry.register().unwrap();
        assert_eq!(registry.cancel_all().unwrap(), 2);
        assert!(*a_rx.borrow_and_update());
        assert!(*b_rx.borrow_and_update());
        assert!(registry.cancel(&a).unwrap());
        assert!(registry.finish(&a).unwrap());
        assert!(registry.finish(&b).unwrap());
    }

    #[test]
    fn unknown_cancel_is_safe_and_existing_run_cannot_be_registered_twice() {
        let registry = CancellationRegistry::default();
        assert!(!registry.cancel("missing-run").unwrap());

        let run_id = uuid::Uuid::new_v4().to_string();
        let _receiver = registry.register_existing(&run_id).unwrap();
        assert!(registry.register_existing(&run_id).is_err());
        assert!(registry.register_existing("not-a-uuid").is_err());
        assert_eq!(registry.active_count().unwrap(), 1);
        assert!(registry.finish(&run_id).unwrap());
        assert_eq!(registry.active_count().unwrap(), 0);
    }
}
