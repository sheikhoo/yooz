//! SQLite metadata store and migrations.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::{params, Connection, OptionalExtension};
use yooz_core::{ApplicationConfig, HealthCheckConfig, RestartPolicyConfig};

use crate::error::ApiError;
use crate::models::{DeploymentResource, EventResource, OperationResource, StoredApplication};
use crate::secrets::SecretKeyring;
use crate::timeutil::now_utc;

const MIGRATION_001: &str = include_str!("../migrations/001_init.sql");
const MIGRATION_002: &str = include_str!("../migrations/002_deployments.sql");
const MIGRATION_003: &str = include_str!("../migrations/003_auth_audit.sql");
const MIGRATION_004: &str = include_str!("../migrations/004_war_context.sql");
const MIGRATION_005: &str = include_str!("../migrations/005_server_identity.sql");
const MAX_OPERATION_ROWS: i64 = 1000;
const MAX_EVENT_ROWS: i64 = 1000;
const MAX_AUDIT_ROWS: i64 = 2000;

/// Fields recorded for one audit event.
pub struct AuditWrite<'a> {
    /// Actor username or `anonymous`.
    pub actor: &'a str,
    /// Action name.
    pub action: &'a str,
    /// Optional target type.
    pub target_type: Option<&'a str>,
    /// Optional target identifier.
    pub target_id: Option<&'a str>,
    /// Request identifier.
    pub request_id: &'a str,
    /// Result token such as `SUCCESS`.
    pub result: &'a str,
    /// Safe metadata payload.
    pub metadata: &'a serde_json::Value,
}

/// Thread-safe SQLite store.
#[derive(Clone)]
pub struct Store {
    path: PathBuf,
    conn: Arc<Mutex<Connection>>,
    secrets: SecretKeyring,
}

