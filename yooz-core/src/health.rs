//! Backend health states, probes, and the bounded Core health checker.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::{watch, Semaphore};
use tokio::task::JoinHandle;
use tokio::time::timeout;
use tracing::warn;

use crate::config::{BackendHealthConfig, CoreHealthConfig};
use crate::routing::Router;

/// Maximum concurrent health probes across all backends.
pub const MAX_CONCURRENT_PROBES: usize = 32;

/// Observable backend health used by routing eligibility.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BackendHealthState {
    /// Checks are enabled and the backend has not yet become healthy.
    Starting,
    /// The backend may receive new requests.
    Healthy,
    /// Consecutive failures reached the configured threshold.
    Unhealthy,
    /// The backend is accumulating successes after a failure or start.
    Recovering,
    /// No health record exists for the backend.
    Unknown,
}

impl BackendHealthState {
    /// Return whether new requests may be sent to this backend.
    pub fn eligible(self) -> bool {
        matches!(self, Self::Healthy)
    }

    /// Stable lowercase name for logs and tests.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Starting => "starting",
            Self::Healthy => "healthy",
            Self::Unhealthy => "unhealthy",
            Self::Recovering => "recovering",
            Self::Unknown => "unknown",
        }
    }
}

/// Consecutive probe counters for one backend.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HealthCounters {
    /// Current health state.
    pub state: BackendHealthState,
    /// Successes since the last failure.
    pub consecutive_success: u32,
    /// Failures since the last success.
    pub consecutive_failure: u32,
}

impl HealthCounters {
    /// Initial counters for a backend with checks enabled.
    pub fn starting() -> Self {
        Self {
            state: BackendHealthState::Starting,
            consecutive_success: 0,
            consecutive_failure: 0,
        }
    }

    /// Initial counters for a backend that is already eligible.
    pub fn healthy() -> Self {
        Self {
            state: BackendHealthState::Healthy,
            consecutive_success: 0,
            consecutive_failure: 0,
        }
    }
}

/// Compiled probe policy for one backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackendHealthPolicy {
    /// Whether active checks and gating are enabled.
    pub enabled: bool,
    /// `true` for HTTP probes, `false` for TCP connect probes.
    pub http: bool,
    /// HTTP path used by HTTP probes.
    pub path: String,
    /// Inclusive minimum successful HTTP status.
    pub expected_status_min: u16,
    /// Inclusive maximum successful HTTP status.
    pub expected_status_max: u16,
    /// Delay between probes.
    pub interval: Duration,
    /// TCP connect timeout.
    pub connect_timeout: Duration,
    /// HTTP write/read timeout.
    pub response_timeout: Duration,
    /// Consecutive failures required to become unhealthy.
    pub unhealthy_threshold: u32,
    /// Consecutive successes required to become healthy.
    pub healthy_threshold: u32,
    /// Send WAR runtime protocol headers when a token is present.
    pub require_runtime_token: bool,
}

impl BackendHealthPolicy {
    /// Policy used when a TOML backend omits `[backends.health]`.
    pub fn disabled() -> Self {
        Self {
            enabled: false,
            http: false,
            path: "/health".to_owned(),
            expected_status_min: 200,
            expected_status_max: 399,
            interval: Duration::from_secs(5),
            connect_timeout: Duration::from_secs(1),
            response_timeout: Duration::from_secs(2),
            unhealthy_threshold: 3,
            healthy_threshold: 1,
            require_runtime_token: false,
        }
    }

    /// Compile a configured backend health table.
    pub fn from_backend(config: &BackendHealthConfig) -> Self {
        Self {
            enabled: config.enabled,
            http: config.r#type == "http",
            path: config.path.clone(),
            expected_status_min: config.expected_status_min,
            expected_status_max: config.expected_status_max,
            interval: Duration::from_secs(config.interval_seconds),
            connect_timeout: Duration::from_secs(config.connect_timeout_seconds),
            response_timeout: Duration::from_secs(config.timeout_seconds),
            unhealthy_threshold: config.unhealthy_threshold,
            healthy_threshold: config.healthy_threshold,
            require_runtime_token: false,
        }
    }

    /// Compile published JAR backend health defaults.
    pub fn from_jar(config: &CoreHealthConfig, health: &crate::config::HealthCheckConfig) -> Self {
        Self {
            enabled: true,
            http: health.r#type == "http",
            path: health.path.clone(),
            expected_status_min: health.expected_status_min,
            expected_status_max: health.expected_status_max,
            interval: Duration::from_secs(config.interval_seconds),
            connect_timeout: Duration::from_secs(config.connect_timeout_seconds),
            response_timeout: Duration::from_secs(config.timeout_seconds),
            unhealthy_threshold: config.unhealthy_threshold,
            healthy_threshold: config.healthy_threshold,
            require_runtime_token: false,
        }
    }

