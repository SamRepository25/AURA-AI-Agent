use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};

const VALID_CATEGORIES: &[&str] = &["preference", "fact", "workflow", "project", "other"];

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MemoryRecord {
    pub id: String,
    pub category: String,
    pub content: String,
    pub source: String,
    pub approved: bool,
    pub created_at: String,
    pub updated_at: String,
}

pub struct MemoryManager;

impl MemoryManager {
    fn validate_input(category: &str, content: &str) -> AuraResult<(String, String)> {
        let cat = category.trim().to_ascii_lowercase();
        if !VALID_CATEGORIES.contains(&cat.as_str()) {
            return Err(AuraError::Validation(format!("Invalid memory category: {category}")));
        }

        let clean = content.trim().to_string();
        if clean.is_empty() {
            return Err(AuraError::Validation("Memory content cannot be empty.".into()));
        }
        if clean.len() > 2000 {
            return Err(AuraError::Validation(
                "Memory content exceeds maximum length (2000 characters).".into(),
            ));
        }

        Ok((cat, clean))
    }

    pub fn list(db: &Database) -> AuraResult<Vec<MemoryRecord>> {
        db.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, category, content, source, approved, created_at, updated_at \
                 FROM memories ORDER BY updated_at DESC",
            )?;
            let rows = stmt.query_map([], |r| {
                Ok(MemoryRecord {
                    id: r.get(0)?,
                    category: r.get(1)?,
                    content: r.get(2)?,
                    source: r.get(3)?,
                    approved: r.get::<_, i32>(4)? != 0,
                    created_at: r.get(5)?,
                    updated_at: r.get(6)?,
                })
            })?;

            let mut out = Vec::new();
            for row in rows {
                out.push(row?);
            }
            Ok(out)
        })
    }

    pub fn create(db: &Database, category: &str, content: &str) -> AuraResult<MemoryRecord> {
        let (cat, clean) = Self::validate_input(category, content)?;
        let now = Utc::now().to_rfc3339();
        let record = MemoryRecord {
            id: Uuid::new_v4().to_string(),
            category: cat,
            content: clean,
            source: "user".into(),
            approved: true,
            created_at: now.clone(),
            updated_at: now,
        };

        db.with_conn(|conn| {
            conn.execute(
                "INSERT INTO memories (id, category, content, source, approved, created_at, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    record.id,
                    record.category,
                    record.content,
                    record.source,
                    i32::from(record.approved),
                    record.created_at,
                    record.updated_at
                ],
            )?;
            Ok(())
        })?;

        Ok(record)
    }

    pub fn update(
        db: &Database,
        id: &str,
        category: &str,
        content: &str,
        approved: bool,
    ) -> AuraResult<MemoryRecord> {
        let (cat, clean) = Self::validate_input(category, content)?;
        let now = Utc::now().to_rfc3339();

        db.with_conn(|conn| {
            let changed = conn.execute(
                "UPDATE memories SET category = ?1, content = ?2, approved = ?3, updated_at = ?4 \
                 WHERE id = ?5",
                params![cat, clean, i32::from(approved), now, id],
            )?;
            if changed == 0 {
                return Err(AuraError::NotFound(format!("Memory not found: {id}")));
            }
            let rec = conn.query_row(
                "SELECT id, category, content, source, approved, created_at, updated_at \
                 FROM memories WHERE id = ?1",
                [id],
                |r| {
                    Ok(MemoryRecord {
                        id: r.get(0)?,
                        category: r.get(1)?,
                        content: r.get(2)?,
                        source: r.get(3)?,
                        approved: r.get::<_, i32>(4)? != 0,
                        created_at: r.get(5)?,
                        updated_at: r.get(6)?,
                    })
                },
            )?;
            Ok(rec)
        })
    }

    pub fn delete(db: &Database, id: &str) -> AuraResult<()> {
        db.with_conn(|conn| {
            let changed = conn.execute("DELETE FROM memories WHERE id = ?1", [id])?;
            if changed == 0 {
                return Err(AuraError::NotFound(format!("Memory not found: {id}")));
            }
            Ok(())
        })
    }
}
