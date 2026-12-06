-- Initial SmartMediaPlayer SQLite schema (v1)

CREATE TABLE IF NOT EXISTS media_servers (
    id TEXT PRIMARY KEY NOT NULL,
    name TEXT NOT NULL,
    server_type TEXT NOT NULL CHECK (server_type IN ('emby', 'plex')),
    base_url TEXT NOT NULL,
    external_server_id TEXT,
    server_version TEXT,
    user_id TEXT,
    username TEXT,
    encrypted_token TEXT NOT NULL,
    client_id TEXT NOT NULL,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS app_settings (
    key TEXT PRIMARY KEY NOT NULL,
    value_json TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS transcode_jobs (
    job_id TEXT PRIMARY KEY NOT NULL,
    session_id TEXT NOT NULL,
    source_ref TEXT NOT NULL,
    target_json TEXT NOT NULL,
    status TEXT NOT NULL,
    active_acceleration TEXT NOT NULL,
    fallback_used INTEGER NOT NULL DEFAULT 0,
    progress_percent REAL,
    pid INTEGER,
    exit_code INTEGER,
    error_details TEXT,
    output_dir TEXT NOT NULL,
    started_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS playback_history (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    session_id TEXT NOT NULL,
    server_id TEXT NOT NULL,
    external_item_id TEXT NOT NULL,
    title TEXT NOT NULL,
    method TEXT NOT NULL,
    reason TEXT NOT NULL,
    position_secs REAL NOT NULL DEFAULT 0,
    duration_secs REAL,
    updated_at TEXT NOT NULL,
    UNIQUE(server_id, external_item_id)
);
