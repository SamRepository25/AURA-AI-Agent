use chrono::Utc;
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};

const MAX_TITLE_BYTES: usize = 200;
const MAX_MESSAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_METADATA_BYTES: usize = 64 * 1024;
const MAX_HISTORY_LIMIT: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Conversation {
    pub id: String,
    pub title: String,
    pub model_name: Option<String>,
    pub autonomy_mode: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct StoredMessage {
    pub id: String,
    pub conversation_id: String,
    pub role: String,
    pub content: String,
    pub metadata_json: Option<String>,
    pub created_at: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TurnStatus {
    Completed,
    Cancelled,
    Failed,
}

impl TurnStatus {
    fn as_str(self) -> &'static str {
        match self {
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }
}

pub struct ConversationStore;

impl ConversationStore {
    pub fn create(
        db: &Database,
        title: &str,
        model_name: Option<&str>,
        autonomy_mode: &str,
    ) -> AuraResult<Conversation> {
        let title = title.trim();
        if title.is_empty() || title.len() > MAX_TITLE_BYTES || title.chars().any(char::is_control)
        {
            return Err(AuraError::Validation(
                "Conversation title must contain 1–200 bytes.".into(),
            ));
        }
        let mode = autonomy_mode.trim().to_ascii_uppercase();
        if !matches!(mode.as_str(), "ASK" | "ASSIST" | "AUTONOMOUS") {
            return Err(AuraError::Validation("Invalid autonomy mode.".into()));
        }
        let model = model_name.map(str::trim).filter(|value| !value.is_empty());
        if model.is_some_and(|value| value.len() > 256 || value.chars().any(char::is_control)) {
            return Err(AuraError::Validation("Model name is too long.".into()));
        }
        let now = Utc::now().to_rfc3339();
        let item = Conversation {
            id: uuid::Uuid::new_v4().to_string(),
            title: title.to_owned(),
            model_name: model.map(str::to_owned),
            autonomy_mode: mode,
            created_at: now.clone(),
            updated_at: now,
        };
        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO conversations (id,title,model_name,autonomy_mode,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6)",
                params![item.id,item.title,item.model_name,item.autonomy_mode,item.created_at,item.updated_at],
            )?;
            Ok(item)
        })
    }

    pub fn get(db: &Database, id: &str) -> AuraResult<Conversation> {
        let id = validate_id(id)?;
        db.with_conn(|conn| {
            conn.query_row(
                "SELECT id,title,model_name,autonomy_mode,created_at,updated_at FROM conversations WHERE id=?1",
                [id], conversation_from_row,
            ).optional()?.ok_or_else(|| AuraError::NotFound("Conversation not found.".into()))
        })
    }

    pub fn list(db: &Database, limit: usize, offset: usize) -> AuraResult<Vec<Conversation>> {
        if !(1..=100).contains(&limit) || offset > i64::MAX as usize {
            return Err(AuraError::Validation(
                "Invalid conversation page limits.".into(),
            ));
        }
        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id,title,model_name,autonomy_mode,created_at,updated_at FROM conversations \
                 ORDER BY updated_at DESC,id ASC LIMIT ?1 OFFSET ?2",
            )?;
            let rows =
                stmt.query_map(params![limit as i64, offset as i64], conversation_from_row)?;
            rows.collect::<Result<Vec<_>, _>>().map_err(AuraError::from)
        })
    }

    pub fn append_message(
        db: &Database,
        conversation_id: &str,
        role: &str,
        content: &str,
        metadata: Option<&Value>,
    ) -> AuraResult<StoredMessage> {
        let conversation_id = validate_id(conversation_id)?;
        let role = role.trim().to_ascii_lowercase();
        if !matches!(role.as_str(), "system" | "user" | "assistant") {
            return Err(AuraError::Validation(
                "Unsupported conversation message role.".into(),
            ));
        }
        if content.trim().is_empty() || content.len() > MAX_MESSAGE_BYTES {
            return Err(AuraError::Validation(
                "Message content must contain 1–1,048,576 bytes.".into(),
            ));
        }
        let metadata_json = metadata.map(serde_json::to_string).transpose()?;
        if metadata_json
            .as_ref()
            .is_some_and(|v| v.len() > MAX_METADATA_BYTES)
        {
            return Err(AuraError::Validation(
                "Message metadata is too large.".into(),
            ));
        }
        let item = StoredMessage {
            id: uuid::Uuid::new_v4().to_string(),
            conversation_id: conversation_id.to_owned(),
            role,
            content: content.to_owned(),
            metadata_json,
            created_at: Utc::now().to_rfc3339(),
        };
        db.with_conn(|conn| {
            conn.execute_batch("BEGIN IMMEDIATE")?;
            let result = (|| {
                let changed = conn.execute(
                    "INSERT INTO messages (id,conversation_id,role,content,metadata_json,created_at) \
                     SELECT ?1,id,?3,?4,?5,?6 FROM conversations WHERE id=?2",
                    params![item.id,item.conversation_id,item.role,item.content,item.metadata_json,item.created_at],
                )?;
                if changed != 1 {
                    return Err(AuraError::NotFound("Conversation not found.".into()));
                }
                conn.execute("UPDATE conversations SET updated_at=?1 WHERE id=?2",params![item.created_at,item.conversation_id])?;
                Ok(item)
            })();
            match result {
                Ok(value) => { conn.execute_batch("COMMIT")?; Ok(value) }
                Err(error) => { let _ = conn.execute_batch("ROLLBACK"); Err(error) }
            }
        })
    }

    /// Atomically marks a pending user message and persists any partial assistant output.
    pub fn finish_turn(
        db: &Database,
        user_message_id: &str,
        status: TurnStatus,
        assistant_content: Option<&str>,
    ) -> AuraResult<()> {
        let user_message_id = validate_id(user_message_id)?;
        if assistant_content.is_some_and(|content| content.len() > MAX_MESSAGE_BYTES) {
            return Err(AuraError::Validation(
                "Assistant message exceeds the 8 MiB size limit.".into(),
            ));
        }

        let metadata_json = serde_json::json!({ "status": status.as_str() }).to_string();
        let assistant_content = assistant_content.filter(|content| !content.trim().is_empty());
        let now = Utc::now().to_rfc3339();

        db.with_conn(|conn| {
            conn.execute_batch("BEGIN IMMEDIATE")?;
            let result = (|| {
                let user: Option<(String, String)> = conn
                    .query_row(
                        "SELECT conversation_id,role FROM messages WHERE id=?1",
                        [user_message_id],
                        |row| Ok((row.get(0)?, row.get(1)?)),
                    )
                    .optional()?;
                let Some((conversation_id, role)) = user else {
                    return Err(AuraError::NotFound("User message not found.".into()));
                };
                if role != "user" {
                    return Err(AuraError::Validation(
                        "Only a user message can finish a chat turn.".into(),
                    ));
                }

                conn.execute(
                    "UPDATE messages SET metadata_json=?1 WHERE id=?2",
                    params![metadata_json, user_message_id],
                )?;
                if let Some(content) = assistant_content {
                    conn.execute(
                        "INSERT INTO messages (id,conversation_id,role,content,metadata_json,created_at) \
                         VALUES (?1,?2,'assistant',?3,?4,?5)",
                        params![
                            uuid::Uuid::new_v4().to_string(),
                            conversation_id,
                            content,
                            metadata_json,
                            now
                        ],
                    )?;
                }
                conn.execute(
                    "UPDATE conversations SET updated_at=?1 WHERE id=?2",
                    params![now, conversation_id],
                )?;
                Ok(())
            })();
            match result {
                Ok(()) => {
                    conn.execute_batch("COMMIT")?;
                    Ok(())
                }
                Err(error) => {
                    let _ = conn.execute_batch("ROLLBACK");
                    Err(error)
                }
            }
        })
    }

    /// Returns the latest bounded messages that represent completed turns.
    pub fn context_history(
        db: &Database,
        conversation_id: &str,
        limit: usize,
        max_bytes: usize,
    ) -> AuraResult<Vec<StoredMessage>> {
        if max_bytes == 0 {
            return Err(AuraError::Validation(
                "Context byte limit must be greater than zero.".into(),
            ));
        }
        let history = Self::history(db, conversation_id, limit)?;
        let mut selected = Vec::new();
        let mut total_bytes = 0usize;
        for message in history.into_iter().rev() {
            let context_eligible = match message.metadata_json.as_deref() {
                None => true,
                Some(metadata) => match serde_json::from_str::<Value>(metadata) {
                    Ok(value) => match value.get("status") {
                        None => true,
                        Some(Value::String(status)) => status == "completed",
                        Some(_) => false,
                    },
                    Err(_) => false,
                },
            };
            if !context_eligible {
                continue;
            }
            if message.content.len() > max_bytes.saturating_sub(total_bytes) {
                break;
            }
            total_bytes += message.content.len();
            selected.push(message);
        }
        selected.reverse();
        Ok(selected)
    }

    /// Returns the latest bounded message window in chronological order.
    pub fn history(
        db: &Database,
        conversation_id: &str,
        limit: usize,
    ) -> AuraResult<Vec<StoredMessage>> {
        let conversation_id = validate_id(conversation_id)?;
        if !(1..=MAX_HISTORY_LIMIT).contains(&limit) {
            return Err(AuraError::Validation(
                "History limit must be between 1 and 500.".into(),
            ));
        }
        db.with_conn(|conn| {
            let exists: bool = conn.query_row("SELECT EXISTS(SELECT 1 FROM conversations WHERE id=?1)",[conversation_id],|r|r.get(0))?;
            if !exists { return Err(AuraError::NotFound("Conversation not found.".into())); }
            let mut stmt = conn.prepare(
                "SELECT id,conversation_id,role,content,metadata_json,created_at FROM \
                 (SELECT id,conversation_id,role,content,metadata_json,created_at,rowid AS seq FROM messages \
                  WHERE conversation_id=?1 ORDER BY created_at DESC,rowid DESC LIMIT ?2) \
                 ORDER BY created_at ASC,seq ASC",
            )?;
            let rows = stmt.query_map(params![conversation_id,limit as i64],message_from_row)?;
            rows.collect::<Result<Vec<_>,_>>().map_err(AuraError::from)
        })
    }
}

