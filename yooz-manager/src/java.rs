//! Java runtime discovery and version detection.

use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::Command;
use tracing::info;

use crate::error::ManagerError;

/// Detected Java runtime used to launch executable JARs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JavaRuntime {
    /// Absolute or resolved `java` executable.
    pub executable: PathBuf,
    /// `JAVA_HOME` used for discovery, if any.
    pub home: Option<PathBuf>,
    /// Raw version text reported by `java -version`.
    pub version_text: String,
    /// Parsed major version.
    pub major_version: u32,
}

/// Detect a Java runtime and enforce the minimum major version.
pub async fn detect_java(
    configured_home: Option<&str>,
    min_version: u32,
) -> Result<JavaRuntime, ManagerError> {
    let runtime = discover(configured_home).await?;
    if runtime.major_version < min_version {
        return Err(ManagerError::JavaVersion {
            found: runtime.major_version,
            minimum: min_version,
        });
    }
    info!(
        executable = %runtime.executable.display(),
        major_version = runtime.major_version,
        "detected java runtime"
    );
    Ok(runtime)
}

async fn discover(configured_home: Option<&str>) -> Result<JavaRuntime, ManagerError> {
    if let Some(home) = configured_home {
        return probe_home(Path::new(home)).await;
    }
    if let Ok(home) = std::env::var("JAVA_HOME") {
        if let Ok(runtime) = probe_home(Path::new(&home)).await {
            return Ok(runtime);
        }
    }
    probe_executable(PathBuf::from(java_executable_name()), None).await
}

async fn probe_home(home: &Path) -> Result<JavaRuntime, ManagerError> {
    let executable = home.join("bin").join(java_executable_name());
    probe_executable(executable, Some(home.to_path_buf())).await
}

async fn probe_executable(
    executable: PathBuf,
    home: Option<PathBuf>,
) -> Result<JavaRuntime, ManagerError> {
    let output = Command::new(&executable)
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|error| {
            ManagerError::JavaNotFound(format!("{} ({error})", executable.display()))
        })?;
    let mut text = String::from_utf8_lossy(&output.stderr).into_owned();
    if text.trim().is_empty() {
        text = String::from_utf8_lossy(&output.stdout).into_owned();
    }
    let major_version = parse_major_version(&text).ok_or_else(|| {
        ManagerError::JavaNotFound(format!(
            "could not parse java version from {}",
            executable.display()
        ))
    })?;
    Ok(JavaRuntime {
        executable,
        home,
        version_text: text.lines().next().unwrap_or("java").trim().to_owned(),
        major_version,
    })
}

fn java_executable_name() -> &'static str {
    if cfg!(windows) {
        "java.exe"
    } else {
        "java"
    }
}

/// Parse a Java major version from `java -version` output.
pub fn parse_major_version(text: &str) -> Option<u32> {
    let marker = "version \"";
    let start = text.find(marker)? + marker.len();
    let rest = &text[start..];
    let version = rest.split('"').next()?;
    let mut parts = version.split('.');
    let first = parts.next()?.parse::<u32>().ok()?;
    if first == 1 {
        parts.next()?.parse::<u32>().ok()
    } else {
        Some(first)
    }
}

#[cfg(test)]
mod tests {
    use super::parse_major_version;

    #[test]
    fn parses_modern_and_legacy_versions() {
        assert_eq!(
            parse_major_version("java version \"21\" 2023-09-19 LTS"),
            Some(21)
        );
        assert_eq!(
            parse_major_version("openjdk version \"21.0.2\" 2024-01-16"),
            Some(21)
        );
        assert_eq!(parse_major_version("java version \"1.8.0_402\""), Some(8));
    }
}
