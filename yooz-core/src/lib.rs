//! YOOZ Core: HTTP/1.1 application listener, routing, and reverse proxy.
//!
//! `/health` is served locally. Other requests are matched against an
//! immutable routing snapshot and proxied to the selected backend.

#![forbid(unsafe_code)]

mod config;
mod error;
mod health;
mod http;
mod metrics;
mod probe;
mod proxy;
mod routing;
mod server;
mod tls;

pub use config::{
    AppConfig, ApplicationConfig, AuthConfig, BackendConfig, BackendHealthConfig, CoreHealthConfig,
    ExtractLimits, HealthCheckConfig, IsolationConfig, JavaConfig, LimitsConfig, MetricsConfig,
    ProxyConfig, RestartPolicyConfig, RouteConfig, ServerConfig, StorageConfig,
};
pub use error::{ConfigError, ServerError};
pub use health::BackendHealthState;
pub use metrics::{MetricsSample, MetricsSnapshot, RequestMetrics};
pub use probe::{
    application_probe_host_allowed, backend_probe_allowed, is_blocked_probe_ip,
    validate_application_probe_host_format, validate_probe_path,
};
pub use routing::{RouteMatch, Router, RoutingSnapshot};
pub use server::{run_server, BoundServer};
pub use tls::{install_crypto_provider, load_acceptor, tls_configured};

/// Crate name used by workspace version reporting.
pub const CRATE_NAME: &str = "yooz-core";

/// Package version inherited from the workspace.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
