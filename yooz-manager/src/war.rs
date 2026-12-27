//! Isolated WAR runtime launch, extraction directory, and ready-file handshake.

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::sleep;
use tracing::info;
use uuid::Uuid;
use yooz_core::{ApplicationConfig, IsolationConfig};
use yooz_isolate::{attach_child, prepare_command, prepare_writable_directory};

use crate::error::ManagerError;
use crate::health::{probe, ProbeResult};
use crate::java::JavaRuntime;
use crate::logs::LogBuffer;
use crate::process::RunningProcess;
use crate::redact::redact_secrets;

/// Live WAR runtime endpoint published after readiness and health succeed.
#[derive(Clone)]
pub struct WarRuntime {
    /// Loopback address of the runtime listener.
    pub address: SocketAddr,
    /// Per-process bridge token. Never logged.
    pub token: String,
    /// Context path used for public routing.
    pub context_path: String,
    /// Extracted WAR directory removed after stop.
    pub extract_dir: PathBuf,
}

/// Resolve and validate a WAR path.
pub fn resolve_war(path: &str) -> Result<PathBuf, ManagerError> {
    let raw = PathBuf::from(path);
    let canonical = strip_windows_verbatim_prefix(raw.canonicalize().map_err(|error| {
        ManagerError::InvalidArtifact {
            path: raw.clone(),
            message: error.to_string(),
        }
    })?);
    if !canonical.is_file() {
        return Err(ManagerError::InvalidArtifact {
            path: canonical,
            message: "path is not a file".to_owned(),
        });
    }
    let extension = canonical
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default();
    if !extension.eq_ignore_ascii_case("war") {
        return Err(ManagerError::InvalidArtifact {
            path: canonical,
            message: "path must end with .war".to_owned(),
        });
    }
    Ok(canonical)
}

/// Locate the YOOZ runtime JAR.
pub fn find_runtime_jar() -> Result<PathBuf, ManagerError> {
    if let Ok(explicit) = std::env::var("YOOZ_RUNTIME_JAR") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return Ok(path);
        }
    }
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("yooz-runtime.jar"));
        }
    }
    candidates.push(PathBuf::from("yooz-runtime/target/yooz-runtime.jar"));
    candidates.push(PathBuf::from("../yooz-runtime/target/yooz-runtime.jar"));
    if let Ok(manifest) = std::env::var("CARGO_MANIFEST_DIR") {
        candidates.push(
            PathBuf::from(manifest)
                .join("..")
                .join("yooz-runtime")
                .join("target")
                .join("yooz-runtime.jar"),
        );
    }
    for candidate in candidates {
        if candidate.is_file() {
            return Ok(strip_windows_verbatim_prefix(
                candidate.canonicalize().unwrap_or(candidate),
            ));
        }
    }
    Err(ManagerError::StartFailed {
        id: "runtime".to_owned(),
        message: "yooz-runtime.jar was not found; build yooz-runtime with Maven".to_owned(),
    })
}

