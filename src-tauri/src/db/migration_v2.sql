-- AURA SQLite Migration v2 (Milestone 2 — Intelligence Core)
-- Additive migration: preserves all existing v1 tables and data intact.

CREATE TABLE IF NOT EXISTS approvals (
    id TEXT PRIMARY KEY,
    task_id TEXT,
    conversation_id TEXT,
    run_id TEXT,
    step_index INTEGER NOT NULL CHECK (step_index >= 0),
    tool_id TEXT NOT NULL,
    args_json TEXT NOT NULL,
    args_sha256 TEXT NOT NULL CHECK (length(args_sha256) = 64),
    reason TEXT NOT NULL,
    risk_level TEXT NOT NULL CHECK (risk_level IN ('read_only', 'modify_local', 'destructive', 'external_comm', 'system_sensitive')),
    status TEXT NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'approved', 'rejected', 'executed', 'expired', 'cancelled')),
    result_summary TEXT,
    created_at TEXT NOT NULL,
    resolved_at TEXT,
    expires_at TEXT NOT NULL,
    FOREIGN KEY (task_id) REFERENCES tasks(id) ON DELETE SET NULL,
    FOREIGN KEY (conversation_id) REFERENCES conversations(id) ON DELETE SET NULL
);

CREATE INDEX IF NOT EXISTS idx_approvals_status
    ON approvals(status, expires_at);

CREATE INDEX IF NOT EXISTS idx_approvals_run
    ON approvals(run_id, step_index);