impl Store {
    /// Open or create the database and apply migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, ApiError> {
        Self::open_with_secrets(path, SecretKeyring::load(None, None)?)
    }

    /// Open the database using the configured secrets key location.
    pub fn open_configured(storage: &yooz_core::StorageConfig) -> Result<Self, ApiError> {
        Self::open_with_secrets(
            &storage.database,
            SecretKeyring::load(storage.secrets_key_file.as_deref(), Some(&storage.data_dir))?,
        )
    }

    /// Open the database with an explicit keyring. Used by tests.
    pub fn open_with_secrets(
        path: impl AsRef<Path>,
        secrets: SecretKeyring,
    ) -> Result<Self, ApiError> {
        let path = path.as_ref().to_path_buf();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| ApiError::Internal(error.to_string()))?;
        }
        let conn =
            Connection::open(&path).map_err(|error| ApiError::Internal(error.to_string()))?;
        conn.execute_batch(
            "PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL; PRAGMA busy_timeout = 5000;",
        )
        .map_err(|error| ApiError::Internal(error.to_string()))?;
        migrate(&conn)?;
        ensure_server_identity(&conn)?;
        migrate_env_secrets(&conn, &secrets)?;
        Ok(Self {
            path,
            conn: Arc::new(Mutex::new(conn)),
            secrets,
        })
    }

    /// Stable identifier for this YOOZ instance.
    pub fn server_id(&self) -> Result<String, ApiError> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT server_id FROM server_identity WHERE id = 1",
                [],
                |row| row.get(0),
            )
            .map_err(|error| ApiError::Internal(error.to_string()))
        })
    }

    /// Database path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn with_conn<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, ApiError>,
    ) -> Result<T, ApiError> {
        let conn = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        f(&conn)
    }

    /// Insert or ignore a TOML application during startup seed.
    pub fn seed_application(&self, config: &ApplicationConfig) -> Result<(), ApiError> {
        self.with_conn(|conn| {
            if application_exists(conn, &config.id)? {
                return Ok(());
            }
            insert_application(
                conn,
                config,
                None,
                config.backend_address.clone(),
                &self.secrets,
            )?;
            insert_registered_deployment(conn, config)?;
            Ok(())
        })
    }

    /// Create an application record.
    pub fn create_application(
        &self,
        config: &ApplicationConfig,
        version: Option<String>,
        backend_address: Option<String>,
    ) -> Result<StoredApplication, ApiError> {
        self.with_conn(|conn| {
            if application_exists(conn, &config.id)? {
                return Err(ApiError::Conflict(format!(
                    "application '{}' already exists",
                    config.id
                )));
            }
            insert_application(conn, config, version, backend_address, &self.secrets)?;
            insert_registered_deployment(conn, config)?;
            load_application(conn, &config.id, &self.secrets)?
                .ok_or_else(|| ApiError::Internal("created application missing".to_owned()))
        })
    }

    /// Load one application.
    pub fn get_application(&self, id: &str) -> Result<Option<StoredApplication>, ApiError> {
        self.with_conn(|conn| load_application(conn, id, &self.secrets))
    }

    /// Load every stored application, ordered by id.
    pub fn all_applications(&self) -> Result<Vec<StoredApplication>, ApiError> {
        self.list_applications(1, 100)
            .and_then(|(mut items, total)| {
                if total <= 100 {
                    return Ok(items);
                }
                let pages = total.div_ceil(100) as u32;
                for page in 2..=pages {
                    let (more, _) = self.list_applications(page, 100)?;
                    items.extend(more);
                }
                Ok(items)
            })
    }

    /// List applications with pagination, ordered by id.
    pub fn list_applications(
        &self,
        page: u32,
        size: u32,
    ) -> Result<(Vec<StoredApplication>, u64), ApiError> {
        self.with_conn(|conn| {
            let total: i64 =
                conn.query_row("SELECT COUNT(*) FROM applications", [], |row| row.get(0))?;
            let offset = i64::from(page.saturating_sub(1) * size);
            let mut stmt =
                conn.prepare("SELECT id FROM applications ORDER BY id LIMIT ?1 OFFSET ?2")?;
            let ids = stmt
                .query_map(params![size, offset], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut items = Vec::new();
            for id in ids {
                if let Some(item) = load_application(conn, &id, &self.secrets)? {
                    items.push(item);
                }
            }
            Ok((items, total as u64))
        })
    }

    /// Delete an application and its deployments.
    pub fn delete_application(&self, id: &str) -> Result<bool, ApiError> {
        self.with_conn(|conn| {
            conn.execute(
                "DELETE FROM deployments WHERE application_id = ?1",
                params![id],
            )?;
            let changed = conn.execute("DELETE FROM applications WHERE id = ?1", params![id])?;
            Ok(changed > 0)
        })
    }

    /// Update persisted application status.
    pub fn update_status(&self, id: &str, status: &str) -> Result<(), ApiError> {
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE applications SET status = ?1, updated_at = ?2, revision = revision + 1 WHERE id = ?3",
                params![status, now_utc(), id],
            )?;
            Ok(())
        })
    }

    /// List deployments.
    pub fn list_deployments(
        &self,
        page: u32,
        size: u32,
    ) -> Result<(Vec<DeploymentResource>, u64), ApiError> {
        self.with_conn(|conn| {
            let total: i64 = conn.query_row("SELECT COUNT(*) FROM deployments", [], |row| row.get(0))?;
            let offset = i64::from(page.saturating_sub(1) * size);
            let mut stmt = conn.prepare(
                "SELECT id, application_id, artifact_name, artifact_type, artifact_checksum, version, storage_path, status, created_at, activated_at, size_bytes, previous_deployment_id
                 FROM deployments ORDER BY created_at DESC, id LIMIT ?1 OFFSET ?2",
            )?;
            let items = stmt
                .query_map(params![size, offset], map_deployment)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok((items, total as u64))
        })
    }

    /// Load one deployment.
    pub fn get_deployment(&self, id: &str) -> Result<Option<DeploymentResource>, ApiError> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, application_id, artifact_name, artifact_type, artifact_checksum, version, storage_path, status, created_at, activated_at, size_bytes, previous_deployment_id
                 FROM deployments WHERE id = ?1",
                params![id],
                map_deployment,
            )
            .optional()
            .map_err(ApiError::from)
        })
    }

    /// Insert a new operation in ACCEPTED state.
    pub fn create_operation(
        &self,
        operation_type: &str,
        target_type: &str,
        target_id: &str,
    ) -> Result<OperationResource, ApiError> {
        let id = format!("op-{}", uuid::Uuid::new_v4());
        let created = now_utc();
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO operations (id, type, target_type, target_id, status, created_at)
                 VALUES (?1, ?2, ?3, ?4, 'ACCEPTED', ?5)",
                params![id, operation_type, target_type, target_id, created],
            )?;
            prune_operations(conn)?;
            load_operation(conn, &id)?
                .ok_or_else(|| ApiError::Internal("created operation missing".to_owned()))
        })
    }

    /// Update an operation.
    pub fn update_operation(
        &self,
        id: &str,
        status: &str,
        summary: Option<&str>,
        error_code: Option<&str>,
        error_message: Option<&str>,
        completed: bool,
    ) -> Result<(), ApiError> {
        let now = now_utc();
        self.with_conn(|conn| {
            if status == "RUNNING" {
                conn.execute(
                    "UPDATE operations SET status = ?1, started_at = COALESCE(started_at, ?2) WHERE id = ?3",
                    params![status, now, id],
                )?;
            } else {
                conn.execute(
                    "UPDATE operations SET status = ?1, completed_at = CASE WHEN ?2 THEN ?3 ELSE completed_at END,
                     result_summary = COALESCE(?4, result_summary), safe_error_code = ?5, safe_error_message = ?6
                     WHERE id = ?7",
                    params![status, completed, now, summary, error_code, error_message, id],
                )?;
            }
            Ok(())
        })
    }

    /// Load one operation.
    pub fn get_operation(&self, id: &str) -> Result<Option<OperationResource>, ApiError> {
        self.with_conn(|conn| load_operation(conn, id))
    }

    /// List operations.
    pub fn list_operations(
        &self,
        page: u32,
        size: u32,
    ) -> Result<(Vec<OperationResource>, u64), ApiError> {
        self.with_conn(|conn| {
            let total: i64 =
                conn.query_row("SELECT COUNT(*) FROM operations", [], |row| row.get(0))?;
            let offset = i64::from(page.saturating_sub(1) * size);
            let mut stmt = conn.prepare(
                "SELECT id FROM operations ORDER BY created_at DESC, id LIMIT ?1 OFFSET ?2",
            )?;
            let ids = stmt
                .query_map(params![size, offset], |row| row.get::<_, String>(0))?
                .collect::<Result<Vec<_>, _>>()?;
            let mut items = Vec::new();
            for id in ids {
                if let Some(item) = load_operation(conn, &id)? {
                    items.push(item);
                }
            }
            Ok((items, total as u64))
        })
    }

    /// Mark in-flight operations failed after a restart.
    pub fn fail_incomplete_operations(&self) -> Result<(), ApiError> {
        let now = now_utc();
        self.with_conn(|conn| {
            conn.execute(
                "UPDATE operations SET status = 'FAILED', completed_at = ?1, safe_error_code = 'SERVER_RESTARTED',
                 safe_error_message = 'operation did not finish before the server restarted'
                 WHERE status IN ('ACCEPTED', 'RUNNING')",
                params![now],
            )?;
            Ok(())
        })
    }

    /// Persist an event.
    pub fn insert_event(&self, event: &EventResource) -> Result<(), ApiError> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO events (id, type, timestamp, server_id, application_id, data_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    event.event_id,
                    event.r#type,
                    event.timestamp,
                    event.server_id,
                    event.application_id,
                    event.data.to_string()
                ],
            )?;
            prune_events(conn)?;
            Ok(())
        })
    }

    /// Insert a validated uploaded deployment in `VALIDATED` state.
    pub fn insert_uploaded_deployment(
        &self,
        deployment: &DeploymentResource,
        created_by: &str,
    ) -> Result<DeploymentResource, ApiError> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO deployments (
                    id, application_id, artifact_name, artifact_type, artifact_checksum, version,
                    storage_path, status, created_at, activated_at, created_by, size_bytes, previous_deployment_id
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)",
                params![
                    deployment.id,
                    deployment.application_id,
                    deployment.artifact_name,
                    deployment.artifact_type,
                    deployment.artifact_checksum,
                    deployment.version,
                    deployment.storage_path,
                    deployment.status,
                    deployment.created_at,
                    deployment.activated_at,
                    created_by,
                    deployment.size_bytes,
                    deployment.previous_deployment_id
                ],
            )?;
            load_deployment(conn, &deployment.id)?
                .ok_or_else(|| ApiError::Internal("created deployment missing".to_owned()))
        })
    }

    /// Atomically activate a deployment and update the application artifact path.
    pub fn activate_deployment(
        &self,
        deployment_id: &str,
    ) -> Result<(DeploymentResource, Option<String>), ApiError> {
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            let target = load_deployment(&tx, deployment_id)?.ok_or_else(|| {
                ApiError::NotFound(format!("deployment '{deployment_id}' was not found"))
            })?;
            if !matches!(
                target.status.as_str(),
                "VALIDATED" | "REGISTERED" | "SUPERSEDED" | "ACTIVE"
            ) {
                return Err(ApiError::Conflict(format!(
                    "deployment '{deployment_id}' cannot be activated from {}",
                    target.status
                )));
            }
            let current_active: Option<String> = tx
                .query_row(
                    "SELECT deployment_id FROM applications WHERE id = ?1",
                    params![target.application_id],
                    |row| row.get(0),
                )
                .optional()?
                .flatten();
            if current_active.as_deref() == Some(deployment_id) {
                tx.execute(
                    "UPDATE deployments SET status = 'ACTIVE', activated_at = COALESCE(activated_at, ?1) WHERE id = ?2",
                    params![now_utc(), deployment_id],
                )?;
                tx.commit()?;
                let updated = load_deployment(conn, deployment_id)?
                    .ok_or_else(|| ApiError::Internal("activated deployment missing".to_owned()))?;
                return Ok((updated, current_active));
            }
            if let Some(active_id) = &current_active {
                tx.execute(
                    "UPDATE deployments SET status = 'SUPERSEDED' WHERE id = ?1",
                    params![active_id],
                )?;
            }
            let now = now_utc();
            tx.execute(
                "UPDATE deployments SET status = 'ACTIVE', activated_at = ?1, previous_deployment_id = ?2 WHERE id = ?3",
                params![now, current_active, deployment_id],
            )?;
            tx.execute(
                "UPDATE applications SET jar_path = ?1, deployment_id = ?2, version = COALESCE(?3, version),
                 updated_at = ?4, revision = revision + 1 WHERE id = ?5",
                params![
                    target.storage_path,
                    deployment_id,
                    target.version,
                    now,
                    target.application_id
                ],
            )?;
            tx.commit()?;
            let updated = load_deployment(conn, deployment_id)?
                .ok_or_else(|| ApiError::Internal("activated deployment missing".to_owned()))?;
            Ok((updated, current_active))
        })
    }

    /// Restore a previous deployment after a failed activation.
    pub fn restore_activation(
        &self,
        application_id: &str,
        failed_deployment_id: &str,
        previous_deployment_id: Option<&str>,
    ) -> Result<(), ApiError> {
        self.with_conn(|conn| {
            let tx = conn.unchecked_transaction()?;
            tx.execute(
                "UPDATE deployments SET status = 'VALIDATED', activated_at = NULL WHERE id = ?1",
                params![failed_deployment_id],
            )?;
            if let Some(previous) = previous_deployment_id {
                let previous_row = load_deployment(&tx, previous)?.ok_or_else(|| {
                    ApiError::Internal("previous deployment missing during restore".to_owned())
                })?;
                tx.execute(
                    "UPDATE deployments SET status = 'ACTIVE' WHERE id = ?1",
                    params![previous],
                )?;
                tx.execute(
                    "UPDATE applications SET jar_path = ?1, deployment_id = ?2, version = COALESCE(?3, version),
                     updated_at = ?4, revision = revision + 1 WHERE id = ?5",
                    params![
                        previous_row.storage_path,
                        previous,
                        previous_row.version,
                        now_utc(),
                        application_id
                    ],
                )?;
            }
            tx.commit()?;
            Ok(())
        })
    }

    /// Return deployments for one application, newest first.
    pub fn deployments_for_application(
        &self,
        application_id: &str,
    ) -> Result<Vec<DeploymentResource>, ApiError> {
        self.with_conn(|conn| {
            let mut stmt = conn.prepare(
                "SELECT id, application_id, artifact_name, artifact_type, artifact_checksum, version, storage_path, status, created_at, activated_at, size_bytes, previous_deployment_id
                 FROM deployments WHERE application_id = ?1 ORDER BY created_at DESC, id",
            )?;
            let items = stmt
                .query_map(params![application_id], map_deployment)?
                .collect::<Result<Vec<_>, _>>()?;
            Ok(items)
        })
    }

    /// Delete a non-active deployment metadata row.
    pub fn delete_deployment(&self, id: &str) -> Result<Option<DeploymentResource>, ApiError> {
        self.with_conn(|conn| {
            let item = load_deployment(conn, id)?;
            if let Some(deployment) = &item {
                if deployment.status == "ACTIVE" {
                    return Err(ApiError::Conflict(
                        "active deployments cannot be deleted".to_owned(),
                    ));
                }
                conn.execute("DELETE FROM deployments WHERE id = ?1", params![id])?;
            }
            Ok(item)
        })
    }

    /// Number of local user accounts.
    pub fn user_count(&self) -> Result<u64, ApiError> {
        self.with_conn(|conn| {
            let count: i64 = conn.query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))?;
            Ok(count as u64)
        })
    }

    /// Create a local user with an already hashed password.
    pub fn create_user(
        &self,
        username: &str,
        password_hash: &str,
        role: &str,
    ) -> Result<String, ApiError> {
        crate::auth::Role::parse(role)?;
        self.with_conn(|conn| {
            let id = format!("user-{}", uuid::Uuid::new_v4());
            let now = now_utc();
            conn.execute(
                "INSERT INTO users (id, username, password_hash, role, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
                params![id, username, password_hash, role, now],
            )
            .map_err(|error| {
                if error.to_string().contains("UNIQUE") {
                    ApiError::Conflict(format!("user '{username}' already exists"))
                } else {
                    ApiError::from(error)
                }
            })?;
            Ok(id)
        })
    }

    /// Look up a user by username.
    pub fn find_user(
        &self,
        username: &str,
    ) -> Result<Option<(String, String, String, String)>, ApiError> {
        self.with_conn(|conn| {
            conn.query_row(
                "SELECT id, username, password_hash, role FROM users WHERE username = ?1",
                params![username],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(ApiError::from)
        })
    }

    /// Persist a session token hash.
    pub fn insert_session(
        &self,
        token_hash: &str,
        user_id: &str,
        expires_at: &str,
    ) -> Result<(), ApiError> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO sessions (token_hash, user_id, created_at, expires_at)
                 VALUES (?1, ?2, ?3, ?4)",
                params![token_hash, user_id, now_utc(), expires_at],
            )?;
            conn.execute(
                "DELETE FROM sessions WHERE expires_at < ?1",
                params![now_utc()],
            )?;
            Ok(())
        })
    }

    /// Resolve a session token hash to a principal if it is still valid.
    pub fn principal_for_token(
        &self,
        token_hash: &str,
    ) -> Result<Option<crate::auth::Principal>, ApiError> {
        self.with_conn(|conn| {
            let row = conn
                .query_row(
                    "SELECT users.id, users.username, users.role, sessions.expires_at
                     FROM sessions JOIN users ON users.id = sessions.user_id
                     WHERE sessions.token_hash = ?1",
                    params![token_hash],
                    |row| {
                        Ok((
                            row.get::<_, String>(0)?,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get::<_, String>(3)?,
                        ))
                    },
                )
                .optional()?;
            let Some((user_id, username, role, expires_at)) = row else {
                return Ok(None);
            };
            if expires_at < now_utc() {
                conn.execute(
                    "DELETE FROM sessions WHERE token_hash = ?1",
                    params![token_hash],
                )?;
                return Ok(None);
            }
            Ok(Some(crate::auth::Principal {
                user_id,
                username,
                role: crate::auth::Role::parse(&role)?,
            }))
        })
    }

    /// Delete a session.
    pub fn delete_session(&self, token_hash: &str) -> Result<(), ApiError> {
        self.with_conn(|conn| {
            conn.execute(
                "DELETE FROM sessions WHERE token_hash = ?1",
                params![token_hash],
            )?;
            Ok(())
        })
    }

    /// Append an audit event and prune old rows.
    pub fn insert_audit(&self, event: AuditWrite<'_>) -> Result<(), ApiError> {
        self.with_conn(|conn| {
            conn.execute(
                "INSERT INTO audit_events
                 (id, timestamp, actor, action, target_type, target_id, request_id, result, metadata_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    format!("aud-{}", uuid::Uuid::new_v4()),
                    now_utc(),
                    event.actor,
                    event.action,
                    event.target_type,
                    event.target_id,
                    event.request_id,
                    event.result,
                    event.metadata.to_string()
                ],
            )?;
            conn.execute(
                "DELETE FROM audit_events WHERE id NOT IN (
                    SELECT id FROM audit_events ORDER BY timestamp DESC, id LIMIT ?1
                )",
                params![MAX_AUDIT_ROWS],
            )?;
            Ok(())
        })
    }

    /// List audit events newest first.
    pub fn list_audit(
        &self,
        page: u32,
        size: u32,
    ) -> Result<(Vec<serde_json::Value>, u64), ApiError> {
        self.with_conn(|conn| {
            let total: i64 =
                conn.query_row("SELECT COUNT(*) FROM audit_events", [], |row| row.get(0))?;
            let offset = i64::from(page.saturating_sub(1) * size);
            let mut stmt = conn.prepare(
                "SELECT id, timestamp, actor, action, target_type, target_id, request_id, result, metadata_json
                 FROM audit_events ORDER BY timestamp DESC, id LIMIT ?1 OFFSET ?2",
            )?;
            let rows = stmt.query_map(params![size, offset], |row| {
                let metadata: String = row.get(8)?;
                Ok(serde_json::json!({
                    "id": row.get::<_, String>(0)?,
                    "timestamp": row.get::<_, String>(1)?,
                    "actor": row.get::<_, String>(2)?,
                    "action": row.get::<_, String>(3)?,
                    "targetType": row.get::<_, Option<String>>(4)?,
                    "targetId": row.get::<_, Option<String>>(5)?,
                    "requestId": row.get::<_, Option<String>>(6)?,
                    "result": row.get::<_, String>(7)?,
                    "metadata": serde_json::from_str::<serde_json::Value>(&metadata).unwrap_or(serde_json::json!({})),
                }))
            })?;
            let mut items = Vec::new();
            for row in rows {
                items.push(row?);
            }
            Ok((items, total as u64))
        })
    }
}

