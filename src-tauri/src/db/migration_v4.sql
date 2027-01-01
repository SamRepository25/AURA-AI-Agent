CREATE TABLE IF NOT EXISTS agent_runs (
    id TEXT PRIMARY KEY,
    goal TEXT NOT NULL,
    model_name TEXT NOT NULL,
    autonomy_mode TEXT NOT NULL CHECK (autonomy_mode IN ('ASK', 'ASSIST', 'AUTONOMOUS')),
    status TEXT NOT NULL CHECK (status IN ('planned', 'completed', 'awaiting_approval', 'cancelled', 'halted', 'failed')),
    result_json TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS idx_agent_runs_status_updated
    ON agent_runs(status, updated_at DESC);
