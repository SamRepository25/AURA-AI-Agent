use serde::{Deserialize, Serialize};

/// Planned step contract produced by Planner and reviewed by PermissionEngine
/// before any execution occurs.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanStep {
    pub index: usize,
    pub description: String,
    pub tool_id: Option<String>,
    pub requires_approval: bool,
    pub verification_hint: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionPlan {
    pub goal: String,
    pub steps: Vec<PlanStep>,
    pub rationale: String,
}

pub struct Planner;

impl Planner {
    /// Milestone 1 placeholder contract: returns an empty plan boundary
    /// until Ollama reasoning integration is added in Milestone 2.
    pub fn draft_placeholder(goal: &str) -> ExecutionPlan {
        ExecutionPlan {
            goal: goal.trim().to_string(),
            steps: Vec::new(),
            rationale: "Automated goal decomposition is scheduled for Milestone 2 after local Ollama streaming is verified.".into(),
        }
    }
}