fn load_deployment(conn: &Connection, id: &str) -> Result<Option<DeploymentResource>, ApiError> {
    conn.query_row(
        "SELECT id, application_id, artifact_name, artifact_type, artifact_checksum, version, storage_path, status, created_at, activated_at, size_bytes, previous_deployment_id
         FROM deployments WHERE id = ?1",
        params![id],
        map_deployment,
    )
    .optional()
    .map_err(ApiError::from)
}

fn migrate(conn: &Connection) -> Result<(), ApiError> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            applied_at TEXT NOT NULL
        );",
    )?;
    let applied: Option<i64> = conn
        .query_row(
            "SELECT version FROM schema_migrations WHERE version = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if applied.is_none() {
        conn.execute_batch(MIGRATION_001)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (1, ?1)",
            params![now_utc()],
        )?;
    }
    let applied_002: Option<i64> = conn
        .query_row(
            "SELECT version FROM schema_migrations WHERE version = 2",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if applied_002.is_none() {
        conn.execute_batch(MIGRATION_002)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (2, ?1)",
            params![now_utc()],
        )?;
    }
    let applied_003: Option<i64> = conn
        .query_row(
            "SELECT version FROM schema_migrations WHERE version = 3",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if applied_003.is_none() {
        conn.execute_batch(MIGRATION_003)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (3, ?1)",
            params![now_utc()],
        )?;
    }
    let applied_004: Option<i64> = conn
        .query_row(
            "SELECT version FROM schema_migrations WHERE version = 4",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if applied_004.is_none() {
        conn.execute_batch(MIGRATION_004)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (4, ?1)",
            params![now_utc()],
        )?;
    }
    let applied_005: Option<i64> = conn
        .query_row(
            "SELECT version FROM schema_migrations WHERE version = 5",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if applied_005.is_none() {
        conn.execute_batch(MIGRATION_005)?;
        conn.execute(
            "INSERT INTO schema_migrations (version, applied_at) VALUES (5, ?1)",
            params![now_utc()],
        )?;
    }
    Ok(())
}

