//! Offline backup and restore of SQLite metadata and deployment artifacts.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use yooz_core::AppConfig;

use crate::artifact::sha256_file;
use crate::error::ApiError;
use crate::store::Store;
use crate::timeutil::now_utc;

const BACKUP_FORMAT: u32 = 1;
const DATABASE_FILE: &str = "yooz.db";
const MANIFEST_FILE: &str = "manifest.json";
const ARTIFACTS_DIR: &str = "artifacts";

/// Backup archive metadata written next to the copied database.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BackupManifest {
    /// Backup layout version.
    pub format: u32,
    /// YOOZ package version that created the backup.
    pub version: String,
    /// UTC creation timestamp.
    pub created_at: String,
    /// Stable server identifier from the source database.
    pub server_id: String,
    /// SHA-256 of the backed-up database file.
    pub database_sha256: String,
    /// Whether an artifacts directory was included.
    pub includes_artifacts: bool,
}

/// Create a consistent backup of metadata and artifacts.
pub fn backup_installation(config: &AppConfig, output: &Path) -> Result<BackupManifest, ApiError> {
    reject_unsafe_path(output)?;
    if output.exists() {
        return Err(ApiError::Conflict(format!(
            "backup output '{}' already exists",
            output.display()
        )));
    }
    fs::create_dir_all(output).map_err(|error| ApiError::Internal(error.to_string()))?;

    let store = Store::open_configured(&config.storage)?;
    let server_id = store.server_id()?;
    let database_dest = output.join(DATABASE_FILE);
    store.backup_to(&database_dest)?;
    drop(store);

    let artifacts_src = PathBuf::from(&config.storage.artifacts_dir);
    let includes_artifacts = artifacts_src.is_dir();
    if includes_artifacts {
        copy_dir(&artifacts_src, &output.join(ARTIFACTS_DIR))?;
    }

    let manifest = BackupManifest {
        format: BACKUP_FORMAT,
        version: env!("CARGO_PKG_VERSION").to_owned(),
        created_at: now_utc(),
        server_id,
        database_sha256: sha256_file(&database_dest)?,
        includes_artifacts,
    };
    let encoded = serde_json::to_vec_pretty(&manifest)
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    fs::write(output.join(MANIFEST_FILE), encoded)
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    Ok(manifest)
}

/// Restore metadata and artifacts from a backup created by [`backup_installation`].
///
/// The YOOZ process must be stopped. Restore refuses to continue if the live
/// database cannot take an exclusive lock.
pub fn restore_installation(config: &AppConfig, input: &Path) -> Result<BackupManifest, ApiError> {
    reject_unsafe_path(input)?;
    let manifest = read_manifest(input)?;
    if manifest.format != BACKUP_FORMAT {
        return Err(ApiError::Validation {
            message: format!("unsupported backup format {}", manifest.format),
            details: Vec::new(),
        });
    }
    let database_src = input.join(DATABASE_FILE);
    if !database_src.is_file() {
        return Err(ApiError::NotFound("backup is missing yooz.db".to_owned()));
    }
    let actual = sha256_file(&database_src)?;
    if actual != manifest.database_sha256 {
        return Err(ApiError::Validation {
            message: "backup database checksum does not match the manifest".to_owned(),
            details: Vec::new(),
        });
    }

    let live_db = PathBuf::from(&config.storage.database);
    if let Some(parent) = live_db.parent() {
        fs::create_dir_all(parent).map_err(|error| ApiError::Internal(error.to_string()))?;
    }
    restore_database(&database_src, &live_db)?;

    if manifest.includes_artifacts {
        let artifacts_src = input.join(ARTIFACTS_DIR);
        let artifacts_dest = PathBuf::from(&config.storage.artifacts_dir);
        if artifacts_dest.exists() {
            fs::remove_dir_all(&artifacts_dest)
                .map_err(|error| ApiError::Internal(error.to_string()))?;
        }
        if artifacts_src.is_dir() {
            copy_dir(&artifacts_src, &artifacts_dest)?;
        }
    }
    Ok(manifest)
}

