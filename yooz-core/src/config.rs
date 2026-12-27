//! TOML configuration loading and validation.

use std::fmt;
use std::net::SocketAddr;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::ConfigError;

const MAX_NAME_LEN: usize = 128;
const MAX_SHUTDOWN_TIMEOUT_SECONDS: u64 = 300;
const MAX_CONNECTIONS: u32 = 1_000_000;
const MAX_CONCURRENT_REQUESTS: u32 = 1_000_000;
const MAX_REQUEST_BODY_BYTES: u64 = 64 * 1024 * 1024;
const MIN_HEADER_BYTES: u32 = 256;
const MAX_HEADER_BYTES: u32 = 1024 * 1024;
const MIN_HEADER_COUNT: u32 = 1;
const MAX_HEADER_COUNT: u32 = 1000;
const MAX_TIMEOUT_SECONDS: u64 = 300;

/// Root configuration document.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AppConfig {
    /// Server identity and listener settings.
    #[serde(default)]
    pub server: ServerConfig,
    /// Connection and request limits.
    #[serde(default)]
    pub limits: LimitsConfig,
    /// Reverse-proxy policy.
    #[serde(default)]
    pub proxy: ProxyConfig,
    /// Upstream HTTP backends.
    #[serde(default)]
    pub backends: Vec<BackendConfig>,
    /// Defaults for dynamically published WAR runtime health checks.
    #[serde(default)]
    pub health: CoreHealthConfig,
    /// Request routes.
    #[serde(default)]
    pub routes: Vec<RouteConfig>,
    /// Java runtime discovery settings.
    #[serde(default)]
    pub java: JavaConfig,
    /// Executable JAR applications supervised as child processes.
    #[serde(default)]
    pub applications: Vec<ApplicationConfig>,
    /// Local metadata and log directories.
    #[serde(default)]
    pub storage: StorageConfig,
    /// Bounded metrics retention.
    #[serde(default)]
    pub metrics: MetricsConfig,
    /// Authentication policy.
    #[serde(default)]
    pub auth: AuthConfig,
    /// Child JVM process isolation policy.
    #[serde(default)]
    pub isolation: IsolationConfig,
}

/// Child-process isolation policy. Default `off` preserves the previous
/// same-account launch. `required` fails closed if a requested control
/// cannot be applied by the operating system.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IsolationConfig {
    /// `off` or `required`.
    #[serde(default = "default_isolation_mode")]
    pub mode: String,
    /// Total child-process memory limit in bytes. This is not `-Xmx`.
    #[serde(default)]
    pub memory_bytes: Option<u64>,
    /// CPU hard cap as a percentage of one host, 1-100.
    #[serde(default)]
    pub cpu_percent: Option<u8>,
    /// Linux application user name or numeric UID.
    #[serde(default)]
    pub user: Option<String>,
    /// Linux application group name or numeric GID.
    #[serde(default)]
    pub group: Option<String>,
    /// Linux cgroup v2 directory used for CPU and memory limits.
    #[serde(default)]
    pub cgroup: Option<String>,
}

/// Local persistence paths.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StorageConfig {
    /// Directory for runtime data.
    #[serde(default = "default_data_dir")]
    pub data_dir: String,
    /// SQLite database path.
    #[serde(default = "default_database_path")]
    pub database: String,
    /// Directory reserved for later file logs.
    #[serde(default = "default_logs_dir")]
    pub logs_dir: String,
    /// Immutable deployment artifact directory.
    #[serde(default = "default_artifacts_dir")]
    pub artifacts_dir: String,
    /// Upload staging directory.
    #[serde(default = "default_staging_dir")]
    pub staging_dir: String,
    /// Maximum uploaded artifact size in bytes.
    #[serde(default = "default_max_upload_bytes")]
    pub max_upload_bytes: u64,
    /// Maximum total uncompressed WAR extraction size in bytes.
    #[serde(default = "default_max_extract_bytes")]
    pub max_extract_bytes: u64,
    /// Maximum uncompressed size of one WAR archive entry.
    #[serde(default = "default_max_extract_entry_bytes")]
    pub max_extract_entry_bytes: u64,
    /// Maximum number of entries in a WAR archive.
    #[serde(default = "default_max_extract_entries")]
    pub max_extract_entries: u32,
    /// Inactive deployments retained per application.
    #[serde(default = "default_max_retained_deployments")]
    pub max_retained_deployments: u32,
    /// Optional path to the 32-byte hex secrets key. Must not live in `data_dir`.
    #[serde(default)]
    pub secrets_key_file: Option<String>,
}

/// Bounded WAR extraction limits derived from storage configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExtractLimits {
    /// Maximum compressed archive size.
    pub max_compressed_bytes: u64,
    /// Maximum total uncompressed bytes.
    pub max_uncompressed_bytes: u64,
    /// Maximum uncompressed bytes in one entry.
    pub max_entry_bytes: u64,
    /// Maximum archive entry count.
    pub max_entries: u32,
}

/// Application listener settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ServerConfig {
    /// Human-readable server name used in logs.
    #[serde(default = "default_server_name")]
    pub name: String,
    /// Application HTTP bind address.
    #[serde(default = "default_http_bind")]
    pub http_bind: String,
    /// Management API bind address. Loopback by default.
    #[serde(default = "default_management_bind")]
    pub management_bind: String,
    /// Maximum time to wait for in-flight work during shutdown.
    #[serde(default = "default_shutdown_timeout_seconds")]
    pub shutdown_timeout_seconds: u64,
    /// Directory of static Console assets served by the management listener.
    /// An empty value disables Console file serving.
    #[serde(default = "default_console_dir")]
    pub console_dir: String,
    /// Optional PEM certificate for the application listener.
    #[serde(default)]
    pub tls_cert: Option<String>,
    /// Optional PEM private key for the application listener.
    #[serde(default)]
    pub tls_key: Option<String>,
    /// Optional PEM certificate for the management listener.
    #[serde(default)]
    pub management_tls_cert: Option<String>,
    /// Optional PEM private key for the management listener.
    #[serde(default)]
    pub management_tls_key: Option<String>,
    /// Extra browser origins allowed to call the Management API.
    /// Loopback Console origins remain allowed. Remote origins must use HTTPS.
    #[serde(default)]
    pub console_origins: Vec<String>,
}

/// Bounded metrics collection settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetricsConfig {
    /// Seconds between retained metric samples.
    #[serde(default = "default_metrics_interval")]
    pub sample_interval_seconds: u64,
    /// Maximum retained samples.
    #[serde(default = "default_metrics_retention")]
    pub retention_samples: u32,
}

/// Authentication and session settings.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthConfig {
    /// Session lifetime in seconds.
    #[serde(default = "default_session_ttl")]
    pub session_ttl_seconds: u64,
    /// Failed login attempts allowed in the window.
    #[serde(default = "default_login_max_attempts")]
    pub login_max_attempts: u32,
    /// Login rate-limit window in seconds.
    #[serde(default = "default_login_window")]
    pub login_window_seconds: u64,
}

/// Reverse-proxy and forwarded-header policy.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProxyConfig {
    /// Preserve the incoming Host header when proxying.
    #[serde(default = "default_true")]
    pub preserve_host: bool,
    /// Trust inbound forwarded headers from configured proxy peers.
    #[serde(default)]
    pub trust_forwarded_headers: bool,
    /// Peer addresses or CIDRs allowed to supply forwarded headers.
    #[serde(default)]
    pub trusted_proxies: Vec<String>,
    /// CIDRs that configured backends may use.
    #[serde(default = "default_allowed_backend_cidrs")]
    pub allowed_backend_cidrs: Vec<String>,
    /// Backend TCP connect timeout.
    #[serde(default = "default_connect_timeout_seconds")]
    pub connect_timeout_seconds: u64,
    /// Idle timeout for pooled backend connections.
    #[serde(default = "default_pool_idle_timeout_seconds")]
    pub pool_idle_timeout_seconds: u64,
    /// Idle timeout while reading a backend response.
    #[serde(default = "default_read_timeout_seconds")]
    pub read_timeout_seconds: u64,
}

