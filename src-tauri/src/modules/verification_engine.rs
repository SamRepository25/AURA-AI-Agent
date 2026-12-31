use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VerificationReport {
    pub verified: bool,
    pub summary: String,
    pub checks: Vec<String>,
}

/// Verification Engine validates the real state after tool execution.
/// Milestone 1 defines the contract; concrete file/process verifiers arrive in Milestone 2.
pub struct VerificationEngine;

impl VerificationEngine {
    pub fn unverified(reason: &str) -> VerificationReport {
        VerificationReport {
            verified: false,
            summary: reason.to_string(),
            checks: Vec::new(),
        }
    }
}
