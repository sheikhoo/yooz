//! Child JVM launch, output capture, and stop policy.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio::time::timeout;
use tracing::{info, warn};
use yooz_core::{ApplicationConfig, IsolationConfig};
use yooz_isolate::{
    attach_child, prepare_command, prepare_writable_directory, AppliedIsolation, IsolationGuard,
};

use crate::error::ManagerError;
use crate::java::JavaRuntime;
use crate::logs::LogBuffer;
use crate::redact::{redact_argument, redact_secrets};

/// Running child process plus captured output and isolation handle.
pub struct RunningProcess {
    /// Tokio child handle.
    pub child: Child,
    /// Operating-system process identifier.
    pub pid: u32,
    /// Isolation actually applied by the operating system.
    pub isolation: AppliedIsolation,
    /// Platform isolation handle kept for the child lifetime.
    /// Dropping this handle closes a Windows Job Object and applies kill-on-close.
    #[allow(dead_code)]
    pub isolation_guard: IsolationGuard,
}

/// Resolve and validate the JAR path before launch.
pub fn resolve_jar(path: &str) -> Result<PathBuf, ManagerError> {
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
    if !extension.eq_ignore_ascii_case("jar") {
        return Err(ManagerError::InvalidArtifact {
            path: canonical,
            message: "path must end with .jar".to_owned(),
        });
    }
    Ok(canonical)
}

fn strip_windows_verbatim_prefix(path: PathBuf) -> PathBuf {
    let rendered = path.to_string_lossy();
    rendered
        .strip_prefix(r"\\?\")
        .map(PathBuf::from)
        .unwrap_or(path)
}

/// Launch the executable JAR without a shell.
pub async fn spawn_jar(
    application: &ApplicationConfig,
    java: &JavaRuntime,
    logs: Arc<Mutex<LogBuffer>>,
    isolation: &IsolationConfig,
) -> Result<RunningProcess, ManagerError> {
    let jar = resolve_jar(&application.jar)?;
    let mut command = Command::new(&java.executable);
    for argument in &application.jvm_args {
        command.arg(argument);
    }
    command.arg("-jar");
    command.arg(&jar);
    for argument in &application.args {
        command.arg(argument);
    }
    if let Some(directory) = &application.working_directory {
        let working = Path::new(directory);
        if !working.is_dir() {
            return Err(ManagerError::StartFailed {
                id: application.id.clone(),
                message: format!("working_directory '{}' does not exist", working.display()),
            });
        }
        command.current_dir(working);
        prepare_writable_directory(working, isolation).map_err(|message| {
            ManagerError::StartFailed {
                id: application.id.clone(),
                message,
            }
        })?;
    }
    prepare_command(&mut command, isolation).map_err(|message| ManagerError::StartFailed {
        id: application.id.clone(),
        message,
    })?;
    for (key, value) in &application.env {
        command.env(key, value);
    }
    command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    info!(
        application = %application.id,
        java = %java.executable.display(),
        jar = %jar.display(),
        jvm_args = ?application.jvm_args.iter().map(|argument| redact_argument(argument)).collect::<Vec<_>>(),
        env_keys = ?application.env.keys().collect::<Vec<_>>(),
        "starting executable jar"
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
            return Err(ManagerError::StartFailed {
                id: application.id.clone(),
                message,
            });
        }
    };
    info!(
        application = %application.id,
        isolation_mode = %applied.mode,
        isolation_applied = applied.process_limits || applied.dedicated_user,
        isolation = %applied.summary,
        "child isolation result"
    );

    let secrets = application.env.values().cloned().collect::<Vec<_>>();
    if let Some(stdout) = child.stdout.take() {
        spawn_log_reader(stdout, Arc::clone(&logs), secrets.clone(), "stdout");
    }
    if let Some(stderr) = child.stderr.take() {
        spawn_log_reader(stderr, logs, secrets, "stderr");
    }

    Ok(RunningProcess {
        child,
        pid,
        isolation: applied,
        isolation_guard,
    })
}

/// Ask the process to stop, then force termination after the timeout.
pub async fn stop_process(
    application_id: &str,
    child: &mut Child,
    pid: u32,
    timeout_duration: Duration,
) -> Result<Option<i32>, ManagerError> {
    request_graceful_stop(pid).await;
    match timeout(timeout_duration, child.wait()).await {
        Ok(Ok(status)) => Ok(status.code()),
        Ok(Err(error)) => Err(ManagerError::StopFailed {
            id: application_id.to_owned(),
            message: error.to_string(),
        }),
        Err(_) => {
            warn!(
                application = application_id,
                pid, "graceful stop timed out; forcing termination"
            );
            child
                .kill()
                .await
                .map_err(|error| ManagerError::StopFailed {
                    id: application_id.to_owned(),
                    message: error.to_string(),
                })?;
            let status = child
                .wait()
                .await
                .map_err(|error| ManagerError::StopFailed {
                    id: application_id.to_owned(),
                    message: error.to_string(),
                })?;
            Ok(status.code())
        }
    }
}

async fn request_graceful_stop(pid: u32) {
    #[cfg(windows)]
    {
        let _ = Command::new("taskkill")
            .args(["/PID", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
    #[cfg(unix)]
    {
        let _ = Command::new("kill")
            .args(["-TERM", &pid.to_string()])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .await;
    }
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