/// One upstream HTTP backend.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackendConfig {
    /// Stable backend identifier.
    pub id: String,
    /// Backend IP socket address.
    pub address: String,
    /// Optional active health-check policy. Omitted means checks are disabled.
    #[serde(default)]
    pub health: Option<BackendHealthConfig>,
}

/// Core defaults used for WAR runtime backends published at runtime.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CoreHealthConfig {
    /// Probe published WAR runtimes and gate their public routes.
    #[serde(default = "default_true")]
    pub war_enabled: bool,
    /// Seconds between WAR health probes.
    #[serde(default = "default_health_interval_seconds")]
    pub interval_seconds: u64,
    /// TCP connect timeout for WAR health probes.
    #[serde(default = "default_backend_connect_timeout_seconds")]
    pub connect_timeout_seconds: u64,
    /// Response timeout for WAR health probes.
    #[serde(default = "default_health_timeout_seconds")]
    pub timeout_seconds: u64,
    /// Consecutive WAR probe failures required to stop routing.
    #[serde(default = "default_unhealthy_threshold")]
    pub unhealthy_threshold: u32,
    /// Consecutive WAR probe successes required to resume routing.
    #[serde(default = "default_healthy_threshold")]
    pub healthy_threshold: u32,
    /// Allow application process probes to private backend CIDRs.
    /// Loopback remains allowed. Metadata addresses stay blocked.
    #[serde(default)]
    pub allow_private_application_probes: bool,
}

/// Active health-check policy for one configured backend.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackendHealthConfig {
    /// Enable active checks and health-gated routing for this backend.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// `http` or `tcp`.
    #[serde(default = "default_backend_health_type")]
    pub r#type: String,
    /// HTTP path used when `type` is `http`.
    #[serde(default = "default_health_path")]
    pub path: String,
    /// Inclusive minimum successful HTTP status.
    #[serde(default = "default_health_status_min")]
    pub expected_status_min: u16,
    /// Inclusive maximum successful HTTP status.
    #[serde(default = "default_health_status_max")]
    pub expected_status_max: u16,
    /// Seconds between probes.
    #[serde(default = "default_health_interval_seconds")]
    pub interval_seconds: u64,
    /// TCP connect timeout in seconds.
    #[serde(default = "default_backend_connect_timeout_seconds")]
    pub connect_timeout_seconds: u64,
    /// HTTP response timeout in seconds.
    #[serde(default = "default_health_timeout_seconds")]
    pub timeout_seconds: u64,
    /// Consecutive failures required to mark the backend unhealthy.
    #[serde(default = "default_unhealthy_threshold")]
    pub unhealthy_threshold: u32,
    /// Consecutive successes required to mark the backend healthy.
    #[serde(default = "default_healthy_threshold")]
    pub healthy_threshold: u32,
}

/// One request route.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RouteConfig {
    /// Stable route identifier.
    pub id: String,
    /// Optional host match: exact name, `*.example.com`, or `*`.
    #[serde(default)]
    pub host: Option<String>,
    /// Exact path match.
    #[serde(default)]
    pub path_exact: Option<String>,
    /// Prefix path match.
    #[serde(default)]
    pub path_prefix: Option<String>,
    /// Target backend identifier.
    pub backend: String,
    /// Strip the matched prefix before proxying.
    #[serde(default)]
    pub strip_prefix: bool,
    /// Optional allowed methods. Empty means all methods.
    #[serde(default)]
    pub methods: Vec<String>,
    /// Higher values win when multiple routes match.
    #[serde(default)]
    pub priority: i32,
    /// Optional per-route timeout override.
    #[serde(default)]
    pub timeout_seconds: Option<u64>,
    /// Optional per-route body limit override.
    #[serde(default)]
    pub max_request_body_bytes: Option<u64>,
}

/// Java runtime discovery settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JavaConfig {
    /// Optional `JAVA_HOME` override used when an application does not set one.
    #[serde(default)]
    pub home: Option<String>,
    /// Minimum accepted Java major version.
    #[serde(default = "default_java_min_version")]
    pub min_version: u32,
}

/// One executable JAR or WAR application.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplicationConfig {
    /// Stable application identifier.
    pub id: String,
    /// Human-readable name. Defaults to the identifier.
    #[serde(default)]
    pub name: Option<String>,
    /// `EXECUTABLE_JAR` or `WAR`.
    #[serde(default = "default_artifact_type")]
    pub artifact_type: String,
    /// Path to the executable JAR or WAR artifact.
    pub jar: String,
    /// WAR context path. Ignored for executable JARs.
    #[serde(default = "default_context_path")]
    pub context_path: String,
    /// Optional HTTP backend address published after a JAR becomes ready.
    /// A JAR without this value is supervised as a process and is not routed.
    #[serde(default)]
    pub backend_address: Option<String>,
    /// Optional per-application `JAVA_HOME`.
    #[serde(default)]
    pub java_home: Option<String>,
    /// JVM arguments placed before `-jar`.
    #[serde(default)]
    pub jvm_args: Vec<String>,
    /// Application arguments placed after the JAR path.
    #[serde(default)]
    pub args: Vec<String>,
    /// Working directory for the child process.
    #[serde(default)]
    pub working_directory: Option<String>,
    /// Extra environment variables. Values are never logged.
    #[serde(default)]
    pub env: std::collections::BTreeMap<String, String>,
    /// Start this application when `yooz run` starts.
    #[serde(default = "default_true")]
    pub auto_start: bool,
    /// Startup health timeout.
    #[serde(default = "default_startup_timeout_seconds")]
    pub startup_timeout_seconds: u64,
    /// Graceful stop timeout before forced termination.
    #[serde(default = "default_app_shutdown_timeout_seconds")]
    pub shutdown_timeout_seconds: u64,
    /// Health-check policy.
    #[serde(default)]
    pub health: HealthCheckConfig,
    /// Restart and backoff policy.
    #[serde(default)]
    pub restart: RestartPolicyConfig,
}

impl fmt::Debug for ApplicationConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("ApplicationConfig")
            .field("id", &self.id)
            .field("name", &self.name)
            .field("artifact_type", &self.artifact_type)
            .field("jar", &self.jar)
            .field("context_path", &self.context_path)
            .field("backend_address", &self.backend_address)
            .field("java_home", &self.java_home)
            .field("jvm_args", &self.jvm_args)
            .field("args", &self.args)
            .field("working_directory", &self.working_directory)
            .field("env", &self.env.keys().collect::<Vec<_>>())
            .field("auto_start", &self.auto_start)
            .field("startup_timeout_seconds", &self.startup_timeout_seconds)
            .field("shutdown_timeout_seconds", &self.shutdown_timeout_seconds)
            .field("health", &self.health)
            .field("restart", &self.restart)
            .finish()
    }
}

/// Application health-check policy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HealthCheckConfig {
    /// `http`, `tcp`, or `process`.
    #[serde(default = "default_health_type")]
    pub r#type: String,
    /// Host used by HTTP and TCP checks.
    #[serde(default = "default_health_host")]
    pub host: String,
    /// Port used by HTTP and TCP checks.
    #[serde(default)]
    pub port: Option<u16>,
    /// HTTP path.
    #[serde(default = "default_health_path")]
    pub path: String,
    /// Inclusive minimum successful HTTP status.
    #[serde(default = "default_health_status_min")]
    pub expected_status_min: u16,
    /// Inclusive maximum successful HTTP status.
    #[serde(default = "default_health_status_max")]
    pub expected_status_max: u16,
    /// Interval between checks.
    #[serde(default = "default_health_interval_seconds")]
    pub interval_seconds: u64,
    /// Per-check timeout.
    #[serde(default = "default_health_timeout_seconds")]
    pub timeout_seconds: u64,
    /// Startup grace period before failures count.
    #[serde(default = "default_startup_grace_seconds")]
    pub startup_grace_seconds: u64,
    /// Consecutive failures required to mark unhealthy.
    #[serde(default = "default_unhealthy_threshold")]
    pub unhealthy_threshold: u32,
    /// Consecutive successes required to mark healthy.
    #[serde(default = "default_healthy_threshold")]
    pub healthy_threshold: u32,
}

