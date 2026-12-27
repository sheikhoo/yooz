CREATE TABLE IF NOT EXISTS applications (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    artifact_type TEXT NOT NULL,
    version TEXT,
    status TEXT NOT NULL,
    java_home TEXT,
    jvm_args TEXT NOT NULL,
    application_args TEXT NOT NULL,
    working_directory TEXT,
    env_json TEXT NOT NULL,
    jar_path TEXT NOT NULL,
    backend_address TEXT,
    health_json TEXT NOT NULL,
    restart_json TEXT NOT NULL,
    auto_start INTEGER NOT NULL,
    startup_timeout_seconds INTEGER NOT NULL,
    shutdown_timeout_seconds INTEGER NOT NULL,
    deployment_id TEXT,
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL,
    revision INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS deployments (
    id TEXT PRIMARY KEY,
    application_id TEXT NOT NULL,
    artifact_name TEXT NOT NULL,
    artifact_type TEXT NOT NULL,
    artifact_checksum TEXT,
    version TEXT,
    storage_path TEXT NOT NULL,
    status TEXT NOT NULL,
    created_at TEXT NOT NULL,
    activated_at TEXT,
    created_by TEXT
);

CREATE TABLE IF NOT EXISTS operations (
    id TEXT PRIMARY KEY,
    type TEXT NOT NULL,
    target_type TEXT NOT NULL,
    target_id TEXT NOT NULL,
    status TEXT NOT NULL,
    progress INTEGER,
    created_at TEXT NOT NULL,
    started_at TEXT,
    completed_at TEXT,
    result_summary TEXT,
    safe_error_code TEXT,
    safe_error_message TEXT
);

CREATE TABLE IF NOT EXISTS events (
    id TEXT PRIMARY KEY,
    type TEXT NOT NULL,
    timestamp TEXT NOT NULL,
    server_id TEXT NOT NULL,
    application_id TEXT,
    data_json TEXT NOT NULL
);

CREATE INDEX IF NOT EXISTS idx_operations_created_at ON operations(created_at);
CREATE INDEX IF NOT EXISTS idx_deployments_application_id ON deployments(application_id);
CREATE INDEX IF NOT EXISTS idx_events_timestamp ON events(timestamp);
