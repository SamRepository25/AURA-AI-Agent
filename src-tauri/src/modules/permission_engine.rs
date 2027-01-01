use std::str::FromStr;

use serde::{Deserialize, Serialize};

use crate::error::AuraError;

/// The three autonomy modes supported by AURA.
/// Permissions are always enforced here in Rust, outside the LLM.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum AutonomyMode {
    Ask,
    Assist,
    Autonomous,
}

impl AutonomyMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            AutonomyMode::Ask => "ASK",
            AutonomyMode::Assist => "ASSIST",
            AutonomyMode::Autonomous => "AUTONOMOUS",
        }
    }

    pub fn rank(&self) -> u8 {
        match self {
            AutonomyMode::Ask => 0,
            AutonomyMode::Assist => 1,
            AutonomyMode::Autonomous => 2,
        }
    }
}

impl FromStr for AutonomyMode {
    type Err = AuraError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_uppercase().as_str() {
            "ASK" => Ok(AutonomyMode::Ask),
            "ASSIST" => Ok(AutonomyMode::Assist),
            "AUTONOMOUS" => Ok(AutonomyMode::Autonomous),
            other => Err(AuraError::Validation(format!(
                "Invalid autonomy mode: {other}. Expected ASK, ASSIST, or AUTONOMOUS."
            ))),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RiskLevel {
    ReadOnly,
    ModifyLocal,
    Destructive,
    ExternalComm,
    SystemSensitive,
}

impl RiskLevel {
    /// Destructive operations, external communication, and sensitive system changes
    /// always require explicit user approval regardless of autonomy mode.
    pub fn always_requires_approval(&self) -> bool {
        matches!(
            self,
            RiskLevel::Destructive | RiskLevel::ExternalComm | RiskLevel::SystemSensitive
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "decision", rename_all = "snake_case")]
pub enum PermissionDecision {
    Allow,
    RequireApproval { reason: String },
    Deny { reason: String },
}

pub struct PermissionEngine;

impl PermissionEngine {
    pub fn evaluate(
        active_mode: AutonomyMode,
        emergency_stop: bool,
        tool_enabled: bool,
        tool_risk: RiskLevel,
        tool_requires_approval_flag: bool,
        tool_max_mode: AutonomyMode,
    ) -> PermissionDecision {
        if emergency_stop {
            return PermissionDecision::Deny {
                reason: "Emergency stop is active. Reset emergency stop before running actions."
                    .into(),
            };
        }

        if !tool_enabled {
            return PermissionDecision::Deny {
                reason: "Tool is disabled in Tool Permissions.".into(),
            };
        }

        // ASK mode never executes actions or mutates the machine.
        if active_mode == AutonomyMode::Ask {
            return PermissionDecision::Deny {
                reason: "ASK mode permits planning and Q&A only; tool execution is blocked.".into(),
            };
        }

        if active_mode.rank() > tool_max_mode.rank() {
            return PermissionDecision::RequireApproval {
                reason: format!(
                    "Tool max autonomy mode is {} while active mode is {}.",
                    tool_max_mode.as_str(),
                    active_mode.as_str()
                ),
            };
        }

        // Hard safety invariant: high-risk categories always require explicit approval.
        if tool_risk.always_requires_approval() {
            return PermissionDecision::RequireApproval {
                reason: format!(
                    "Operation risk ({tool_risk:?}) always requires explicit user approval."
                ),
            };
        }

        if tool_requires_approval_flag || active_mode == AutonomyMode::Assist {
            return PermissionDecision::RequireApproval {
                reason: "ASSIST mode or tool policy requires explicit user approval.".into(),
            };
        }

        PermissionDecision::Allow
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ask_mode_blocks_execution() {
        let decision = PermissionEngine::evaluate(
            AutonomyMode::Ask,
            false,
            true,
            RiskLevel::ReadOnly,
            false,
            AutonomyMode::Autonomous,
        );
        assert!(matches!(decision, PermissionDecision::Deny { .. }));
    }

    #[test]
    fn destructive_always_requires_approval_even_in_autonomous() {
        let decision = PermissionEngine::evaluate(
            AutonomyMode::Autonomous,
            false,
            true,
            RiskLevel::Destructive,
            false,
            AutonomyMode::Autonomous,
        );
        assert!(matches!(decision, PermissionDecision::RequireApproval { .. }));
    }

    #[test]
    fn emergency_stop_denies_everything() {
        let decision = PermissionEngine::evaluate(
            AutonomyMode::Autonomous,
            true,
            true,
            RiskLevel::ReadOnly,
            false,
            AutonomyMode::Autonomous,
        );
        assert!(matches!(decision, PermissionDecision::Deny { .. }));
    }

    #[test]
    fn autonomous_allows_safe_enabled_tool() {
        let decision = PermissionEngine::evaluate(
            AutonomyMode::Autonomous,
            false,
            true,
            RiskLevel::ReadOnly,
            false,
            AutonomyMode::Autonomous,
        );
        assert_eq!(decision, PermissionDecision::Allow);
    }

    #[test]
    fn assist_requires_approval_for_safe_local_actions() {
        let decision = PermissionEngine::evaluate(
            AutonomyMode::Assist,
            false,
            true,
            RiskLevel::ReadOnly,
            false,
            AutonomyMode::Autonomous,
        );
        assert!(matches!(decision, PermissionDecision::RequireApproval { .. }));
    }

    #[test]
    fn disabled_tools_are_denied_in_every_autonomy_mode() {
        for mode in [AutonomyMode::Ask, AutonomyMode::Assist, AutonomyMode::Autonomous] {
            let decision = PermissionEngine::evaluate(
                mode, false, false, RiskLevel::ReadOnly, false, AutonomyMode::Autonomous,
            );
            assert!(matches!(decision, PermissionDecision::Deny { .. }));
        }
    }

    #[test]
    fn high_risk_operations_never_become_automatic() {
        for mode in [AutonomyMode::Assist, AutonomyMode::Autonomous] {
            for risk in [RiskLevel::Destructive, RiskLevel::ExternalComm, RiskLevel::SystemSensitive] {
                let decision = PermissionEngine::evaluate(
                    mode, false, true, risk, false, AutonomyMode::Autonomous,
                );
                assert!(matches!(decision, PermissionDecision::RequireApproval { .. }));
            }
        }
    }

    #[test]
    fn emergency_stop_takes_precedence_over_every_other_permission() {
        for mode in [AutonomyMode::Ask, AutonomyMode::Assist, AutonomyMode::Autonomous] {
            let decision = PermissionEngine::evaluate(
                mode, true, true, RiskLevel::ReadOnly, false, AutonomyMode::Autonomous,
            );
            assert!(matches!(decision, PermissionDecision::Deny { .. }));
        }
    }
}