/// Bounded restart policy for unexpected process exits.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RestartPolicyConfig {
    /// Restart the process after an unexpected exit.
    #[serde(default = "default_true")]
    pub enabled: bool,
    /// Maximum restarts inside the window.
    #[serde(default = "default_max_restarts")]
    pub max_restarts: u32,
    /// Restart counting window.
    #[serde(default = "default_restart_window_seconds")]
    pub window_seconds: u64,
    /// Initial backoff before a restart.
    #[serde(default = "default_restart_backoff_seconds")]
    pub backoff_seconds: u64,
    /// Maximum backoff.
    #[serde(default = "default_restart_max_backoff_seconds")]
    pub max_backoff_seconds: u64,
}

/// Configurable resource limits for the application listener.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LimitsConfig {
    /// Maximum accepted TCP connections.
    #[serde(default = "default_max_connections")]
    pub max_connections: u32,
    /// Maximum in-flight HTTP requests.
    #[serde(default = "default_max_concurrent_requests")]
    pub max_concurrent_requests: u32,
    /// Maximum request body size in bytes.
    #[serde(default = "default_max_request_body_bytes")]
    pub max_request_body_bytes: u64,
    /// Maximum request header size in bytes, including the request line.
    #[serde(default = "default_max_header_bytes")]
    pub max_header_bytes: u32,
    /// Maximum number of request headers.
    #[serde(default = "default_max_header_count")]
    pub max_header_count: u32,
    /// Maximum time allowed to process one request.
    #[serde(default = "default_request_timeout_seconds")]
    pub request_timeout_seconds: u64,
    /// Maximum idle time while reading request headers.
    #[serde(default = "default_idle_timeout_seconds")]
    pub idle_timeout_seconds: u64,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            name: default_server_name(),
            http_bind: default_http_bind(),
            management_bind: default_management_bind(),
            shutdown_timeout_seconds: default_shutdown_timeout_seconds(),
            console_dir: default_console_dir(),
            tls_cert: None,
            tls_key: None,
            management_tls_cert: None,
            management_tls_key: None,
            console_origins: Vec::new(),
        }
    }
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            sample_interval_seconds: default_metrics_interval(),
            retention_samples: default_metrics_retention(),
        }
    }
}

impl MetricsConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.sample_interval_seconds == 0 || self.sample_interval_seconds > 60 {
            return Err(ConfigError::Validation(
                "metrics.sample_interval_seconds must be between 1 and 60".to_owned(),
            ));
        }
        if self.retention_samples == 0 || self.retention_samples > 120 {
            return Err(ConfigError::Validation(
                "metrics.retention_samples must be between 1 and 120".to_owned(),
            ));
        }
        Ok(())
    }
}

impl Default for CoreHealthConfig {
    fn default() -> Self {
        Self {
            war_enabled: true,
            interval_seconds: default_health_interval_seconds(),
            connect_timeout_seconds: default_backend_connect_timeout_seconds(),
            timeout_seconds: default_health_timeout_seconds(),
            unhealthy_threshold: default_unhealthy_threshold(),
            healthy_threshold: default_healthy_threshold(),
            allow_private_application_probes: false,
        }
    }
}

impl CoreHealthConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        validate_health_timing(
            "health",
            self.interval_seconds,
            self.connect_timeout_seconds,
            self.timeout_seconds,
            self.unhealthy_threshold,
            self.healthy_threshold,
        )
    }
}

impl Default for BackendHealthConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            r#type: default_backend_health_type(),
            path: default_health_path(),
            expected_status_min: default_health_status_min(),
            expected_status_max: default_health_status_max(),
            interval_seconds: default_health_interval_seconds(),
            connect_timeout_seconds: default_backend_connect_timeout_seconds(),
            timeout_seconds: default_health_timeout_seconds(),
            unhealthy_threshold: default_unhealthy_threshold(),
            healthy_threshold: default_healthy_threshold(),
        }
    }
}

impl BackendHealthConfig {
    fn validate(&self, backend_id: &str) -> Result<(), ConfigError> {
        match self.r#type.as_str() {
            "http" | "tcp" => {}
            other => {
                return Err(ConfigError::Validation(format!(
                    "backend '{backend_id}' health.type must be http or tcp, got '{other}'"
                )));
            }
        }
        if let Err(message) = crate::probe::validate_probe_path(&self.path) {
            return Err(ConfigError::Validation(format!(
                "backend '{backend_id}' {message}"
            )));
        }
        if self.expected_status_min == 0
            || self.expected_status_max > 599
            || self.expected_status_min > self.expected_status_max
        {
            return Err(ConfigError::Validation(format!(
                "backend '{backend_id}' health status range is invalid"
            )));
        }
        validate_health_timing(
            &format!("backend '{backend_id}' health"),
            self.interval_seconds,
            self.connect_timeout_seconds,
            self.timeout_seconds,
            self.unhealthy_threshold,
            self.healthy_threshold,
        )
    }
}

impl Default for AuthConfig {
    fn default() -> Self {
        Self {
            session_ttl_seconds: default_session_ttl(),
            login_max_attempts: default_login_max_attempts(),
            login_window_seconds: default_login_window(),
        }
    }
}

impl AuthConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.session_ttl_seconds < 60 || self.session_ttl_seconds > 86_400 {
            return Err(ConfigError::Validation(
                "auth.session_ttl_seconds must be between 60 and 86400".to_owned(),
            ));
        }
        if self.login_max_attempts == 0 || self.login_max_attempts > 20 {
            return Err(ConfigError::Validation(
                "auth.login_max_attempts must be between 1 and 20".to_owned(),
            ));
        }
        if self.login_window_seconds == 0 || self.login_window_seconds > 3600 {
            return Err(ConfigError::Validation(
                "auth.login_window_seconds must be between 1 and 3600".to_owned(),
            ));
        }
        Ok(())
    }
}

impl Default for ProxyConfig {
    fn default() -> Self {
        Self {
            preserve_host: true,
            trust_forwarded_headers: false,
            trusted_proxies: Vec::new(),
            allowed_backend_cidrs: default_allowed_backend_cidrs(),
            connect_timeout_seconds: default_connect_timeout_seconds(),
            pool_idle_timeout_seconds: default_pool_idle_timeout_seconds(),
            read_timeout_seconds: default_read_timeout_seconds(),
        }
    }
}

impl Default for StorageConfig {
    fn default() -> Self {
        Self {
            data_dir: default_data_dir(),
            database: default_database_path(),
            logs_dir: default_logs_dir(),
            artifacts_dir: default_artifacts_dir(),
            staging_dir: default_staging_dir(),
            max_upload_bytes: default_max_upload_bytes(),
            max_extract_bytes: default_max_extract_bytes(),
            max_extract_entry_bytes: default_max_extract_entry_bytes(),
            max_extract_entries: default_max_extract_entries(),
            max_retained_deployments: default_max_retained_deployments(),
            secrets_key_file: None,
        }
    }
}

impl Default for JavaConfig {
    fn default() -> Self {
        Self {
            home: None,
            min_version: default_java_min_version(),
        }
    }
}

impl Default for HealthCheckConfig {
    fn default() -> Self {
        Self {
            r#type: default_health_type(),
            host: default_health_host(),
            port: None,
            path: default_health_path(),
            expected_status_min: default_health_status_min(),
            expected_status_max: default_health_status_max(),
            interval_seconds: default_health_interval_seconds(),
            timeout_seconds: default_health_timeout_seconds(),
            startup_grace_seconds: default_startup_grace_seconds(),
            unhealthy_threshold: default_unhealthy_threshold(),
            healthy_threshold: default_healthy_threshold(),
        }
    }
}

impl Default for RestartPolicyConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            max_restarts: default_max_restarts(),
            window_seconds: default_restart_window_seconds(),
            backoff_seconds: default_restart_backoff_seconds(),
            max_backoff_seconds: default_restart_max_backoff_seconds(),
        }
    }
}