impl Store {
    /// Write a consistent SQLite snapshot to `dest`.
    pub fn backup_to(&self, dest: &Path) -> Result<(), ApiError> {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent).map_err(|error| ApiError::Internal(error.to_string()))?;
        }
        self.with_conn(|conn| {
            let mut destination =
                Connection::open(dest).map_err(|error| ApiError::Internal(error.to_string()))?;
            let backup = Backup::new(conn, &mut destination)
                .map_err(|error| ApiError::Internal(error.to_string()))?;
            backup
                .run_to_completion(64, Duration::from_millis(50), None)
                .map_err(|error| ApiError::Internal(error.to_string()))?;
            Ok(())
        })
    }
}

fn restore_database(source: &Path, dest: &Path) -> Result<(), ApiError> {
    if dest.exists() {
        assert_database_idle(dest)?;
        remove_sqlite_sidecars(dest)?;
    }
    let source_conn =
        Connection::open(source).map_err(|error| ApiError::Internal(error.to_string()))?;
    let mut dest_conn =
        Connection::open(dest).map_err(|error| ApiError::Internal(error.to_string()))?;
    {
        let backup = Backup::new(&source_conn, &mut dest_conn)
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        backup
            .run_to_completion(64, Duration::from_millis(50), None)
            .map_err(|error| ApiError::Internal(error.to_string()))?;
    }
    dest_conn
        .execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    Ok(())
}

fn assert_database_idle(path: &Path) -> Result<(), ApiError> {
    let conn = Connection::open(path).map_err(|error| ApiError::Internal(error.to_string()))?;
    conn.busy_timeout(Duration::from_millis(200))
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    conn.execute_batch("BEGIN EXCLUSIVE;").map_err(|_| {
        ApiError::Conflict("database is in use; stop YOOZ before restoring a backup".to_owned())
    })?;
    conn.execute_batch("ROLLBACK;")
        .map_err(|error| ApiError::Internal(error.to_string()))?;
    Ok(())
}

fn remove_sqlite_sidecars(path: &Path) -> Result<(), ApiError> {
    for suffix in ["-wal", "-shm"] {
        let sidecar = PathBuf::from(format!("{}{suffix}", path.display()));
        if sidecar.exists() {
            fs::remove_file(&sidecar).map_err(|error| ApiError::Internal(error.to_string()))?;
        }
    }
    Ok(())
}

fn read_manifest(input: &Path) -> Result<BackupManifest, ApiError> {
    let path = input.join(MANIFEST_FILE);
    let bytes = fs::read(&path).map_err(|_| {
        ApiError::NotFound(format!(
            "backup manifest '{}' was not found",
            path.display()
        ))
    })?;
    serde_json::from_slice(&bytes).map_err(|error| ApiError::Validation {
        message: format!("backup manifest is invalid: {error}"),
        details: Vec::new(),
    })
}

fn copy_dir(source: &Path, dest: &Path) -> Result<(), ApiError> {
    fs::create_dir_all(dest).map_err(|error| ApiError::Internal(error.to_string()))?;
    for entry in fs::read_dir(source).map_err(|error| ApiError::Internal(error.to_string()))? {
        let entry = entry.map_err(|error| ApiError::Internal(error.to_string()))?;
        let file_type = entry
            .file_type()
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        let target = dest.join(entry.file_name());
        if file_type.is_symlink() {
            return Err(ApiError::Validation {
                message: "backup refuses symbolic links in artifact directories".to_owned(),
                details: Vec::new(),
            });
        }
        if file_type.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if file_type.is_file() {
            fs::copy(entry.path(), target)
                .map_err(|error| ApiError::Internal(error.to_string()))?;
        }
    }
    Ok(())
}

fn reject_unsafe_path(path: &Path) -> Result<(), ApiError> {
    if path.as_os_str().is_empty() {
        return Err(ApiError::Validation {
            message: "backup path must not be empty".to_owned(),
            details: Vec::new(),
        });
    }
    if path
        .components()
        .any(|component| matches!(component, std::path::Component::ParentDir))
    {
        return Err(ApiError::Validation {
            message: "backup path must not contain parent directory components".to_owned(),
            details: Vec::new(),
        });
    }
    Ok(())
}