fn ensure_server_identity(conn: &Connection) -> Result<(), ApiError> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT server_id FROM server_identity WHERE id = 1",
            [],
            |row| row.get(0),
        )
        .optional()?;
    if existing.is_none() {
        conn.execute(
            "INSERT INTO server_identity (id, server_id, created_at) VALUES (1, ?1, ?2)",
            params![uuid::Uuid::new_v4().to_string(), now_utc()],
        )?;
    }
    Ok(())
}

fn application_exists(conn: &Connection, id: &str) -> Result<bool, ApiError> {
    let found: Option<String> = conn
        .query_row(
            "SELECT id FROM applications WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(found.is_some())
}

fn insert_application(
    conn: &Connection,
    config: &ApplicationConfig,
    version: Option<String>,
    backend_address: Option<String>,
    secrets: &SecretKeyring,
) -> Result<(), ApiError> {
    let now = now_utc();
    conn.execute(
        "INSERT INTO applications (
            id, name, artifact_type, version, status, java_home, jvm_args, application_args,
            working_directory, env_json, jar_path, backend_address, health_json, restart_json,
            auto_start, startup_timeout_seconds, shutdown_timeout_seconds, deployment_id,
            created_at, updated_at, revision, context_path
        ) VALUES (?1, ?2, ?3, ?4, 'REGISTERED', ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, 1, ?20)",
        params![
            config.id,
            config.display_name(),
            config.artifact_type,
            version,
            config.java_home,
            serde_json::to_string(&config.jvm_args)?,
            serde_json::to_string(&config.args)?,
            config.working_directory,
            secrets.seal_env(&config.env)?,
            config.jar,
            backend_address,
            serde_json::to_string(&config.health)?,
            serde_json::to_string(&config.restart)?,
            if config.auto_start { 1 } else { 0 },
            config.startup_timeout_seconds as i64,
            config.shutdown_timeout_seconds as i64,
            format!("dep-{}", config.id),
            now,
            now,
            config.context_path
        ],
    )?;
    Ok(())
}