impl Default for LimitsConfig {
    fn default() -> Self {
        Self {
            max_connections: default_max_connections(),
            max_concurrent_requests: default_max_concurrent_requests(),
            max_request_body_bytes: default_max_request_body_bytes(),
            max_header_bytes: default_max_header_bytes(),
            max_header_count: default_max_header_count(),
            request_timeout_seconds: default_request_timeout_seconds(),
            idle_timeout_seconds: default_idle_timeout_seconds(),
        }
    }
}

impl AppConfig {
    /// Load and validate configuration from a TOML file.
    pub fn load(path: impl AsRef<Path>) -> Result<Self, ConfigError> {
        let path = path.as_ref();
        let contents = std::fs::read_to_string(path).map_err(|source| ConfigError::Read {
            path: path.to_path_buf(),
            source,
        })?;
        Self::parse(&contents).map_err(|error| match error {
            ConfigError::Validation(message) => ConfigError::Parse {
                path: path.to_path_buf(),
                message,
            },
            other => other,
        })
    }

    /// Parse and validate configuration from a TOML string.
    pub fn parse(contents: &str) -> Result<Self, ConfigError> {
        let config: Self = toml::from_str(contents)
            .map_err(|error| ConfigError::Validation(format!("TOML parse error: {error}")))?;
        config.validate()?;
        Ok(config)
    }

    /// Validate all fields and return an actionable error on failure.
    pub fn validate(&self) -> Result<(), ConfigError> {
        self.server.validate()?;
        self.storage.validate()?;
        self.limits.validate()?;
        self.proxy.validate()?;
        self.health.validate()?;
        self.metrics.validate()?;
        self.auth.validate()?;
        self.isolation.validate()?;
        self.validate_backends_and_routes()?;
        self.java.validate()?;
        self.validate_applications()?;
        Ok(())
    }

    /// Parsed application bind address.
    pub fn bind_address(&self) -> Result<SocketAddr, ConfigError> {
        self.server.bind_address()
    }

    /// Parsed management bind address.
    pub fn management_bind_address(&self) -> Result<SocketAddr, ConfigError> {
        self.server.management_bind_address()
    }
}

impl StorageConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.data_dir.trim().is_empty()
            || self.database.trim().is_empty()
            || self.logs_dir.trim().is_empty()
            || self.artifacts_dir.trim().is_empty()
            || self.staging_dir.trim().is_empty()
        {
            return Err(ConfigError::Validation(
                "storage paths must not be empty".to_owned(),
            ));
        }
        validate_range(
            "storage.max_upload_bytes",
            self.max_upload_bytes,
            1,
            512 * 1024 * 1024,
        )?;
        validate_range(
            "storage.max_extract_bytes",
            self.max_extract_bytes,
            1,
            2 * 1024 * 1024 * 1024,
        )?;
        validate_range(
            "storage.max_extract_entry_bytes",
            self.max_extract_entry_bytes,
            1,
            512 * 1024 * 1024,
        )?;
        if self.max_extract_entry_bytes > self.max_extract_bytes {
            return Err(ConfigError::Validation(
                "storage.max_extract_entry_bytes must not exceed storage.max_extract_bytes"
                    .to_owned(),
            ));
        }
        if self.max_extract_entries == 0 || self.max_extract_entries > 100_000 {
            return Err(ConfigError::Validation(
                "storage.max_extract_entries must be between 1 and 100000".to_owned(),
            ));
        }
        if let Some(path) = &self.secrets_key_file {
            if path.trim().is_empty() {
                return Err(ConfigError::Validation(
                    "storage.secrets_key_file must not be empty".to_owned(),
                ));
            }
        }
        if self.max_retained_deployments == 0 || self.max_retained_deployments > 50 {
            return Err(ConfigError::Validation(
                "storage.max_retained_deployments must be between 1 and 50".to_owned(),
            ));
        }
        Ok(())
    }

    /// Return the extraction limits enforced by upload validation and the WAR runtime.
    pub fn extract_limits(&self) -> ExtractLimits {
        ExtractLimits {
            max_compressed_bytes: self.max_upload_bytes,
            max_uncompressed_bytes: self.max_extract_bytes,
            max_entry_bytes: self.max_extract_entry_bytes,
            max_entries: self.max_extract_entries,
        }
    }
}

impl ServerConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err(ConfigError::Validation(
                "server.name must not be empty".to_owned(),
            ));
        }
        if name.len() > MAX_NAME_LEN {
            return Err(ConfigError::Validation(format!(
                "server.name must be at most {MAX_NAME_LEN} characters"
            )));
        }
        if self.shutdown_timeout_seconds == 0
            || self.shutdown_timeout_seconds > MAX_SHUTDOWN_TIMEOUT_SECONDS
        {
            return Err(ConfigError::Validation(format!(
                "server.shutdown_timeout_seconds must be between 1 and {MAX_SHUTDOWN_TIMEOUT_SECONDS}"
            )));
        }
        self.bind_address()?;
        self.management_bind_address()?;
        if self.console_dir.contains('\0') {
            return Err(ConfigError::Validation(
                "server.console_dir must not contain NUL bytes".to_owned(),
            ));
        }
        validate_optional_tls(
            "server.tls_cert",
            "server.tls_key",
            &self.tls_cert,
            &self.tls_key,
        )?;
        validate_optional_tls(
            "server.management_tls_cert",
            "server.management_tls_key",
            &self.management_tls_cert,
            &self.management_tls_key,
        )?;
        if self.console_origins.len() > 16 {
            return Err(ConfigError::Validation(
                "server.console_origins may contain at most 16 origins".to_owned(),
            ));
        }
        for origin in &self.console_origins {
            validate_console_origin(origin)?;
        }
        Ok(())
    }

    fn bind_address(&self) -> Result<SocketAddr, ConfigError> {
        self.http_bind.parse::<SocketAddr>().map_err(|_| {
            ConfigError::Validation(format!(
                "server.http_bind must be an IP socket address, got '{}'",
                self.http_bind
            ))
        })
    }

    /// Parsed management bind address. Non-loopback binds require management TLS.
    pub fn management_bind_address(&self) -> Result<SocketAddr, ConfigError> {
        let address = self.management_bind.parse::<SocketAddr>().map_err(|_| {
            ConfigError::Validation(format!(
                "server.management_bind must be an IP socket address, got '{}'",
                self.management_bind
            ))
        })?;
        if !address.ip().is_loopback()
            && !crate::tls::tls_configured(&self.management_tls_cert, &self.management_tls_key)
        {
            return Err(ConfigError::Validation(
                "server.management_bind may be non-loopback only when management TLS is configured"
                    .to_owned(),
            ));
        }
        Ok(address)
    }

    /// Shutdown drain timeout.
    pub fn shutdown_timeout(&self) -> Duration {
        Duration::from_secs(self.shutdown_timeout_seconds)
    }
}

impl LimitsConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        validate_range(
            "limits.max_connections",
            u64::from(self.max_connections),
            1,
            u64::from(MAX_CONNECTIONS),
        )?;
        validate_range(
            "limits.max_concurrent_requests",
            u64::from(self.max_concurrent_requests),
            1,
            u64::from(MAX_CONCURRENT_REQUESTS),
        )?;
        validate_range(
            "limits.max_request_body_bytes",
            self.max_request_body_bytes,
            1,
            MAX_REQUEST_BODY_BYTES,
        )?;
        validate_range(
            "limits.max_header_bytes",
            u64::from(self.max_header_bytes),
            u64::from(MIN_HEADER_BYTES),
            u64::from(MAX_HEADER_BYTES),
        )?;
        validate_range(
            "limits.max_header_count",
            u64::from(self.max_header_count),
            u64::from(MIN_HEADER_COUNT),
            u64::from(MAX_HEADER_COUNT),
        )?;
        validate_range(
            "limits.request_timeout_seconds",
            self.request_timeout_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        validate_range(
            "limits.idle_timeout_seconds",
            self.idle_timeout_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        Ok(())
    }

    /// Request processing timeout.
    pub fn request_timeout(&self) -> Duration {
        Duration::from_secs(self.request_timeout_seconds)
    }

    /// Header read / idle timeout.
    pub fn idle_timeout(&self) -> Duration {
        Duration::from_secs(self.idle_timeout_seconds)
    }
}

