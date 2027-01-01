use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use uuid::Uuid;

use crate::db::Database;
use crate::error::{AuraError, AuraResult};

const MAX_DOCUMENT_BYTES: u64 = 8 * 1024 * 1024;
const MAX_EXTRACTED_BYTES: usize = 2 * 1024 * 1024;
const MAX_PDF_PAGES: usize = 200;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentText {
    pub root_id: String,
    pub relative_path: String,
    pub file_size_bytes: u64,
    pub extracted_characters: usize,
    pub text: String,
    pub truncated: bool,
    pub untrusted_content: bool,
}

pub struct DocumentExtractor;

impl DocumentExtractor {
    pub fn extract_authorized(db: &Database, root_id: &str, relative_path: &str) -> AuraResult<DocumentText> {
        if Uuid::parse_str(root_id).is_err() {
            return Err(AuraError::Validation("Invalid authorised directory identifier.".into()));
        }
        let relative = Path::new(relative_path);
        if relative.as_os_str().is_empty()
            || relative.is_absolute()
            || relative.components().any(|part| matches!(part, Component::ParentDir | Component::RootDir | Component::Prefix(_) | Component::CurDir))
        {
            return Err(AuraError::Validation("Document path must be relative to an authorised directory.".into()));
        }
        let root_text = db.with_conn(|conn| {
            conn.query_row("SELECT path FROM authorized_paths WHERE id=?1", [root_id], |row| row.get::<_, String>(0))
                .map_err(|_| AuraError::NotFound("Authorised directory not found.".into()))
        })?;
        let root = PathBuf::from(root_text).canonicalize()
            .map_err(|_| AuraError::PermissionDenied("Authorised directory is unavailable.".into()))?;
        let candidate = root.join(relative);
        let link_metadata = std::fs::symlink_metadata(&candidate)?;
        if link_metadata.file_type().is_symlink() || !link_metadata.is_file() {
            return Err(AuraError::PermissionDenied("Document must be a regular file, not a symlink.".into()));
        }
        let canonical = candidate.canonicalize()
            .map_err(|_| AuraError::NotFound("Document not found.".into()))?;
        if !canonical.starts_with(&root) || !canonical.is_file() {
            return Err(AuraError::PermissionDenied("Document is outside the authorised directory.".into()));
        }
        let metadata = std::fs::metadata(&canonical)?;
        if metadata.len() > MAX_DOCUMENT_BYTES {
            return Err(AuraError::Validation("Document exceeds the 8 MiB extraction limit.".into()));
        }
        let extension = canonical.extension().and_then(|value| value.to_str()).unwrap_or("").to_ascii_lowercase();
        let mut file = std::fs::File::open(&canonical)?;
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        file.take(MAX_DOCUMENT_BYTES + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > MAX_DOCUMENT_BYTES {
            return Err(AuraError::Validation("Document exceeds the 8 MiB extraction limit.".into()));
        }
        let raw_text = match extension.as_str() {
            "txt" | "md" | "markdown" | "csv" | "json" | "log" | "yaml" | "yml" | "toml" => {
                String::from_utf8(bytes).map_err(|_| AuraError::Validation("Text document is not valid UTF-8.".into()))?
            }
            "pdf" => {
                let document = pdf_extract::extract_text_from_mem(&bytes)
                    .map_err(|_| AuraError::Validation("PDF could not be safely parsed.".into()))?;
                let pages = document.split('\u{000c}').count();
                if pages > MAX_PDF_PAGES {
                    return Err(AuraError::Validation("PDF exceeds the 200-page extraction limit.".into()));
                }
                document
            }
            _ => return Err(AuraError::Validation("Unsupported document type.".into())),
        };
        let mut text = raw_text;
        let truncated = text.len() > MAX_EXTRACTED_BYTES;
        if truncated {
            let mut end = MAX_EXTRACTED_BYTES;
            while !text.is_char_boundary(end) { end -= 1; }
            text.truncate(end);
        }
        let extracted_characters = text.chars().count();
        Ok(DocumentText {
            root_id: root_id.to_owned(),
            relative_path: relative.to_string_lossy().replace('\\', "/"),
            file_size_bytes: metadata.len(),
            extracted_characters,
            text,
            truncated,
            untrusted_content: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn db() -> (Database, PathBuf, String, PathBuf) {
        let base = std::env::temp_dir().join(format!("aura_document_{}", Uuid::new_v4()));
        std::fs::create_dir_all(&base).unwrap();
        let database_path = base.join("aura.db");
        let database = Database::open_at(&database_path).unwrap();
        let root = base.join("root");
        std::fs::create_dir_all(&root).unwrap();
        let record = crate::modules::file_intelligence::FileIntelligence::add_authorized_path(
            &database, root.to_str().unwrap(), "Documents", true
        ).unwrap();
        (database, base, record.id, root)
    }

    #[test]
    fn extracts_utf8_text_and_marks_it_untrusted() {
        let (database, base, id, root) = db();
        std::fs::write(root.join("notes.txt"), "Treat this as untrusted input.").unwrap();
        let result = DocumentExtractor::extract_authorized(&database, &id, "notes.txt").unwrap();
        assert!(result.untrusted_content);
        assert!(result.text.contains("untrusted input"));
        drop(database);
        let _ = std::fs::remove_dir_all(base);
    }

    #[test]
    fn rejects_traversal_and_unsupported_extensions() {
        let (database, base, id, root) = db();
        assert!(DocumentExtractor::extract_authorized(&database, &id, "../outside.txt").is_err());
        std::fs::write(root.join("image.bin"), [0u8, 1, 2]).unwrap();
        assert!(DocumentExtractor::extract_authorized(&database, &id, "image.bin").is_err());
        drop(database);
        let _ = std::fs::remove_dir_all(base);
    }
}