    /// Compile WAR runtime health defaults.
    pub fn from_war(config: &CoreHealthConfig) -> Self {
        Self {
            enabled: config.war_enabled,
            http: true,
            path: "/__yooz/health".to_owned(),
            expected_status_min: 200,
            expected_status_max: 399,
            interval: Duration::from_secs(config.interval_seconds),
            connect_timeout: Duration::from_secs(config.connect_timeout_seconds),
            response_timeout: Duration::from_secs(config.timeout_seconds),
            unhealthy_threshold: config.unhealthy_threshold,
            healthy_threshold: config.healthy_threshold,
            require_runtime_token: true,
        }
    }
}

/// Target snapshot used by one probe.
#[derive(Clone)]
pub struct HealthTarget {
    /// Backend identifier.
    pub backend_id: String,
    /// Backend socket address.
    pub address: SocketAddr,
    /// Optional WAR runtime token. Never logged.
    pub runtime_token: Option<String>,
    /// Probe policy.
    pub policy: BackendHealthPolicy,
}

impl std::fmt::Debug for HealthTarget {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("HealthTarget")
            .field("backend_id", &self.backend_id)
            .field("address", &self.address)
            .field(
                "runtime_token",
                &self.runtime_token.as_ref().map(|_| "<redacted>"),
            )
            .field("policy", &self.policy)
            .finish()
    }
}

/// Apply one probe result to the health state machine.
pub fn apply_probe(
    counters: &mut HealthCounters,
    success: bool,
    unhealthy_threshold: u32,
    healthy_threshold: u32,
) {
    if success {
        counters.consecutive_success = counters.consecutive_success.saturating_add(1);
        counters.consecutive_failure = 0;
        match counters.state {
            BackendHealthState::Healthy => {}
            BackendHealthState::Starting
            | BackendHealthState::Unhealthy
            | BackendHealthState::Recovering
            | BackendHealthState::Unknown => {
                if counters.consecutive_success >= healthy_threshold {
                    counters.state = BackendHealthState::Healthy;
                } else {
                    counters.state = BackendHealthState::Recovering;
                }
            }
        }
        return;
    }

    counters.consecutive_failure = counters.consecutive_failure.saturating_add(1);
    counters.consecutive_success = 0;
    match counters.state {
        BackendHealthState::Healthy | BackendHealthState::Starting => {
            if counters.consecutive_failure >= unhealthy_threshold {
                counters.state = BackendHealthState::Unhealthy;
            }
        }
        BackendHealthState::Recovering
        | BackendHealthState::Unhealthy
        | BackendHealthState::Unknown => {
            counters.state = BackendHealthState::Unhealthy;
        }
    }
}

/// Run one health probe against a backend.
pub async fn probe(target: &HealthTarget) -> bool {
    if !crate::probe::backend_probe_allowed(target.address, target.policy.require_runtime_token) {
        return false;
    }
    if crate::probe::validate_probe_path(&target.policy.path).is_err() {
        return false;
    }
    if target.policy.http {
        http_probe(target).await
    } else {
        tcp_probe(target).await
    }
}

async fn tcp_probe(target: &HealthTarget) -> bool {
    timeout(
        target.policy.connect_timeout,
        TcpStream::connect(target.address),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .is_some()
}

async fn http_probe(target: &HealthTarget) -> bool {
    let Ok(Ok(mut stream)) = timeout(
        target.policy.connect_timeout,
        TcpStream::connect(target.address),
    )
    .await
    else {
        return false;
    };
    let host = target.address.ip().to_string();
    let request = match target.runtime_token.as_deref() {
        Some(token) if target.policy.require_runtime_token => format!(
            "GET {} HTTP/1.1\r\nHost: {host}\r\nX-YOOZ-Runtime-Protocol: 1\r\nX-YOOZ-Runtime-Token: {token}\r\nConnection: close\r\n\r\n",
            target.policy.path
        ),
        _ => format!(
            "GET {} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n",
            target.policy.path
        ),
    };
    if timeout(
        target.policy.response_timeout,
        stream.write_all(request.as_bytes()),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .is_none()
    {
        return false;
    }
    let mut buffer = vec![0_u8; 1024];
    let Ok(Ok(read)) = timeout(target.policy.response_timeout, stream.read(&mut buffer)).await
    else {
        return false;
    };
    parse_status(&buffer[..read])
        .map(|status| {
            status >= target.policy.expected_status_min
                && status <= target.policy.expected_status_max
        })
        .unwrap_or(false)
}

fn parse_status(response: &[u8]) -> Option<u16> {
    let text = std::str::from_utf8(response).ok()?;
    let line = text.lines().next()?;
    let mut parts = line.split_whitespace();
    let _version = parts.next()?;
    parts.next()?.parse().ok()
}

/// Run health-check tasks until `shutdown` is set.
pub async fn run_health_checker(router: Arc<Router>, mut shutdown: watch::Receiver<bool>) {
    let probes = Arc::new(Semaphore::new(MAX_CONCURRENT_PROBES));
    let mut tasks: HashMap<String, (u64, JoinHandle<()>)> = HashMap::new();
    let mut generation = router.health_generation();
    loop {
        reconcile_tasks(&router, &probes, &shutdown, &mut tasks);
        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
            }
            _ = tokio::time::sleep(Duration::from_millis(200)) => {
                let next = router.health_generation();
                if next != generation {
                    generation = next;
                }
            }
        }
    }
    for (_, handle) in tasks.into_values() {
        handle.abort();
        let _ = handle.await;
    }
}