impl ProxyConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        validate_range(
            "proxy.connect_timeout_seconds",
            self.connect_timeout_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        validate_range(
            "proxy.pool_idle_timeout_seconds",
            self.pool_idle_timeout_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        validate_range(
            "proxy.read_timeout_seconds",
            self.read_timeout_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        if self.allowed_backend_cidrs.is_empty() {
            return Err(ConfigError::Validation(
                "proxy.allowed_backend_cidrs must not be empty".to_owned(),
            ));
        }
        for cidr in self
            .allowed_backend_cidrs
            .iter()
            .chain(self.trusted_proxies.iter())
        {
            crate::routing::cidr_contains(cidr, std::net::IpAddr::from([127, 0, 0, 1]))?;
        }
        Ok(())
    }

    /// Connect timeout for backend sockets.
    pub fn connect_timeout(&self) -> Duration {
        Duration::from_secs(self.connect_timeout_seconds)
    }

    /// Idle timeout for pooled backend connections.
    pub fn pool_idle_timeout(&self) -> Duration {
        Duration::from_secs(self.pool_idle_timeout_seconds)
    }

    /// Idle timeout while reading a backend response.
    pub fn read_timeout(&self) -> Duration {
        Duration::from_secs(self.read_timeout_seconds)
    }

    /// Return whether a backend IP is allowed by policy.
    pub fn backend_allowed(&self, ip: std::net::IpAddr) -> bool {
        self.allowed_backend_cidrs
            .iter()
            .any(|cidr| crate::routing::cidr_contains(cidr, ip).unwrap_or(false))
    }

    /// Return whether a peer may supply forwarded headers.
    pub fn peer_is_trusted(&self, ip: std::net::IpAddr) -> bool {
        self.trust_forwarded_headers
            && self
                .trusted_proxies
                .iter()
                .any(|cidr| crate::routing::cidr_contains(cidr, ip).unwrap_or(false))
    }
}

impl AppConfig {
    fn validate_backends_and_routes(&self) -> Result<(), ConfigError> {
        let mut backend_ids = std::collections::HashSet::new();
        for backend in &self.backends {
            if backend.id.trim().is_empty() {
                return Err(ConfigError::Validation(
                    "backend.id must not be empty".to_owned(),
                ));
            }
            if !backend_ids.insert(backend.id.clone()) {
                return Err(ConfigError::Validation(format!(
                    "duplicate backend id '{}'",
                    backend.id
                )));
            }
            if let Some(health) = &backend.health {
                health.validate(&backend.id)?;
            }
        }
        let checked = self
            .backends
            .iter()
            .filter(|backend| backend.health.as_ref().is_some_and(|health| health.enabled))
            .count();
        if checked > 256 {
            return Err(ConfigError::Validation(
                "at most 256 backends may enable active health checks".to_owned(),
            ));
        }
        crate::routing::Router::from_config(self).map(|_| ())
    }

    fn validate_applications(&self) -> Result<(), ConfigError> {
        let mut ids = std::collections::HashSet::new();
        for application in &self.applications {
            application.validate()?;
            if !ids.insert(application.id.clone()) {
                return Err(ConfigError::Validation(format!(
                    "duplicate application id '{}'",
                    application.id
                )));
            }
            if application.health.r#type != "process" {
                crate::probe::application_probe_host_allowed(
                    &application.health.host,
                    self.health.allow_private_application_probes,
                    &self.proxy.allowed_backend_cidrs,
                )
                .map_err(|message| {
                    ConfigError::Validation(format!("application '{}' {message}", application.id))
                })?;
            }
            if let Some(address) = &application.backend_address {
                let parsed = address.parse::<SocketAddr>().map_err(|_| {
                    ConfigError::Validation(format!(
                        "application '{}' backend_address must be an IP socket address",
                        application.id
                    ))
                })?;
                if crate::probe::is_blocked_probe_ip(parsed.ip()) {
                    return Err(ConfigError::Validation(format!(
                        "application '{}' backend_address {} is a blocked metadata or link-local address",
                        application.id, address
                    )));
                }
                if !self.proxy.backend_allowed(parsed.ip()) {
                    return Err(ConfigError::Validation(format!(
                        "application '{}' backend_address {} is not in proxy.allowed_backend_cidrs",
                        application.id, address
                    )));
                }
            }
        }
        Ok(())
    }
}

impl Default for IsolationConfig {
    fn default() -> Self {
        Self {
            mode: default_isolation_mode(),
            memory_bytes: None,
            cpu_percent: None,
            user: None,
            group: None,
            cgroup: None,
        }
    }
}

impl IsolationConfig {
    /// Return whether the operator required OS isolation.
    pub fn required(&self) -> bool {
        self.mode == "required"
    }

    fn validate(&self) -> Result<(), ConfigError> {
        match self.mode.as_str() {
            "off" | "required" => {}
            _ => {
                return Err(ConfigError::Validation(
                    "isolation.mode must be 'off' or 'required'".to_owned(),
                ));
            }
        }
        if self.mode == "off"
            && (self.memory_bytes.is_some()
                || self.cpu_percent.is_some()
                || self.user.is_some()
                || self.group.is_some()
                || self.cgroup.is_some())
        {
            return Err(ConfigError::Validation(
                "isolation controls require isolation.mode = \"required\"".to_owned(),
            ));
        }
        if let Some(memory) = self.memory_bytes {
            validate_range(
                "isolation.memory_bytes",
                memory,
                32 * 1024 * 1024,
                1024 * 1024 * 1024 * 1024,
            )?;
        }
        if let Some(cpu) = self.cpu_percent {
            if cpu == 0 || cpu > 100 {
                return Err(ConfigError::Validation(
                    "isolation.cpu_percent must be between 1 and 100".to_owned(),
                ));
            }
        }
        validate_optional_identity("isolation.user", self.user.as_deref())?;
        validate_optional_identity("isolation.group", self.group.as_deref())?;
        if let Some(cgroup) = &self.cgroup {
            if cgroup.trim().is_empty() {
                return Err(ConfigError::Validation(
                    "isolation.cgroup must not be empty".to_owned(),
                ));
            }
        }
        if self.required() {
            #[cfg(windows)]
            {
                if self.user.is_some() || self.group.is_some() || self.cgroup.is_some() {
                    return Err(ConfigError::Validation(
                        "isolation.user, isolation.group, and isolation.cgroup are not supported on Windows"
                            .to_owned(),
                    ));
                }
            }
            #[cfg(unix)]
            {
                if self.user.is_none() && self.memory_bytes.is_none() && self.cgroup.is_none() {
                    return Err(ConfigError::Validation(
                        "isolation.mode = \"required\" on Linux needs isolation.user, isolation.memory_bytes, or isolation.cgroup"
                            .to_owned(),
                    ));
                }
                if (self.memory_bytes.is_some() || self.cpu_percent.is_some())
                    && self.cgroup.is_none()
                {
                    return Err(ConfigError::Validation(
                        "isolation.memory_bytes and isolation.cpu_percent require isolation.cgroup on Linux"
                            .to_owned(),
                    ));
                }
            }
        }
        Ok(())
    }
}

fn validate_optional_identity(name: &str, value: Option<&str>) -> Result<(), ConfigError> {
    if let Some(value) = value {
        if value.trim().is_empty() || value.len() > MAX_NAME_LEN {
            return Err(ConfigError::Validation(format!(
                "{name} must be 1-{MAX_NAME_LEN} characters"
            )));
        }
    }
    Ok(())
}

fn default_isolation_mode() -> String {
    "off".to_owned()
}

