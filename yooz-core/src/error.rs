//! Typed errors for configuration and server startup.

use std::path::PathBuf;

/// Failure while loading or validating configuration.
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    /// The configuration file could not be read.
    #[error("failed to read configuration file '{}': {source}", path.display())]
    Read {
        /// Path that could not be read.
        path: PathBuf,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// The configuration file was not valid TOML or did not match the schema.
    #[error("invalid configuration in '{}': {message}", path.display())]
    Parse {
        /// Path that failed to parse.
        path: PathBuf,
        /// Parse or schema error text.
        message: String,
    },
    /// The configuration parsed but contained an illegal value.
    #[error("invalid configuration: {0}")]
    Validation(String),
}

/// Failure while binding or running the HTTP server.
#[derive(Debug, thiserror::Error)]
pub enum ServerError {
    /// The configured listen address could not be bound.
    #[error("failed to bind application listener {address}: {source}")]
    Bind {
        /// Address that failed to bind.
        address: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// The accept loop failed.
    #[error("application listener failed: {0}")]
    Accept(#[from] std::io::Error),
    /// TLS certificate or handshake setup failed.
    #[error("tls error: {0}")]
    Tls(String),
}
