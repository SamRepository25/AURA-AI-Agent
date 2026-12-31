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

    #[error("Operation cancelled")]
    Cancelled,

    #[error("Operation timed out: {0}")]
    Timeout(String),

    #[error("No local model selected")]
    ModelNotSelected,

    #[error("Invalid plan: {0}")]
    InvalidPlan(String),

    #[error("Approval required: {0}")]
    ApprovalRequired(String),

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
            AuraError::Cancelled => "CANCELLED",
            AuraError::Timeout(_) => "TIMEOUT",
            AuraError::ModelNotSelected => "MODEL_NOT_SELECTED",
            AuraError::InvalidPlan(_) => "INVALID_PLAN",
            AuraError::ApprovalRequired(_) => "APPROVAL_REQUIRED",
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maps_new_m2_error_codes_and_serializes_json() {
        let cases = [
            (AuraError::Cancelled, "CANCELLED"),
            (AuraError::Timeout("first token 45s".into()), "TIMEOUT"),
            (AuraError::ModelNotSelected, "MODEL_NOT_SELECTED"),
            (AuraError::InvalidPlan("unknown tool".into()), "INVALID_PLAN"),
            (AuraError::ApprovalRequired("ASSIST mode".into()), "APPROVAL_REQUIRED"),
        ];

        for (err, expected_code) in cases {
            assert_eq!(err.code(), expected_code);
            let json_str: String = err.into();
            let parsed: serde_json::Value =
                serde_json::from_str(&json_str).expect("error should serialize to JSON");
            assert_eq!(parsed["code"], expected_code);
            assert!(parsed["message"].as_str().is_some_and(|m| !m.is_empty()));
        }
    }
}