fn insert_registered_deployment(
    conn: &Connection,
    config: &ApplicationConfig,
) -> Result<(), ApiError> {
    let artifact_name = Path::new(&config.jar)
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("application.jar");
    conn.execute(
        "INSERT INTO deployments (
            id, application_id, artifact_name, artifact_type, storage_path, status, created_at, created_by
        ) VALUES (?1, ?2, ?3, ?4, ?5, 'REGISTERED', ?6, 'system')",
        params![
            format!("dep-{}", config.id),
            config.id,
            artifact_name,
            config.artifact_type,
            config.jar,
            now_utc()
        ],
    )?;
    Ok(())
}

fn load_application(
    conn: &Connection,
    id: &str,
    secrets: &SecretKeyring,
) -> Result<Option<StoredApplication>, ApiError> {
    conn.query_row(
        "SELECT id, name, artifact_type, version, status, java_home, jvm_args, application_args,
                working_directory, env_json, jar_path, backend_address, health_json, restart_json,
                auto_start, startup_timeout_seconds, shutdown_timeout_seconds, deployment_id,
                created_at, updated_at, revision, context_path
         FROM applications WHERE id = ?1",
        params![id],
        |row| {
            let id: String = row.get(0)?;
            let jvm_args: String = row.get(6)?;
            let args: String = row.get(7)?;
            let env_json: String = row.get(9)?;
            let health_json: String = row.get(12)?;
            let restart_json: String = row.get(13)?;
            Ok((
                id,
                row.get::<_, String>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, Option<String>>(3)?,
                row.get::<_, String>(4)?,
                row.get::<_, Option<String>>(5)?,
                jvm_args,
                args,
                row.get::<_, Option<String>>(8)?,
                env_json,
                row.get::<_, String>(10)?,
                row.get::<_, Option<String>>(11)?,
                health_json,
                restart_json,
                row.get::<_, i64>(14)?,
                row.get::<_, i64>(15)?,
                row.get::<_, i64>(16)?,
                row.get::<_, Option<String>>(17)?,
                row.get::<_, String>(18)?,
                row.get::<_, String>(19)?,
                row.get::<_, i64>(20)?,
                row.get::<_, String>(21)?,
            ))
        },
    )
    .optional()?
    .map(|row| {
        Ok(StoredApplication {
            config: ApplicationConfig {
                id: row.0.clone(),
                name: Some(row.1.clone()),
                artifact_type: row.2.clone(),
                jar: row.10,
                context_path: row.21,
                backend_address: row.11.clone(),
                java_home: row.5,
                jvm_args: serde_json::from_str(&row.6)?,
                args: serde_json::from_str(&row.7)?,
                working_directory: row.8,
                env: secrets.open_env(&row.9)?,
                auto_start: row.14 == 1,
                startup_timeout_seconds: row.15 as u64,
                shutdown_timeout_seconds: row.16 as u64,
                health: serde_json::from_str::<HealthCheckConfig>(&row.12)?,
                restart: serde_json::from_str::<RestartPolicyConfig>(&row.13)?,
            },
            name: row.1,
            artifact_type: row.2,
            version: row.3,
            status: row.4,
            backend_address: row.11,
            deployment_id: row.17,
            created_at: row.18,
            updated_at: row.19,
            revision: row.20,
        })
    })
    .transpose()
}