impl JavaConfig {
    fn validate(&self) -> Result<(), ConfigError> {
        if self.min_version == 0 || self.min_version > 99 {
            return Err(ConfigError::Validation(
                "java.min_version must be between 1 and 99".to_owned(),
            ));
        }
        if let Some(home) = &self.home {
            if home.trim().is_empty() {
                return Err(ConfigError::Validation(
                    "java.home must not be empty".to_owned(),
                ));
            }
        }
        Ok(())
    }
}

impl ApplicationConfig {
    /// Validate identifier, JAR path, timeouts, health, and restart policy.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let id = self.id.trim();
        if id.is_empty() {
            return Err(ConfigError::Validation(
                "application.id must not be empty".to_owned(),
            ));
        }
        if id.len() > MAX_NAME_LEN
            || !id
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        {
            return Err(ConfigError::Validation(format!(
                "application.id '{id}' must be 1-{MAX_NAME_LEN} ASCII letters, digits, '-' or '_'"
            )));
        }
        if let Some(name) = &self.name {
            if name.trim().is_empty() || name.len() > MAX_NAME_LEN {
                return Err(ConfigError::Validation(format!(
                    "application '{id}' name must be 1-{MAX_NAME_LEN} characters"
                )));
            }
        }
        validate_artifact_path(&self.artifact_type, &self.jar)?;
        if self.artifact_type != "EXECUTABLE_JAR" && self.artifact_type != "WAR" {
            return Err(ConfigError::Validation(format!(
                "application '{id}' artifact_type must be EXECUTABLE_JAR or WAR"
            )));
        }
        if self.artifact_type == "WAR" {
            validate_context_path(&self.context_path)?;
        }
        if let Some(home) = &self.java_home {
            if home.trim().is_empty() {
                return Err(ConfigError::Validation(format!(
                    "application '{id}' java_home must not be empty"
                )));
            }
        }
        if let Some(directory) = &self.working_directory {
            if directory.trim().is_empty() {
                return Err(ConfigError::Validation(format!(
                    "application '{id}' working_directory must not be empty"
                )));
            }
        }
        validate_range(
            &format!("application '{id}' startup_timeout_seconds"),
            self.startup_timeout_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        validate_range(
            &format!("application '{id}' shutdown_timeout_seconds"),
            self.shutdown_timeout_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        self.health.validate(id)?;
        self.restart.validate(id)?;
        if let Some(address) = &self.backend_address {
            validate_backend_address(id, address)?;
        }
        Ok(())
    }

    /// Display name used in logs.
    pub fn display_name(&self) -> &str {
        self.name.as_deref().unwrap_or(self.id.as_str())
    }
}

impl HealthCheckConfig {
    fn validate(&self, application_id: &str) -> Result<(), ConfigError> {
        match self.r#type.as_str() {
            "http" | "tcp" | "process" => {}
            other => {
                return Err(ConfigError::Validation(format!(
                    "application '{application_id}' health.type must be http, tcp, or process, got '{other}'"
                )));
            }
        }
        if self.r#type != "process" && self.port.is_none() {
            return Err(ConfigError::Validation(format!(
                "application '{application_id}' health.port is required for {} checks",
                self.r#type
            )));
        }
        if let Err(message) = crate::probe::validate_probe_path(&self.path) {
            return Err(ConfigError::Validation(format!(
                "application '{application_id}' {message}"
            )));
        }
        if self.r#type != "process" {
            if let Err(message) = crate::probe::validate_application_probe_host_format(&self.host) {
                return Err(ConfigError::Validation(format!(
                    "application '{application_id}' {message}"
                )));
            }
        }
        if self.expected_status_min == 0
            || self.expected_status_max > 599
            || self.expected_status_min > self.expected_status_max
        {
            return Err(ConfigError::Validation(format!(
                "application '{application_id}' health status range is invalid"
            )));
        }
        validate_range(
            &format!("application '{application_id}' health.interval_seconds"),
            self.interval_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        validate_range(
            &format!("application '{application_id}' health.timeout_seconds"),
            self.timeout_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        validate_range(
            &format!("application '{application_id}' health.startup_grace_seconds"),
            self.startup_grace_seconds,
            0,
            MAX_TIMEOUT_SECONDS,
        )?;
        if self.unhealthy_threshold == 0 || self.healthy_threshold == 0 {
            return Err(ConfigError::Validation(format!(
                "application '{application_id}' health thresholds must be at least 1"
            )));
        }
        Ok(())
    }
}

impl RestartPolicyConfig {
    fn validate(&self, application_id: &str) -> Result<(), ConfigError> {
        validate_range(
            &format!("application '{application_id}' restart.window_seconds"),
            self.window_seconds,
            1,
            MAX_TIMEOUT_SECONDS,
        )?;
        validate_range(
            &format!("application '{application_id}' restart.backoff_seconds"),
            self.backoff_seconds,
            0,
            MAX_TIMEOUT_SECONDS,
        )?;
        validate_range(
            &format!("application '{application_id}' restart.max_backoff_seconds"),
            self.max_backoff_seconds,
            self.backoff_seconds.max(1),
            MAX_TIMEOUT_SECONDS,
        )?;
        if self.max_restarts > 100 {
            return Err(ConfigError::Validation(format!(
                "application '{application_id}' restart.max_restarts must be at most 100"
            )));
        }
        Ok(())
    }
}

fn default_artifact_type() -> String {
    "EXECUTABLE_JAR".to_owned()
}

fn default_context_path() -> String {
    "/".to_owned()
}

fn validate_backend_address(application_id: &str, address: &str) -> Result<(), ConfigError> {
    let parsed = address.parse::<SocketAddr>().map_err(|_| {
        ConfigError::Validation(format!(
            "application '{application_id}' backend_address must be an IP socket address, got '{address}'"
        ))
    })?;
    if parsed.port() == 0 {
        return Err(ConfigError::Validation(format!(
            "application '{application_id}' backend_address must use a non-zero port"
        )));
    }
    Ok(())
}

fn validate_artifact_path(artifact_type: &str, path: &str) -> Result<(), ConfigError> {
    let trimmed = path.trim();
    if trimmed.is_empty() {
        return Err(ConfigError::Validation(
            "application.jar must not be empty".to_owned(),
        ));
    }
    if trimmed.contains('\0') {
        return Err(ConfigError::Validation(
            "application.jar must not contain NUL bytes".to_owned(),
        ));
    }
    let lower = trimmed.to_ascii_lowercase();
    match artifact_type {
        "WAR" if lower.ends_with(".war") => Ok(()),
        "WAR" => Err(ConfigError::Validation(format!(
            "application.jar must end with .war for WAR applications, got '{trimmed}'"
        ))),
        _ if lower.ends_with(".jar") => Ok(()),
        _ => Err(ConfigError::Validation(format!(
            "application.jar must end with .jar, got '{trimmed}'"
        ))),
    }
}

fn validate_context_path(path: &str) -> Result<(), ConfigError> {
    if path.is_empty() || !path.starts_with('/') || path.contains("..") || path.contains('\0') {
        return Err(ConfigError::Validation(
            "application.context_path must be an absolute path without '..'".to_owned(),
        ));
    }
    Ok(())
}

fn validate_range(name: &str, value: u64, min: u64, max: u64) -> Result<(), ConfigError> {
    if value < min || value > max {
        return Err(ConfigError::Validation(format!(
            "{name} must be between {min} and {max}"
        )));
    }
    Ok(())
}

fn default_server_name() -> String {
    "yooz-local".to_owned()
}

fn default_http_bind() -> String {
    "0.0.0.0:8080".to_owned()
}

fn default_management_bind() -> String {
    "127.0.0.1:9090".to_owned()
}

fn default_console_dir() -> String {
    "./yooz-console/out".to_owned()
}

fn default_metrics_interval() -> u64 {
    5
}

fn default_metrics_retention() -> u32 {
    120
}

fn default_session_ttl() -> u64 {
    28_800
}

fn default_login_max_attempts() -> u32 {
    5
}

fn default_login_window() -> u64 {
    60
}

