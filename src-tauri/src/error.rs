use serde::Serialize;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum AuraError {
    #[error("Database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("Serialization error: {0}")]
    Serialization(#[from] serde_json::Error),

    #[error("Validation error: {0}")]
    Validation(String),

    #[error("Permission denied: {0}")]
    PermissionDenied(String),

    #[error("Emergency stop is active: {0}")]
    EmergencyStop(String),

    #[error("Ollama connection error: {0}")]
    OllamaUnavailable(String),

    #[error("Resource not found: {0}")]
    NotFound(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("Internal error: {0}")]
    Internal(String),
}

#[derive(Debug, Serialize)]
pub struct ApiError {
    pub code: &'static str,
    pub message: String,
}

impl AuraError {
    pub fn code(&self) -> &'static str {
        match self {
            AuraError::Database(_) => "DATABASE_ERROR",
            AuraError::Serialization(_) => "SERIALIZATION_ERROR",
            AuraError::Validation(_) => "VALIDATION_ERROR",
            AuraError::PermissionDenied(_) => "PERMISSION_DENIED",
            AuraError::EmergencyStop(_) => "EMERGENCY_STOP",
            AuraError::OllamaUnavailable(_) => "OLLAMA_UNAVAILABLE",
            AuraError::NotFound(_) => "NOT_FOUND",
            AuraError::Io(_) => "IO_ERROR",
            AuraError::Internal(_) => "INTERNAL_ERROR",
        }
    }

    pub fn to_api_error(&self) -> ApiError {
        ApiError {
            code: self.code(),
            message: self.to_string(),
        }
    }
}

impl From<AuraError> for String {
    fn from(err: AuraError) -> Self {
        serde_json::to_string(&err.to_api_error()).unwrap_or_else(|_| err.to_string())
    }
}

pub type AuraResult<T> = Result<T, AuraError>;
