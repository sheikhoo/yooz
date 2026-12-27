//! Typed errors for Java discovery and process supervision.

use std::path::PathBuf;

/// Failure while detecting Java or supervising an application process.
#[derive(Debug, thiserror::Error)]
pub enum ManagerError {
    /// No usable Java runtime was found.
    #[error("java runtime not found: {0}")]
    JavaNotFound(String),
    /// The detected Java version is below the configured minimum.
    #[error("java version {found} is below required minimum {minimum}")]
    JavaVersion {
        /// Detected major version.
        found: u32,
        /// Configured minimum major version.
        minimum: u32,
    },
    /// The application identifier is unknown.
    #[error("unknown application '{0}'")]
    UnknownApplication(String),
    /// The application identifier is already registered.
    #[error("application '{0}' is already registered")]
    AlreadyRegistered(String),
    /// The requested lifecycle transition is not allowed.
    #[error("application '{id}' cannot {action} while {state}")]
    InvalidState {
        /// Application identifier.
        id: String,
        /// Requested action.
        action: &'static str,
        /// Current state name.
        state: &'static str,
    },
    /// The JAR path is missing or invalid.
    #[error("invalid application artifact '{}': {message}", path.display())]
    InvalidArtifact {
        /// Path that failed validation.
        path: PathBuf,
        /// Safe validation message.
        message: String,
    },
    /// The child process could not be started.
    #[error("failed to start application '{id}': {message}")]
    StartFailed {
        /// Application identifier.
        id: String,
        /// Safe failure message.
        message: String,
    },
    /// Stopping the child process failed.
    #[error("failed to stop application '{id}': {message}")]
    StopFailed {
        /// Application identifier.
        id: String,
        /// Safe failure message.
        message: String,
    },
    /// An I/O error occurred.
    #[error("{0}")]
    Io(#[from] std::io::Error),
}