fn validate_console_origin(origin: &str) -> Result<(), ConfigError> {
    let origin = origin.trim();
    if origin.is_empty()
        || origin.contains('@')
        || origin.contains('/') && !origin.starts_with("http://") && !origin.starts_with("https://")
    {
        return Err(ConfigError::Validation(
            "server.console_origins entries must be http(s) origins without a path".to_owned(),
        ));
    }
    let (https, rest) = if let Some(rest) = origin.strip_prefix("https://") {
        (true, rest)
    } else if let Some(rest) = origin.strip_prefix("http://") {
        (false, rest)
    } else {
        return Err(ConfigError::Validation(
            "server.console_origins entries must start with http:// or https://".to_owned(),
        ));
    };
    if rest.is_empty() || rest.contains('/') || rest.contains('@') {
        return Err(ConfigError::Validation(
            "server.console_origins entries must be origins without a path".to_owned(),
        ));
    }
    let host = if let Some(stripped) = rest.strip_prefix('[') {
        stripped.split(']').next().unwrap_or("")
    } else {
        rest.split(':').next().unwrap_or("")
    };
    let loopback = host == "localhost" || host == "127.0.0.1" || host == "::1";
    if !loopback && !https {
        return Err(ConfigError::Validation(
            "remote server.console_origins entries must use https://".to_owned(),
        ));
    }
    Ok(())
}

fn validate_optional_tls(
    cert_label: &str,
    key_label: &str,
    cert: &Option<String>,
    key: &Option<String>,
) -> Result<(), ConfigError> {
    match (cert, key) {
        (None, None) => Ok(()),
        (Some(cert), Some(key)) => {
            crate::tls::validate_pem_path(cert_label, cert)?;
            crate::tls::validate_pem_path(key_label, key)
        }
        _ => Err(ConfigError::Validation(format!(
            "{cert_label} and {key_label} must be set together"
        ))),
    }
}

fn default_data_dir() -> String {
    "./data".to_owned()
}

fn default_database_path() -> String {
    "./data/yooz.db".to_owned()
}

fn default_logs_dir() -> String {
    "./logs".to_owned()
}

fn default_artifacts_dir() -> String {
    "./data/artifacts".to_owned()
}

fn default_staging_dir() -> String {
    "./data/staging".to_owned()
}

fn default_max_upload_bytes() -> u64 {
    64 * 1024 * 1024
}

fn default_max_extract_bytes() -> u64 {
    256 * 1024 * 1024
}

fn default_max_extract_entry_bytes() -> u64 {
    64 * 1024 * 1024
}

fn default_max_extract_entries() -> u32 {
    10_000
}

fn default_max_retained_deployments() -> u32 {
    5
}

fn default_shutdown_timeout_seconds() -> u64 {
    30
}

fn default_max_connections() -> u32 {
    10_000
}

fn default_max_concurrent_requests() -> u32 {
    10_000
}

fn default_max_request_body_bytes() -> u64 {
    10_485_760
}

fn default_max_header_bytes() -> u32 {
    32_768
}

fn default_max_header_count() -> u32 {
    100
}

fn default_request_timeout_seconds() -> u64 {
    60
}

fn default_idle_timeout_seconds() -> u64 {
    75
}

fn default_true() -> bool {
    true
}

fn default_connect_timeout_seconds() -> u64 {
    5
}

fn default_pool_idle_timeout_seconds() -> u64 {
    30
}

fn default_read_timeout_seconds() -> u64 {
    30
}

fn default_java_min_version() -> u32 {
    21
}

fn default_startup_timeout_seconds() -> u64 {
    60
}

fn default_app_shutdown_timeout_seconds() -> u64 {
    30
}

fn default_health_type() -> String {
    "process".to_owned()
}

fn default_backend_health_type() -> String {
    "tcp".to_owned()
}

fn default_backend_connect_timeout_seconds() -> u64 {
    1
}

fn validate_health_timing(
    prefix: &str,
    interval_seconds: u64,
    connect_timeout_seconds: u64,
    timeout_seconds: u64,
    unhealthy_threshold: u32,
    healthy_threshold: u32,
) -> Result<(), ConfigError> {
    validate_range(
        &format!("{prefix}.interval_seconds"),
        interval_seconds,
        1,
        MAX_TIMEOUT_SECONDS,
    )?;
    validate_range(
        &format!("{prefix}.connect_timeout_seconds"),
        connect_timeout_seconds,
        1,
        MAX_TIMEOUT_SECONDS,
    )?;
    validate_range(
        &format!("{prefix}.timeout_seconds"),
        timeout_seconds,
        1,
        MAX_TIMEOUT_SECONDS,
    )?;
    if unhealthy_threshold == 0 || healthy_threshold == 0 {
        return Err(ConfigError::Validation(format!(
            "{prefix} thresholds must be at least 1"
        )));
    }
    if unhealthy_threshold > 100 || healthy_threshold > 100 {
        return Err(ConfigError::Validation(format!(
            "{prefix} thresholds must be at most 100"
        )));
    }
    Ok(())
}

fn default_health_host() -> String {
    "127.0.0.1".to_owned()
}

fn default_health_path() -> String {
    "/health".to_owned()
}

fn default_health_status_min() -> u16 {
    200
}

fn default_health_status_max() -> u16 {
    399
}

fn default_health_interval_seconds() -> u64 {
    5
}

fn default_health_timeout_seconds() -> u64 {
    2
}

fn default_startup_grace_seconds() -> u64 {
    15
}

fn default_unhealthy_threshold() -> u32 {
    3
}

fn default_healthy_threshold() -> u32 {
    1
}

fn default_max_restarts() -> u32 {
    3
}

fn default_restart_window_seconds() -> u64 {
    60
}

fn default_restart_backoff_seconds() -> u64 {
    1
}

fn default_restart_max_backoff_seconds() -> u64 {
    10
}

fn default_allowed_backend_cidrs() -> Vec<String> {
    vec![
        "127.0.0.0/8".to_owned(),
        "::1/128".to_owned(),
        "10.0.0.0/8".to_owned(),
        "172.16.0.0/12".to_owned(),
        "192.168.0.0/16".to_owned(),
    ]
}

#[cfg(test)]
mod tests {
    use super::AppConfig;

    #[test]
    fn parses_phase1_sample() {
        let config = AppConfig::parse(
            r#"
            [server]
            name = "yooz-local"
            http_bind = "127.0.0.1:8080"
            shutdown_timeout_seconds = 15

            [limits]
            max_connections = 32
            max_concurrent_requests = 16
            max_request_body_bytes = 1024
            max_header_bytes = 4096
            max_header_count = 32
            request_timeout_seconds = 5
            idle_timeout_seconds = 10
            "#,
        )
        .expect("valid sample");

        assert_eq!(config.server.http_bind, "127.0.0.1:8080");
        assert_eq!(config.limits.max_connections, 32);
        assert_eq!(config.server.shutdown_timeout_seconds, 15);
    }

    #[test]
    fn applies_defaults_for_empty_document() {
        let config = AppConfig::parse("").expect("defaults");
        assert_eq!(config.server.http_bind, "0.0.0.0:8080");
        assert_eq!(config.server.management_bind, "127.0.0.1:9090");
        assert_eq!(config.server.console_dir, "./yooz-console/out");
        assert_eq!(config.storage.database, "./data/yooz.db");
        assert_eq!(config.storage.artifacts_dir, "./data/artifacts");
        assert_eq!(config.storage.max_upload_bytes, 64 * 1024 * 1024);
        assert_eq!(config.storage.max_extract_bytes, 256 * 1024 * 1024);
        assert_eq!(config.storage.max_extract_entry_bytes, 64 * 1024 * 1024);
        assert_eq!(config.storage.max_extract_entries, 10_000);
        assert_eq!(config.limits.max_header_count, 100);
        assert_eq!(config.isolation.mode, "off");
        assert!(!config.isolation.required());
    }