fn migrate_env_secrets(conn: &Connection, secrets: &SecretKeyring) -> Result<(), ApiError> {
    let mut stmt = conn
        .prepare("SELECT id, env_json FROM applications")
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    let rows = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|error| ApiError::Internal(error.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    drop(stmt);
    for (id, stored) in rows {
        let env = secrets.open_env(&stored)?;
        if secrets.needs_rewrite(&stored)
            || (!crate::secrets::is_sealed(&stored) && secrets.has_key() && !env.is_empty())
        {
            let sealed = secrets.seal_env(&env)?;
            conn.execute(
                "UPDATE applications SET env_json = ?1 WHERE id = ?2",
                params![sealed, id],
            )
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        }
    }
    Ok(())
}

fn load_operation(conn: &Connection, id: &str) -> Result<Option<OperationResource>, ApiError> {
    conn.query_row(
        "SELECT id, type, target_type, target_id, status, progress, created_at, started_at, completed_at,
                result_summary, safe_error_code, safe_error_message
         FROM operations WHERE id = ?1",
        params![id],
        |row| {
            let operation_id: String = row.get(0)?;
            Ok(OperationResource {
                resource: format!("/api/v1/operations/{operation_id}"),
                operation_id,
                r#type: row.get(1)?,
                target_type: row.get(2)?,
                target_id: row.get(3)?,
                status: row.get(4)?,
                progress: row.get(5)?,
                created_at: row.get(6)?,
                started_at: row.get(7)?,
                completed_at: row.get(8)?,
                result_summary: row.get(9)?,
                safe_error_code: row.get(10)?,
                safe_error_message: row.get(11)?,
            })
        },
    )
    .optional()
    .map_err(ApiError::from)
}

fn map_deployment(row: &rusqlite::Row<'_>) -> rusqlite::Result<DeploymentResource> {
    Ok(DeploymentResource {
        id: row.get(0)?,
        application_id: row.get(1)?,
        artifact_name: row.get(2)?,
        artifact_type: row.get(3)?,
        artifact_checksum: row.get(4)?,
        version: row.get(5)?,
        storage_path: row.get(6)?,
        status: row.get(7)?,
        created_at: row.get(8)?,
        activated_at: row.get(9)?,
        size_bytes: row.get(10).ok().flatten(),
        previous_deployment_id: row.get(11).ok().flatten(),
    })
}

fn prune_operations(conn: &Connection) -> Result<(), ApiError> {
    conn.execute(
        "DELETE FROM operations WHERE id NOT IN (
            SELECT id FROM operations ORDER BY created_at DESC, id LIMIT ?1
        )",
        params![MAX_OPERATION_ROWS],
    )?;
    Ok(())
}

fn prune_events(conn: &Connection) -> Result<(), ApiError> {
    conn.execute(
        "DELETE FROM events WHERE id NOT IN (
            SELECT id FROM events ORDER BY timestamp DESC, id LIMIT ?1
        )",
        params![MAX_EVENT_ROWS],
    )?;
    Ok(())
}
