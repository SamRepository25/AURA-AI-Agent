use std::collections::HashSet;
use std::sync::{Arc, Mutex};

use crate::error::{AuraError, AuraResult};

#[derive(Default)]
pub struct ChatRequestRegistry {
    active_conversations: Arc<Mutex<HashSet<String>>>,
}

impl ChatRequestRegistry {
    pub fn begin(&self, conversation_id: &str) -> AuraResult<ActiveChatRequest> {
        let mut active = self.active_conversations.lock().map_err(|_| {
            AuraError::Internal("Chat request registry lock is unavailable.".into())
        })?;
        if !active.insert(conversation_id.to_owned()) {
            return Err(AuraError::PermissionDenied(
                "A response is already running in this conversation.".into(),
            ));
        }

        drop(active);
        Ok(ActiveChatRequest {
            active_conversations: Arc::clone(&self.active_conversations),
            conversation_id: conversation_id.to_owned(),
        })
    }

    pub fn is_active(&self, conversation_id: &str) -> AuraResult<bool> {
        let active = self.active_conversations.lock().map_err(|_| {
            AuraError::Internal("Chat request registry lock is unavailable.".into())
        })?;
        Ok(active.contains(conversation_id))
    }
}

pub struct ActiveChatRequest {
    active_conversations: Arc<Mutex<HashSet<String>>>,
    conversation_id: String,
}

impl Drop for ActiveChatRequest {
    fn drop(&mut self) {
        if let Ok(mut active) = self.active_conversations.lock() {
            active.remove(&self.conversation_id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prevents_parallel_request_for_same_conversation_and_releases_on_drop() {
        let registry = ChatRequestRegistry::default();
        let first = registry.begin("conversation-a").unwrap();
        assert!(registry.is_active("conversation-a").unwrap());
        assert!(registry.begin("conversation-a").is_err());

        let separate = registry.begin("conversation-b").unwrap();
        assert!(registry.is_active("conversation-b").unwrap());
        drop(separate);
        assert!(!registry.is_active("conversation-b").unwrap());

        drop(first);
        assert!(!registry.is_active("conversation-a").unwrap());
        assert!(registry.begin("conversation-a").is_ok());
    }
}