/// Extract is performed by the Java runtime. This helper prepares directories and spawns it.
#[allow(clippy::too_many_arguments)]
pub async fn spawn_war(
    application: &ApplicationConfig,
    java: &JavaRuntime,
    runtime_root: &Path,
    logs: Arc<Mutex<LogBuffer>>,
    limits: yooz_core::ExtractLimits,
    isolation: &IsolationConfig,
) -> Result<(RunningProcess, WarRuntime), ManagerError> {
    let war = resolve_war(&application.jar)?;
    let runtime_jar = find_runtime_jar()?;
    let extract_dir = runtime_root
        .join(&application.id)
        .join(Uuid::new_v4().simple().to_string());
    std::fs::create_dir_all(&extract_dir)?;
    prepare_writable_directory(&extract_dir, isolation).map_err(|message| {
        ManagerError::StartFailed {
            id: application.id.clone(),
            message,
        }
    })?;
    let ready_file = extract_dir.join("ready");
    let token = format!("{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());

    let mut command = Command::new(&java.executable);
    for argument in &application.jvm_args {
        command.arg(argument);
    }
    command.arg("-jar");
    command.arg(&runtime_jar);
    command.args([
        "--war",
        &war.to_string_lossy(),
        "--extract-dir",
        &extract_dir.join("exploded").to_string_lossy(),
        "--ready-file",
        &ready_file.to_string_lossy(),
        "--bind",
        "127.0.0.1",
        "--port",
        "0",
        "--context-path",
        &application.context_path,
    ]);
    let max_compressed = limits.max_compressed_bytes.to_string();
    let max_uncompressed = limits.max_uncompressed_bytes.to_string();
    let max_entry = limits.max_entry_bytes.to_string();
    let max_entries = limits.max_entries.to_string();
    command.args([
        "--max-compressed-bytes",
        &max_compressed,
        "--max-uncompressed-bytes",
        &max_uncompressed,
        "--max-entry-bytes",
        &max_entry,
        "--max-entries",
        &max_entries,
    ]);
    prepare_command(&mut command, isolation).map_err(|message| ManagerError::StartFailed {
        id: application.id.clone(),
        message,
    })?;
    command.env("YOOZ_RUNTIME_TOKEN", &token);
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    info!(
        application = %application.id,
        java = %java.executable.display(),
        war = %war.display(),
        runtime = %runtime_jar.display(),
        "starting isolated war runtime"
    );

    let mut child = command.spawn().map_err(|error| ManagerError::StartFailed {
        id: application.id.clone(),
        message: error.to_string(),
    })?;
    let pid = child.id().ok_or_else(|| ManagerError::StartFailed {
        id: application.id.clone(),
        message: "child process did not report a pid".to_owned(),
    })?;
    let (isolation_guard, applied) = match attach_child(&child, isolation) {
        Ok(value) => value,
        Err(message) => {
            let _ = child.kill().await;
            cleanup_extract_dir(&extract_dir);
            return Err(ManagerError::StartFailed {
                id: application.id.clone(),
                message,
            });
        }
    };

    let mut secrets = application.env.values().cloned().collect::<Vec<_>>();
    secrets.push(token.clone());
    if let Some(stdout) = child.stdout.take() {
        spawn_log_reader(stdout, Arc::clone(&logs), secrets.clone(), "stdout");
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_log_reader(stderr, logs, secrets, "stderr");
    }

    let ready = wait_for_ready(
        &application.id,
        &ready_file,
        &mut child,
        Duration::from_secs(application.startup_timeout_seconds),
    )
    .await;
    let port = match ready {
        Ok(port) => port,
        Err(error) => {
            let _ = child.kill().await;
            cleanup_extract_dir(&extract_dir);
            return Err(error);
        }
    };
    let address = match format!("127.0.0.1:{port}").parse() {
        Ok(address) => address,
        Err(error) => {
            let _ = child.kill().await;
            cleanup_extract_dir(&extract_dir);
            return Err(ManagerError::StartFailed {
                id: application.id.clone(),
                message: format!("invalid runtime address: {error}"),
            });
        }
    };
    if let Err(error) = wait_for_war_health(application, address, &token, &mut child).await {
        let _ = child.kill().await;
        cleanup_extract_dir(&extract_dir);
        return Err(error);
    }

    Ok((
        RunningProcess {
            child,
            pid,
            isolation: applied,
            isolation_guard,
        },
        WarRuntime {
            address,
            token,
            context_path: application.context_path.clone(),
            extract_dir,
        },
    ))
}

async fn wait_for_war_health(
    application: &ApplicationConfig,
    address: SocketAddr,
    token: &str,
    child: &mut Child,
) -> Result<(), ManagerError> {
    let mut health = application.health.clone();
    health.r#type = "http".to_owned();
    health.host = "127.0.0.1".to_owned();
    health.port = Some(address.port());
    health.path = "/__yooz/health".to_owned();
    let required = health.healthy_threshold.max(1);
    let deadline = Instant::now() + Duration::from_secs(application.startup_timeout_seconds);
    let mut consecutive = 0_u32;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(ManagerError::StartFailed {
                id: application.id.clone(),
                message: format!(
                    "WAR runtime exited before health check: {:?}",
                    status.code()
                ),
            });
        }
        match probe(&health, true, Some(token)).await {
            ProbeResult::Healthy => {
                consecutive = consecutive.saturating_add(1);
                if consecutive >= required {
                    return Ok(());
                }
            }
            ProbeResult::Unhealthy => consecutive = 0,
        }
        if Instant::now() >= deadline {
            return Err(ManagerError::StartFailed {
                id: application.id.clone(),
                message: "WAR runtime did not become healthy".to_owned(),
            });
        }
        sleep(Duration::from_millis(100)).await;
    }
}

/// Remove extracted WAR files after the runtime process exits.
pub fn cleanup_extract_dir(path: &Path) {
    let _ = std::fs::remove_dir_all(path);
    if let Some(parent) = path.parent() {
        let _ = std::fs::remove_dir(parent);
    }
}

async fn wait_for_ready(
    application_id: &str,
    ready_file: &Path,
    child: &mut Child,
    timeout: Duration,
) -> Result<u16, ManagerError> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(Some(status)) = child.try_wait() {
            return Err(ManagerError::StartFailed {
                id: application_id.to_owned(),
                message: format!("WAR runtime exited before ready: {:?}", status.code()),
            });
        }
        if ready_file.is_file() {
            let contents = std::fs::read_to_string(ready_file)?;
            if let Ok(port) = contents.trim().parse::<u16>() {
                if port != 0 {
                    return Ok(port);
                }
            }
        }
        if Instant::now() >= deadline {
            let _ = child.kill().await;
            return Err(ManagerError::StartFailed {
                id: application_id.to_owned(),
                message: "WAR runtime did not become ready".to_owned(),
            });
        }
        sleep(Duration::from_millis(50)).await;
    }
}

fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    let rendered = path.to_string_lossy();
    rendered
        .strip_prefix(r"\\?\")
        .map(PathBuf::from)
        .unwrap_or(path)
}

fn spawn_log_reader<R>(
    reader: R,
    logs: Arc<Mutex<LogBuffer>>,
    secrets: Vec<String>,
    stream: &'static str,
) where
    R: tokio::io::AsyncRead + Unpin + Send + 'static,
{
    tokio::spawn(async move {
        let mut lines = BufReader::new(reader).lines();
        while let Ok(Some(line)) = lines.next_line().await {
            let redacted = redact_secrets(&line, &secrets);
            logs.lock().await.push(format!("{stream}: {redacted}"));
        }
    });
}
