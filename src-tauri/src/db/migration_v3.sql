-- Milestone 3: bounded local file metadata index.
CREATE TABLE IF NOT EXISTS file_index (
    root_id TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    name TEXT NOT NULL,
    extension TEXT NOT NULL DEFAULT '',
    size_bytes INTEGER NOT NULL CHECK (size_bytes >= 0),
    modified_at TEXT,
    indexed_at TEXT NOT NULL,
    PRIMARY KEY (root_id, relative_path),
    FOREIGN KEY (root_id) REFERENCES authorized_paths(id) ON DELETE CASCADE
);
CREATE INDEX IF NOT EXISTS idx_file_index_name ON file_index(root_id, name COLLATE NOCASE);
CREATE INDEX IF NOT EXISTS idx_file_index_extension ON file_index(root_id, extension);