fn validate_id(id: &str) -> AuraResult<&str> {
    let value = id.trim();
    if uuid::Uuid::parse_str(value).is_err() {
        return Err(AuraError::Validation("Invalid identifier.".into()));
    }
    Ok(value)
}
fn conversation_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<Conversation> {
    Ok(Conversation {
        id: r.get(0)?,
        title: r.get(1)?,
        model_name: r.get(2)?,
        autonomy_mode: r.get(3)?,
        created_at: r.get(4)?,
        updated_at: r.get(5)?,
    })
}
fn message_from_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<StoredMessage> {
    Ok(StoredMessage {
        id: r.get(0)?,
        conversation_id: r.get(1)?,
        role: r.get(2)?,
        content: r.get(3)?,
        metadata_json: r.get(4)?,
        created_at: r.get(5)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    fn db() -> (Database, PathBuf) {
        let p = std::env::temp_dir().join(format!("aura_conv_{}.db", uuid::Uuid::new_v4()));
        (Database::open_at(&p).unwrap(), p)
    }
    fn clean(p: &PathBuf) {
        let _ = std::fs::remove_file(p);
        let _ = std::fs::remove_file(p.with_extension("db-wal"));
        let _ = std::fs::remove_file(p.with_extension("db-shm"));
    }
    #[test]
    fn conversation_crud_and_bounded_pagination() {
        let (db, p) = db();
        let a = ConversationStore::create(&db, " Chat ", Some("qwen3:4b"), "ask").unwrap();
        let b = ConversationStore::create(&db, "Second", None, "ASSIST").unwrap();
        assert_eq!(ConversationStore::get(&db, &a.id).unwrap(), a);
        assert_eq!(a.title, "Chat");
        assert_eq!(a.autonomy_mode, "ASK");
        assert_ne!(a.id, b.id);
        assert_eq!(ConversationStore::list(&db, 1, 0).unwrap().len(), 1);
        assert_eq!(ConversationStore::list(&db, 10, 1).unwrap().len(), 1);
        assert!(ConversationStore::get(&db, "missing").is_err());
        drop(db);
        clean(&p);
    }
    #[test]
    fn message_persistence_latest_window_and_order() {
        let (db, p) = db();
        let c = ConversationStore::create(&db, "Chat", None, "ASK").unwrap();
        ConversationStore::append_message(&db, &c.id, "user", "Hello", None).unwrap();
        let metadata = serde_json::json!({"origin":"local"});
        let a = ConversationStore::append_message(&db, &c.id, "assistant", "Hi", Some(&metadata))
            .unwrap();
        ConversationStore::append_message(&db, &c.id, "user", "Next", None).unwrap();
        let h = ConversationStore::history(&db, &c.id, 2).unwrap();
        assert_eq!(h.len(), 2);
        assert_eq!(h[0].id, a.id);
        assert_eq!(h[1].content, "Next");
        assert_eq!(a.metadata_json.as_deref(), Some(r#"{"origin":"local"}"#));
        drop(db);
        clean(&p);
    }

    #[test]
    fn finishing_cancelled_turn_persists_partial_and_excludes_it_from_context() {
        let (db, p) = db();
        let cancelled = ConversationStore::create(&db, "Cancelled", None, "ASK").unwrap();
        let other = ConversationStore::create(&db, "Other", None, "ASK").unwrap();
        let pending = serde_json::json!({ "status": "pending" });
        let user = ConversationStore::append_message(
            &db,
            &cancelled.id,
            "user",
            "Write a long answer",
            Some(&pending),
        )
        .unwrap();
        ConversationStore::append_message(&db, &other.id, "user", "Keep this isolated", None)
            .unwrap();

        ConversationStore::finish_turn(
            &db,
            &user.id,
            TurnStatus::Cancelled,
            Some("Partial answer"),
        )
        .unwrap();

        let history = ConversationStore::history(&db, &cancelled.id, 10).unwrap();
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].content, "Partial answer");
        assert_eq!(
            serde_json::from_str::<Value>(history[0].metadata_json.as_deref().unwrap()).unwrap()
                ["status"],
            "cancelled"
        );
        assert_eq!(
            serde_json::from_str::<Value>(history[1].metadata_json.as_deref().unwrap()).unwrap()
                ["status"],
            "cancelled"
        );
        assert!(
            ConversationStore::context_history(&db, &cancelled.id, 10, 1024)
                .unwrap()
                .is_empty()
        );
        let other_context = ConversationStore::context_history(&db, &other.id, 10, 1024).unwrap();
        assert_eq!(other_context.len(), 1);
        assert_eq!(other_context[0].content, "Keep this isolated");

        drop(db);
        clean(&p);
    }

    #[test]
    fn finished_successful_turn_is_available_to_context() {
        let (db, p) = db();
        let conversation = ConversationStore::create(&db, "Chat", None, "ASK").unwrap();
        let pending = serde_json::json!({ "status": "pending" });
        let user = ConversationStore::append_message(
            &db,
            &conversation.id,
            "user",
            "Remember AURA",
            Some(&pending),
        )
        .unwrap();
        ConversationStore::finish_turn(
            &db,
            &user.id,
            TurnStatus::Completed,
            Some("I will remember AURA"),
        )
        .unwrap();

        let context = ConversationStore::context_history(&db, &conversation.id, 10, 1024).unwrap();
        assert_eq!(context.len(), 2);
        assert_eq!(context[0].content, "Remember AURA");
        assert_eq!(context[1].content, "I will remember AURA");

        drop(db);
        clean(&p);
    }

    #[test]
    fn context_history_stays_bounded_to_the_latest_messages() {
        let (db, p) = db();
        let conversation = ConversationStore::create(&db, "Long chat", None, "ASK").unwrap();
        for index in 0..30 {
            let pending = serde_json::json!({ "status": "pending" });
            let user = ConversationStore::append_message(
                &db,
                &conversation.id,
                "user",
                &format!("user-{index}"),
                Some(&pending),
            )
            .unwrap();
            ConversationStore::finish_turn(
                &db,
                &user.id,
                TurnStatus::Completed,
                Some(&format!("assistant-{index}")),
            )
            .unwrap();
        }

        let context =
            ConversationStore::context_history(&db, &conversation.id, 24, 1024 * 1024).unwrap();
        assert_eq!(context.len(), 24);
        assert_eq!(context[0].content, "user-18");
        assert_eq!(context[23].content, "assistant-29");

        drop(db);
        clean(&p);
    }

    #[test]
    fn context_history_obeys_aggregate_byte_limit() {
        let (db, p) = db();
        let conversation = ConversationStore::create(&db, "Large chat", None, "ASK").unwrap();
        ConversationStore::append_message(&db, &conversation.id, "user", "old", None).unwrap();
        ConversationStore::append_message(
            &db,
            &conversation.id,
            "assistant",
            &"x".repeat(1000),
            None,
        )
        .unwrap();
        ConversationStore::append_message(&db, &conversation.id, "user", "recent", None).unwrap();

        let context = ConversationStore::context_history(&db, &conversation.id, 20, 64).unwrap();
        assert_eq!(context.len(), 1);
        assert_eq!(context[0].content, "recent");
        assert!(ConversationStore::context_history(&db, &conversation.id, 20, 0).is_err());

        drop(db);
        clean(&p);
    }

    #[test]
    fn rejects_invalid_roles_content_metadata_and_limits() {
        let (db, p) = db();
        let c = ConversationStore::create(&db, "Chat", None, "ASK").unwrap();
        assert!(ConversationStore::create(&db, " ", None, "ASK").is_err());
        assert!(ConversationStore::create(&db, "Chat", None, "bad").is_err());
        assert!(ConversationStore::append_message(&db, &c.id, "tool", "x", None).is_err());
        assert!(ConversationStore::append_message(&db, &c.id, "user", " ", None).is_err());
        assert!(ConversationStore::append_message(
            &db,
            &c.id,
            "user",
            &"x".repeat(MAX_MESSAGE_BYTES + 1),
            None
        )
        .is_err());
        let meta = serde_json::json!({"data":"x".repeat(MAX_METADATA_BYTES)});
        assert!(ConversationStore::append_message(&db, &c.id, "user", "ok", Some(&meta)).is_err());
        assert!(ConversationStore::history(&db, &c.id, 0).is_err());
        assert!(ConversationStore::list(&db, 0, 0).is_err());
        assert!(ConversationStore::history(&db, "missing", 10).is_err());
        assert!(ConversationStore::append_message(&db, "missing", "user", "hello", None).is_err());
        drop(db);
        clean(&p);
    }
}