fn reconcile_tasks(
    router: &Arc<Router>,
    probes: &Arc<Semaphore>,
    shutdown: &watch::Receiver<bool>,
    tasks: &mut HashMap<String, (u64, JoinHandle<()>)>,
) {
    let targets = router.health_targets();
    let live: HashMap<_, _> = targets
        .into_iter()
        .map(|target| (target.backend_id.clone(), target))
        .collect();
    tasks.retain(|id, (_, handle)| {
        if live.contains_key(id) {
            true
        } else {
            handle.abort();
            false
        }
    });
    for (id, target) in live {
        let fingerprint = task_fingerprint(&target);
        if let Some((current, handle)) = tasks.get(&id) {
            if *current == fingerprint && !handle.is_finished() {
                continue;
            }
            handle.abort();
        }
        let router = Arc::clone(router);
        let probes = Arc::clone(probes);
        let shutdown = shutdown.clone();
        let handle = tokio::spawn(run_backend_checks(router, target, probes, shutdown));
        tasks.insert(id, (fingerprint, handle));
    }
}

fn task_fingerprint(target: &HealthTarget) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    target.address.hash(&mut hasher);
    target.policy.enabled.hash(&mut hasher);
    target.policy.http.hash(&mut hasher);
    target.policy.path.hash(&mut hasher);
    target.policy.interval.hash(&mut hasher);
    target.runtime_token.hash(&mut hasher);
    hasher.finish()
}

async fn run_backend_checks(
    router: Arc<Router>,
    initial: HealthTarget,
    probes: Arc<Semaphore>,
    mut shutdown: watch::Receiver<bool>,
) {
    let mut interval = tokio::time::interval(initial.policy.interval);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
            }
            _ = interval.tick() => {
                let Some(target) = router.health_target(&initial.backend_id) else {
                    break;
                };
                let permit = tokio::select! {
                    changed = shutdown.changed() => {
                        if changed.is_err() || *shutdown.borrow() {
                            break;
                        }
                        continue;
                    }
                    permit = probes.acquire() => permit,
                };
                let Ok(_permit) = permit else {
                    break;
                };
                let success = probe(&target).await;
                router.record_probe(&target.backend_id, success);
            }
        }
    }
    if !*shutdown.borrow() {
        warn!(backend = %initial.backend_id, "health checker stopped");
    }
}

#[cfg(test)]
mod tests {
    use super::{apply_probe, parse_status, BackendHealthState, HealthCounters};

    #[test]
    fn parses_http_status_line() {
        assert_eq!(parse_status(b"HTTP/1.1 204 No Content\r\n"), Some(204));
        assert_eq!(parse_status(b"not-http"), None);
    }

    #[test]
    fn failure_threshold_avoids_flapping() {
        let mut counters = HealthCounters::healthy();
        apply_probe(&mut counters, false, 3, 2);
        apply_probe(&mut counters, false, 3, 2);
        assert_eq!(counters.state, BackendHealthState::Healthy);
        apply_probe(&mut counters, false, 3, 2);
        assert_eq!(counters.state, BackendHealthState::Unhealthy);
    }

    #[test]
    fn recovery_threshold_requires_consecutive_successes() {
        let mut counters = HealthCounters {
            state: BackendHealthState::Unhealthy,
            consecutive_success: 0,
            consecutive_failure: 3,
        };
        apply_probe(&mut counters, true, 3, 2);
        assert_eq!(counters.state, BackendHealthState::Recovering);
        assert!(!counters.state.eligible());
        apply_probe(&mut counters, true, 3, 2);
        assert_eq!(counters.state, BackendHealthState::Healthy);
        assert!(counters.state.eligible());
    }

    #[test]
    fn recovering_backend_returns_to_unhealthy_on_failure() {
        let mut counters = HealthCounters::starting();
        apply_probe(&mut counters, true, 3, 2);
        assert_eq!(counters.state, BackendHealthState::Recovering);
        apply_probe(&mut counters, false, 3, 2);
        assert_eq!(counters.state, BackendHealthState::Unhealthy);
    }
}
