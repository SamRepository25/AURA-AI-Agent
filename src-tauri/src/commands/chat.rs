use serde::Serialize;
use tauri::{ipc::Channel, State};

use crate::error::AuraError;
use crate::modules::conversation_store::{
    Conversation, ConversationStore, StoredMessage, TurnStatus,
};
use crate::modules::model_manager::{ChatMessage, ChatStreamRequest, ChatStreamResult};
use crate::state::AppState;

const CHAT_HISTORY_WINDOW: usize = 24;
const CHAT_CONTEXT_BYTES: usize = 1024 * 1024;
const MAX_USER_MESSAGE_BYTES: usize = 32 * 1024;

#[derive(Debug, Clone, Serialize)]
#[serde(
    tag = "type",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ChatEvent {
    Started { run_id: String },
    Delta { text: String },
}

#[tauri::command]
pub fn create_conversation(state: State<'_, AppState>) -> Result<Conversation, String> {
    let model = state
        .get_setting("selected_model", "")
        .map_err(String::from)?;
    ConversationStore::create(
        &state.db,
        "New conversation",
        Some(&model),
        state.active_autonomy_mode().as_str(),
    )
    .map_err(String::from)
}

#[tauri::command]
pub fn list_conversations(
    limit: Option<usize>,
    offset: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<Conversation>, String> {
    ConversationStore::list(&state.db, limit.unwrap_or(50), offset.unwrap_or(0))
        .map_err(String::from)
}

#[tauri::command]
pub fn get_conversation(
    conversation_id: String,
    state: State<'_, AppState>,
) -> Result<Conversation, String> {
    ConversationStore::get(&state.db, &conversation_id).map_err(String::from)
}

#[tauri::command]
pub fn get_conversation_history(
    conversation_id: String,
    limit: Option<usize>,
    state: State<'_, AppState>,
) -> Result<Vec<StoredMessage>, String> {
    ConversationStore::history(&state.db, &conversation_id, limit.unwrap_or(100))
        .map_err(String::from)
}

/// Ordinary chat is deliberately isolated from AgentCore and ToolExecutor. Model output
/// is text only; it cannot dispatch tools or alter the permission engine.
#[tauri::command]
pub async fn send_chat_message(
    conversation_id: String,
    content: String,
    on_event: Channel<ChatEvent>,
    state: State<'_, AppState>,
) -> Result<ChatStreamResult, String> {
    let conversation_id = conversation_id.trim().to_owned();
    let content = content.trim();
    if content.is_empty() || content.len() > MAX_USER_MESSAGE_BYTES {
        return Err("Message must contain 1–32,768 bytes.".into());
    }
    if state.is_emergency_stopped() {
        return Err("Emergency stop is active. Reset it before starting a chat request.".into());
    }

    let settings = super::read_chat_settings(&state)?;
    if settings.1.trim().is_empty() {
        return Err("Select a local Ollama model in Settings before chatting.".into());
    }

    ConversationStore::get(&state.db, &conversation_id).map_err(String::from)?;
    let _active_request = state
        .chat_request_registry
        .begin(&conversation_id)
        .map_err(String::from)?;
    let history = ConversationStore::context_history(
        &state.db,
        &conversation_id,
        CHAT_HISTORY_WINDOW,
        CHAT_CONTEXT_BYTES,
    )
    .map_err(String::from)?;
    let pending_metadata = serde_json::json!({ "status": "pending" });
    let user_message = ConversationStore::append_message(
        &state.db,
        &conversation_id,
        "user",
        content,
        Some(&pending_metadata),
    )
    .map_err(String::from)?;
    let mut messages = vec![ChatMessage {
        role: "system".into(),
        content: "You are AURA, a helpful local personal assistant. Answer naturally and clearly. You are in conversation-only mode: do not claim to have inspected files, changed settings, run commands, or performed actions. If the user asks you to perform an action, explain that they should switch to Agent mode; never imply that a tool was executed.".into(),
    }];
    messages.extend(history.into_iter().map(|message| ChatMessage {
        role: message.role,
        content: message.content,
    }));
    messages.push(ChatMessage {
        role: "user".into(),
        content: content.to_owned(),
    });

    let (run_id, mut cancel_rx) = match state.cancellation_registry.register() {
        Ok(registered) => registered,
        Err(error) => {
            ConversationStore::finish_turn(&state.db, &user_message.id, TurnStatus::Failed, None)
                .map_err(String::from)?;
            return Err(String::from(error));
        }
    };
    let _ = on_event.send(ChatEvent::Started {
        run_id: run_id.clone(),
    });
    let request = ChatStreamRequest {
        model: settings.1,
        messages,
        options: None,
    };
    let mut partial_content = String::new();
    let result = state
        .model_manager
        .stream_chat(&settings.0, &request, &mut cancel_rx, |text| {
            partial_content.push_str(text);
            let _ = on_event.send(ChatEvent::Delta {
                text: text.to_owned(),
            });
        })
        .await;
    let _ = state.cancellation_registry.finish(&run_id);

    match result {
        Ok(result) if !result.content.trim().is_empty() => {
            ConversationStore::finish_turn(
                &state.db,
                &user_message.id,
                TurnStatus::Completed,
                Some(&result.content),
            )
            .map_err(String::from)?;
            Ok(result)
        }
        Ok(_) => {
            ConversationStore::finish_turn(&state.db, &user_message.id, TurnStatus::Failed, None)
                .map_err(String::from)?;
            Err("Ollama completed without returning a response.".into())
        }
        Err(error) => {
            let status = if matches!(error, AuraError::Cancelled) {
                TurnStatus::Cancelled
            } else {
                TurnStatus::Failed
            };
            ConversationStore::finish_turn(
                &state.db,
                &user_message.id,
                status,
                Some(&partial_content),
            )
            .map_err(String::from)?;
            Err(String::from(error))
        }
    }
}

#[tauri::command]
pub fn cancel_chat_message(run_id: String, state: State<'_, AppState>) -> Result<bool, String> {
    state
        .cancellation_registry
        .cancel(&run_id)
        .map_err(String::from)
}
