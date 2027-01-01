use serde::Serialize;

use crate::modules::permission_engine::AutonomyMode;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentStatus {
    pub state: &'static str,
    pub autonomy_mode: AutonomyMode,
    pub emergency_stop_active: bool,
    pub milestone: &'static str,
    pub active_modules: Vec<ModuleBoundaryStatus>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleBoundaryStatus {
    pub name: &'static str,
    pub status: &'static str,
    pub summary: &'static str,
}

/// Agent Core orchestrates reasoning, planning, permission checks, and tool dispatch.
/// Milestone 1 establishes the orchestration boundary and strict separation from tool execution.
pub struct AgentCore;

impl AgentCore {
    pub fn status(autonomy_mode: AutonomyMode, emergency_stop_active: bool) -> AgentStatus {
        let state = if emergency_stop_active {
            "halted"
        } else {
            "idle"
        };

        AgentStatus {
            state,
            autonomy_mode,
            emergency_stop_active,
            milestone: "Milestone 2 — Safe Tool Execution",
            active_modules: vec![
                ModuleBoundaryStatus {
                    name: "Agent Core",
                    status: "partial",
                    summary: "Boundary, status, and emergency-stop coordination active; LLM loop planned for M2.",
                },
                ModuleBoundaryStatus {
                    name: "Planner",
                    status: "planned",
                    summary: "Plan step schema defined; goal decomposition arrives in M2.",
                },
                ModuleBoundaryStatus {
                    name: "Model Manager",
                    status: "implemented",
                    summary: "Local loopback Ollama detection, version probe, and model listing active.",
                },
                ModuleBoundaryStatus {
                    name: "Tool Manager",
                    status: "implemented",
                    summary: "Registered safe tools, strict persisted permissions, and Rust-only execution dispatch active.",
                },
                ModuleBoundaryStatus {
                    name: "Permission Engine",
                    status: "implemented",
                    summary: "ASK/ASSIST/AUTONOMOUS policy engine enforced outside the LLM.",
                },
                ModuleBoundaryStatus {
                    name: "Memory Manager",
                    status: "implemented",
                    summary: "SQLite user-controlled CRUD for approved memories.",
                },
                ModuleBoundaryStatus {
                    name: "File Intelligence",
                    status: "partial",
                    summary: "Authorised-path allow-list and traversal guards implemented; indexing in M3.",
                },
                ModuleBoundaryStatus {
                    name: "Windows Agent",
                    status: "partial",
                    summary: "Safe read-only OS metadata snapshot; command runner planned with approval gate.",
                },
                ModuleBoundaryStatus {
                    name: "Task Engine",
                    status: "implemented",
                    summary: "SQLite-backed task records and status transitions.",
                },
                ModuleBoundaryStatus {
                    name: "Verification Engine",
                    status: "implemented",
                    summary: "Tool results are checked against fresh SQLite state and validated system snapshots.",
                },
                ModuleBoundaryStatus {
                    name: "Activity Logger",
                    status: "implemented",
                    summary: "Persistent SQLite execution & security audit log.",
                },
            ],
        }
    }
}
