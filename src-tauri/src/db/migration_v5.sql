CREATE TABLE IF NOT EXISTS agent_resume_claims (
    approval_id TEXT PRIMARY KEY,
    run_id TEXT NOT NULL,
    claimed_at TEXT NOT NULL,
    FOREIGN KEY (run_id) REFERENCES agent_runs(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_agent_resume_claims_run ON agent_resume_claims(run_id);