    #[test]
    fn parses_backend_health_policy() {
        let config = AppConfig::parse(
            r#"
            [health]
            war_enabled = true
            interval_seconds = 2

            [[backends]]
            id = "app"
            address = "127.0.0.1:18081"

            [backends.health]
            enabled = true
            type = "http"
            path = "/ready"
            unhealthy_threshold = 4
            "#,
        )
        .expect("backend health");
        assert!(config.health.war_enabled);
        assert_eq!(config.health.interval_seconds, 2);
        let health = config.backends[0].health.as_ref().expect("backend health");
        assert_eq!(health.path, "/ready");
        assert_eq!(health.unhealthy_threshold, 4);
    }

    #[test]
    fn parses_war_application() {
        let config = AppConfig::parse(
            r#"
            [[applications]]
            id = "hello"
            artifact_type = "WAR"
            jar = "examples/war-fixtures/minimal-hello/target/minimal-hello.war"
            context_path = "/"
            "#,
        )
        .expect("war application");
        assert_eq!(config.applications[0].artifact_type, "WAR");
        assert_eq!(config.applications[0].context_path, "/");
    }

    #[test]
    fn rejects_insecure_remote_console_origin() {
        let error = AppConfig::parse(
            r#"
            [server]
            console_origins = ["http://console.example"]
            "#,
        )
        .expect_err("remote http origin");
        assert!(error.to_string().contains("https://"));
    }

    #[test]
    fn parses_https_console_origin() {
        let config = AppConfig::parse(
            r#"
            [server]
            console_origins = ["https://console.example"]
            "#,
        )
        .expect("https origin");
        assert_eq!(config.server.console_origins, ["https://console.example"]);
    }

    #[test]
    fn rejects_unknown_fields() {
        let error = AppConfig::parse(
            r#"
            [server]
            http_bind = "127.0.0.1:8080"
            unknown_field = true
            "#,
        )
        .expect_err("unknown fields must fail");
        assert!(
            error.to_string().contains("unknown_field") || error.to_string().contains("unknown")
        );
    }

    #[test]
    fn rejects_invalid_bind_address() {
        let error = AppConfig::parse(
            r#"
            [server]
            http_bind = "not-an-address"
            "#,
        )
        .expect_err("invalid bind");
        assert!(error.to_string().contains("http_bind"));
    }

    #[test]
    fn rejects_invalid_application_backend_address() {
        let error = AppConfig::parse(
            r#"
            [[applications]]
            id = "sample"
            jar = "app.jar"
            backend_address = "localhost:18081"
            "#,
        )
        .expect_err("hostname backend");
        assert!(error.to_string().contains("backend_address"));
    }

    #[test]
    fn rejects_backend_address_outside_allowed_cidrs() {
        let error = AppConfig::parse(
            r#"
            [[applications]]
            id = "sample"
            jar = "app.jar"
            backend_address = "8.8.8.8:80"
            "#,
        )
        .expect_err("disallowed cidr");
        assert!(error.to_string().contains("allowed_backend_cidrs"));
    }

    #[test]
    fn parses_application_with_nested_health() {
        let config = AppConfig::parse(
            r#"
            [[applications]]
            id = "sample"
            jar = "examples/sample-spring-boot/target/sample-spring-boot-0.1.0.jar"
            args = ["--server.port=18081"]

            [applications.health]
            type = "http"
            port = 18081
            path = "/hello"
            "#,
        )
        .expect("application config");
        assert_eq!(config.applications.len(), 1);
        assert_eq!(config.applications[0].health.r#type, "http");
        assert_eq!(config.applications[0].health.port, Some(18081));
    }

    #[test]
    fn rejects_http_health_without_port() {
        let error = AppConfig::parse(
            r#"
            [[applications]]
            id = "sample"
            jar = "app.jar"

            [applications.health]
            type = "http"
            "#,
        )
        .expect_err("missing port");
        assert!(error.to_string().contains("health.port"));
    }

    #[test]
    fn rejects_non_loopback_management_bind() {
        let error = AppConfig::parse(
            r#"
            [server]
            management_bind = "0.0.0.0:9090"
            "#,
        )
        .expect_err("public management bind");
        assert!(error.to_string().contains("loopback"));
    }

    #[test]
    fn rejects_zero_limits() {
        let error = AppConfig::parse(
            r#"
            [limits]
            max_connections = 0
            "#,
        )
        .expect_err("zero connections");
        assert!(error.to_string().contains("max_connections"));
    }

    #[test]
    fn rejects_invalid_extract_limits() {
        let error = AppConfig::parse(
            r#"
            [storage]
            max_extract_bytes = 10
            max_extract_entry_bytes = 20
            "#,
        )
        .expect_err("entry larger than total");
        assert!(error.to_string().contains("max_extract_entry_bytes"));
        let zero = AppConfig::parse(
            r#"
            [storage]
            max_extract_entries = 0
            "#,
        )
        .expect_err("zero entries");
        assert!(zero.to_string().contains("max_extract_entries"));
    }

    #[test]
    fn rejects_invalid_isolation() {
        let mode = AppConfig::parse(
            r#"
            [isolation]
            mode = "maybe"
            "#,
        )
        .expect_err("bad mode");
        assert!(mode.to_string().contains("isolation.mode"));
        let silent = AppConfig::parse(
            r#"
            [isolation]
            mode = "off"
            memory_bytes = 67108864
            "#,
        )
        .expect_err("off cannot carry limits");
        assert!(silent.to_string().contains("isolation.mode"));
        let cpu = AppConfig::parse(
            r#"
            [isolation]
            mode = "required"
            cpu_percent = 0
            "#,
        )
        .expect_err("cpu");
        assert!(cpu.to_string().contains("cpu_percent"));
    }

    #[test]
    fn accepts_required_isolation_for_this_platform() {
        #[cfg(windows)]
        let document = r#"
            [isolation]
            mode = "required"
            memory_bytes = 536870912
            cpu_percent = 50
            "#;
        #[cfg(unix)]
        let document = r#"
            [isolation]
            mode = "required"
            user = "yooz-app"
            cgroup = "/sys/fs/cgroup/yooz"
            memory_bytes = 536870912
            cpu_percent = 50
            "#;
        let config = AppConfig::parse(document).expect("required isolation");
        assert!(config.isolation.required());
        assert_eq!(config.isolation.memory_bytes, Some(536_870_912));
    }

    #[test]
    fn application_debug_redacts_environment_values() {
        let config = AppConfig::parse(
            r#"
            [[applications]]
            id = "sample"
            jar = "app.jar"
            env = { TOKEN = "super-secret-value" }
            "#,
        )
        .expect("config");
        let debug = format!("{:?}", config.applications[0]);
        assert!(debug.contains("TOKEN"), "{debug}");
        assert!(
            !debug.contains("super-secret-value"),
            "environment value leaked: {debug}"
        );
    }

    #[test]
    fn rejects_non_loopback_application_health_hosts() {
        let metadata = AppConfig::parse(
            r#"
            [[applications]]
            id = "sample"
            jar = "app.jar"
            [applications.health]
            type = "http"
            host = "169.254.169.254"
            port = 80
            "#,
        )
        .expect_err("metadata");
        assert!(
            metadata.to_string().contains("blocked") || metadata.to_string().contains("loopback")
        );

        let public = AppConfig::parse(
            r#"
            [[applications]]
            id = "sample"
            jar = "app.jar"
            [applications.health]
            type = "tcp"
            host = "8.8.8.8"
            port = 53
            "#,
        )
        .expect_err("public");
        assert!(public.to_string().contains("loopback"));

        let hostname = AppConfig::parse(
            r#"
            [[applications]]
            id = "sample"
            jar = "app.jar"
            [applications.health]
            type = "http"
            host = "example.com"
            port = 80
            "#,
        )
        .expect_err("hostname");
        assert!(hostname.to_string().contains("localhost") || hostname.to_string().contains("IP"));
    }

    #[test]
    fn secrets_key_file_must_not_be_empty() {
        let error = AppConfig::parse(
            r#"
            [storage]
            secrets_key_file = "  "
            "#,
        )
        .expect_err("empty key file");
        assert!(error.to_string().contains("secrets_key_file"));
    }
}
