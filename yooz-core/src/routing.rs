//! Immutable routing snapshots and deterministic route matching.

use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::Duration;

use http::Method;

use crate::config::{AppConfig, BackendConfig, RouteConfig};
use crate::error::ConfigError;
use crate::health::{
    apply_probe, BackendHealthPolicy, BackendHealthState, HealthCounters, HealthTarget,
};

/// Shared router that can atomically replace a validated snapshot.
#[derive(Debug)]
pub struct Router {
    snapshot: RwLock<Arc<RoutingSnapshot>>,
    health: RwLock<HashMap<String, Arc<BackendHealthRecord>>>,
    generation: AtomicU64,
    war_health: BackendHealthPolicy,
    health_defaults: crate::config::CoreHealthConfig,
}

#[derive(Debug)]
struct BackendHealthRecord {
    eligible: AtomicBool,
    checks_enabled: bool,
    inner: Mutex<HealthInner>,
}

#[derive(Debug)]
struct HealthInner {
    counters: HealthCounters,
    policy: BackendHealthPolicy,
}

/// Immutable compiled routes and backends.
#[derive(Debug, Clone)]
pub struct RoutingSnapshot {
    routes: Vec<CompiledRoute>,
    backends: HashMap<String, CompiledBackend>,
}

/// Successful route match used by the reverse proxy.
#[derive(Clone, PartialEq, Eq)]
pub struct RouteMatch {
    /// Matched route identifier.
    pub route_id: String,
    /// Target backend identifier.
    pub backend_id: String,
    /// Backend socket address.
    pub backend_address: std::net::SocketAddr,
    /// Path forwarded to the backend.
    pub upstream_path: String,
    /// Optional per-route timeout override.
    pub timeout: Option<Duration>,
    /// Optional per-route body limit override.
    pub max_request_body_bytes: Option<u64>,
    /// Runtime token injected on WAR loopback hops. Never logged.
    pub runtime_token: Option<String>,
}

impl std::fmt::Debug for RouteMatch {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("RouteMatch")
            .field("route_id", &self.route_id)
            .field("backend_id", &self.backend_id)
            .field("backend_address", &self.backend_address)
            .field("upstream_path", &self.upstream_path)
            .field("timeout", &self.timeout)
            .field("max_request_body_bytes", &self.max_request_body_bytes)
            .field(
                "runtime_token",
                &self.runtime_token.as_ref().map(|_| "<redacted>"),
            )
            .finish()
    }
}

#[derive(Debug, Clone)]
struct CompiledRoute {
    id: String,
    host: HostMatch,
    path: PathMatch,
    methods: HashSet<Method>,
    backend_id: String,
    strip_prefix: bool,
    priority: i32,
    timeout: Option<Duration>,
    max_request_body_bytes: Option<u64>,
}

#[derive(Debug, Clone)]
struct CompiledBackend {
    address: std::net::SocketAddr,
    runtime_token: Option<String>,
    health: BackendHealthPolicy,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum HostMatch {
    Any,
    Exact(String),
    Suffix(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PathMatch {
    Exact(String),
    Prefix(String),
}

impl Router {
    /// Build a router from a validated configuration.
    pub fn from_config(config: &AppConfig) -> Result<Self, ConfigError> {
        let snapshot = RoutingSnapshot::compile(config)?;
        let health = snapshot
            .backends
            .iter()
            .map(|(id, backend)| {
                (
                    id.clone(),
                    Arc::new(BackendHealthRecord::new(&backend.health)),
                )
            })
            .collect();
        Ok(Self {
            snapshot: RwLock::new(Arc::new(snapshot)),
            health: RwLock::new(health),
            generation: AtomicU64::new(1),
            war_health: BackendHealthPolicy::from_war(&config.health),
            health_defaults: config.health.clone(),
        })
    }

    /// Return the current immutable snapshot.
    pub fn snapshot(&self) -> Arc<RoutingSnapshot> {
        self.snapshot
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    /// Replace the active snapshot if the new configuration is valid.
    ///
    /// Dynamically published WAR and JAR routes are preserved across reload.
    pub fn try_reload(&self, config: &AppConfig) -> Result<(), ConfigError> {
        config.validate()?;
        let mut snapshot = RoutingSnapshot::compile(config)?;
        let previous = self.snapshot();
        snapshot.preserve_dynamic_routes(&previous)?;
        {
            let mut health = self
                .health
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            health.retain(|id, _| snapshot.backends.contains_key(id));
            for (id, backend) in &snapshot.backends {
                match health.get(id) {
                    Some(record) if record.checks_enabled == backend.health.enabled => {
                        record.replace_policy(backend.health.clone());
                    }
                    _ => {
                        health.insert(
                            id.clone(),
                            Arc::new(BackendHealthRecord::new(&backend.health)),
                        );
                    }
                }
            }
        }
        let mut current = self
            .snapshot
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = Arc::new(snapshot);
        self.generation.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Match a request against the current snapshot.
    pub fn match_request(
        &self,
        host: Option<&str>,
        path: &str,
        method: &Method,
    ) -> Option<RouteMatch> {
        self.snapshot().match_request(host, path, method)
    }

    /// Return whether the backend may receive new requests.
    pub fn is_healthy(&self, backend_id: &str) -> bool {
        self.health
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(backend_id)
            .map(|record| record.eligible.load(Ordering::Relaxed))
            .unwrap_or(false)
    }

    /// Return the current health state for a backend.
    pub fn health_state(&self, backend_id: &str) -> BackendHealthState {
        self.health
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(backend_id)
            .map(|record| record.state())
            .unwrap_or(BackendHealthState::Unknown)
    }

    /// Record one active health-probe result.
    pub fn record_probe(&self, backend_id: &str, success: bool) {
        if let Some(record) = self
            .health
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(backend_id)
        {
            record.record_probe(success);
        }
    }

    /// Snapshot generation used by the health checker to detect membership changes.
    pub fn health_generation(&self) -> u64 {
        self.generation.load(Ordering::Relaxed)
    }

    /// Backends that currently have active health checks enabled.
    pub fn health_targets(&self) -> Vec<HealthTarget> {
        let snapshot = self.snapshot();
        let health = self
            .health
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        snapshot
            .backends
            .iter()
            .filter_map(|(id, backend)| {
                let record = health.get(id)?;
                if !record.checks_enabled {
                    return None;
                }
                Some(HealthTarget {
                    backend_id: id.clone(),
                    address: backend.address,
                    runtime_token: backend.runtime_token.clone(),
                    policy: record.policy(),
                })
            })
            .collect()
    }

    /// Return one health-check target if the backend still exists and is checked.
    pub fn health_target(&self, backend_id: &str) -> Option<HealthTarget> {
        let snapshot = self.snapshot();
        let backend = snapshot.backends.get(backend_id)?;
        let health = self
            .health
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let record = health.get(backend_id)?;
        if !record.checks_enabled {
            return None;
        }
        Some(HealthTarget {
            backend_id: backend_id.to_owned(),
            address: backend.address,
            runtime_token: backend.runtime_token.clone(),
            policy: record.policy(),
        })
    }

    /// Publish or replace a loopback WAR runtime route.
    pub fn upsert_war_runtime(
        &self,
        application_id: &str,
        address: std::net::SocketAddr,
        context_path: &str,
        token: String,
    ) -> Result<(), ConfigError> {
        if !address.ip().is_loopback() {
            return Err(ConfigError::Validation(
                "WAR runtime address must be loopback".to_owned(),
            ));
        }
        let backend_id = format!("war-{application_id}");
        let route_id = format!("war-{application_id}");
        let prefix = normalize_war_prefix(context_path);
        let mut snapshot = self.snapshot().as_ref().clone();
        snapshot.backends.insert(
            backend_id.clone(),
            CompiledBackend {
                address,
                runtime_token: Some(token),
                health: self.war_health.clone(),
            },
        );
        snapshot.routes.retain(|route| route.id != route_id);
        snapshot.routes.push(CompiledRoute {
            id: route_id,
            host: HostMatch::Any,
            path: PathMatch::Prefix(prefix),
            methods: HashSet::new(),
            backend_id: backend_id.clone(),
            strip_prefix: false,
            priority: 10,
            timeout: None,
            max_request_body_bytes: None,
        });
        reject_ambiguous_routes(&snapshot.routes)?;
        {
            let mut health = self
                .health
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            health.insert(
                backend_id,
                Arc::new(BackendHealthRecord::published_war(&self.war_health)),
            );
        }
        let mut current = self
            .snapshot
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = Arc::new(snapshot);
        self.generation.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Remove a WAR runtime route after stop or undeploy.
    pub fn remove_war_runtime(&self, application_id: &str) {
        self.remove_dynamic_runtime(&format!("war-{application_id}"));
    }

    /// Publish a ready JAR backend. The address must already accept connections.
    pub fn upsert_jar_runtime(
        &self,
        application_id: &str,
        address: std::net::SocketAddr,
        context_path: &str,
        health: &crate::config::HealthCheckConfig,
    ) -> Result<(), ConfigError> {
        let backend_id = format!("jar-{application_id}");
        let route_id = format!("jar-{application_id}");
        let prefix = normalize_war_prefix(context_path);
        let policy = BackendHealthPolicy::from_jar(&self.health_defaults, health);
        let mut snapshot = self.snapshot().as_ref().clone();
        snapshot.backends.insert(
            backend_id.clone(),
            CompiledBackend {
                address,
                runtime_token: None,
                health: policy.clone(),
            },
        );
        snapshot.routes.retain(|route| route.id != route_id);
        snapshot.routes.push(CompiledRoute {
            id: route_id,
            host: HostMatch::Any,
            path: PathMatch::Prefix(prefix),
            methods: HashSet::new(),
            backend_id: backend_id.clone(),
            strip_prefix: false,
            priority: 0,
            timeout: None,
            max_request_body_bytes: None,
        });
        reject_ambiguous_routes(&snapshot.routes)?;
        {
            let mut health_map = self
                .health
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            health_map.insert(
                backend_id,
                Arc::new(BackendHealthRecord::published_war(&policy)),
            );
        }
        let mut current = self
            .snapshot
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = Arc::new(snapshot);
        self.generation.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    /// Remove a published JAR route after stop, crash, or undeploy.
    pub fn remove_jar_runtime(&self, application_id: &str) {
        self.remove_dynamic_runtime(&format!("jar-{application_id}"));
    }

    fn remove_dynamic_runtime(&self, route_id: &str) {
        let mut snapshot = self.snapshot().as_ref().clone();
        snapshot.backends.remove(route_id);
        snapshot.routes.retain(|route| route.id != route_id);
        {
            let mut health = self
                .health
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            health.remove(route_id);
        }
        let mut current = self
            .snapshot
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        *current = Arc::new(snapshot);
        self.generation.fetch_add(1, Ordering::Relaxed);
    }
}

impl BackendHealthRecord {
    fn new(policy: &BackendHealthPolicy) -> Self {
        let counters = if policy.enabled {
            HealthCounters::starting()
        } else {
            HealthCounters::healthy()
        };
        Self {
            eligible: AtomicBool::new(counters.state.eligible()),
            checks_enabled: policy.enabled,
            inner: Mutex::new(HealthInner {
                counters,
                policy: policy.clone(),
            }),
        }
    }

    fn published_war(policy: &BackendHealthPolicy) -> Self {
        Self {
            eligible: AtomicBool::new(true),
            checks_enabled: policy.enabled,
            inner: Mutex::new(HealthInner {
                counters: HealthCounters::healthy(),
                policy: policy.clone(),
            }),
        }
    }

    fn replace_policy(&self, policy: BackendHealthPolicy) {
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        inner.policy = policy;
    }

    fn policy(&self) -> BackendHealthPolicy {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .policy
            .clone()
    }

    fn state(&self) -> BackendHealthState {
        self.inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .counters
            .state
    }

    fn record_probe(&self, success: bool) {
        if !self.checks_enabled {
            return;
        }
        let mut inner = self
            .inner
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let unhealthy_threshold = inner.policy.unhealthy_threshold;
        let healthy_threshold = inner.policy.healthy_threshold;
        apply_probe(
            &mut inner.counters,
            success,
            unhealthy_threshold,
            healthy_threshold,
        );
        self.eligible
            .store(inner.counters.state.eligible(), Ordering::Relaxed);
    }
}

impl RoutingSnapshot {
    fn compile(config: &AppConfig) -> Result<Self, ConfigError> {
        let mut backends = HashMap::new();
        for backend in &config.backends {
            backends.insert(backend.id.clone(), compile_backend(backend, config)?);
        }

        let mut routes = Vec::new();
        let mut seen_ids = HashSet::new();
        for route in &config.routes {
            if !seen_ids.insert(route.id.clone()) {
                return Err(ConfigError::Validation(format!(
                    "duplicate route id '{}'",
                    route.id
                )));
            }
            if !backends.contains_key(&route.backend) {
                return Err(ConfigError::Validation(format!(
                    "route '{}' references unknown backend '{}'",
                    route.id, route.backend
                )));
            }
            routes.push(compile_route(route)?);
        }
        reject_ambiguous_routes(&routes)?;
        Ok(Self { routes, backends })
    }

    fn preserve_dynamic_routes(&mut self, previous: &RoutingSnapshot) -> Result<(), ConfigError> {
        for (id, backend) in &previous.backends {
            if is_dynamic_route_id(id) {
                self.backends.insert(id.clone(), backend.clone());
            }
        }
        for route in &previous.routes {
            if is_dynamic_route_id(&route.id) {
                self.routes.retain(|existing| existing.id != route.id);
                self.routes.push(route.clone());
            }
        }
        reject_ambiguous_routes(&self.routes)
    }

    /// Match a request using this snapshot.
    pub fn match_request(
        &self,
        host: Option<&str>,
        path: &str,
        method: &Method,
    ) -> Option<RouteMatch> {
        let host = host.map(normalize_host);
        let mut best: Option<(&CompiledRoute, MatchRank)> = None;
        for route in &self.routes {
            let Some(rank) = route.rank(host.as_deref(), path, method) else {
                continue;
            };
            match best {
                Some((_, best_rank)) if rank <= best_rank => {}
                _ => best = Some((route, rank)),
            }
        }
        best.and_then(|(route, _)| {
            let backend = self.backends.get(&route.backend_id)?;
            Some(RouteMatch {
                route_id: route.id.clone(),
                backend_id: route.backend_id.clone(),
                backend_address: backend.address,
                upstream_path: route.upstream_path(path),
                timeout: route.timeout,
                max_request_body_bytes: route.max_request_body_bytes,
                runtime_token: backend.runtime_token.clone(),
            })
        })
    }
}

impl CompiledRoute {
    fn rank(&self, host: Option<&str>, path: &str, method: &Method) -> Option<MatchRank> {
        if !self.methods.is_empty() && !self.methods.contains(method) {
            return None;
        }
        let host_score = self.host.score(host)?;
        let path_score = self.path.score(path)?;
        Some(MatchRank {
            priority: self.priority,
            host_score,
            path_exact: matches!(self.path, PathMatch::Exact(_)),
            path_len: path_score,
            method_specific: !self.methods.is_empty(),
        })
    }

    fn upstream_path(&self, path: &str) -> String {
        match (&self.path, self.strip_prefix) {
            (PathMatch::Prefix(prefix), true) => {
                let stripped = path.strip_prefix(prefix).unwrap_or(path);
                if stripped.is_empty() {
                    "/".to_owned()
                } else if stripped.starts_with('/') {
                    stripped.to_owned()
                } else {
                    format!("/{stripped}")
                }
            }
            _ => path.to_owned(),
        }
    }
}

impl HostMatch {
    fn score(&self, host: Option<&str>) -> Option<u8> {
        match self {
            Self::Any => Some(0),
            Self::Exact(expected) => host.filter(|value| *value == expected).map(|_| 2),
            Self::Suffix(suffix) => host
                .filter(|value| *value != suffix && value.ends_with(&format!(".{suffix}")))
                .map(|_| 1),
        }
    }
}

impl PathMatch {
    fn score(&self, path: &str) -> Option<usize> {
        match self {
            Self::Exact(expected) if path == expected => Some(expected.len() + 1_000_000),
            Self::Prefix(prefix) if path_matches_prefix(path, prefix) => Some(prefix.len()),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct MatchRank {
    priority: i32,
    host_score: u8,
    path_exact: bool,
    path_len: usize,
    method_specific: bool,
}

fn compile_backend(
    backend: &BackendConfig,
    config: &AppConfig,
) -> Result<CompiledBackend, ConfigError> {
    let address = backend
        .address
        .parse::<std::net::SocketAddr>()
        .map_err(|_| {
            ConfigError::Validation(format!(
                "backend '{}' address must be an IP socket address, got '{}'",
                backend.id, backend.address
            ))
        })?;
    if address.port() == 0 {
        return Err(ConfigError::Validation(format!(
            "backend '{}' address must use a non-zero port",
            backend.id
        )));
    }
    if crate::probe::is_blocked_probe_ip(address.ip()) {
        return Err(ConfigError::Validation(format!(
            "backend '{}' address {} is a blocked metadata or link-local address",
            backend.id, backend.address
        )));
    }
    if !config.proxy.backend_allowed(address.ip()) {
        return Err(ConfigError::Validation(format!(
            "backend '{}' address {} is not in proxy.allowed_backend_cidrs",
            backend.id, backend.address
        )));
    }
    let health = backend
        .health
        .as_ref()
        .map(BackendHealthPolicy::from_backend)
        .unwrap_or_else(BackendHealthPolicy::disabled);
    Ok(CompiledBackend {
        address,
        runtime_token: None,
        health,
    })
}

fn compile_route(route: &RouteConfig) -> Result<CompiledRoute, ConfigError> {
    if route.id.trim().is_empty() {
        return Err(ConfigError::Validation(
            "route.id must not be empty".to_owned(),
        ));
    }
    if route.path_exact.is_some() && route.path_prefix.is_some() {
        return Err(ConfigError::Validation(format!(
            "route '{}' cannot set both path_exact and path_prefix",
            route.id
        )));
    }
    let path = if let Some(exact) = &route.path_exact {
        PathMatch::Exact(normalize_path(exact)?)
    } else {
        PathMatch::Prefix(normalize_path(route.path_prefix.as_deref().unwrap_or("/"))?)
    };
    let host = match route
        .host
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        None | Some("*") => HostMatch::Any,
        Some(value) if value.starts_with("*.") => HostMatch::Suffix(normalize_host(&value[2..])),
        Some(value) => HostMatch::Exact(normalize_host(value)),
    };
    let mut methods = HashSet::new();
    for method in &route.methods {
        methods.insert(method.parse::<Method>().map_err(|_| {
            ConfigError::Validation(format!(
                "route '{}' has invalid method '{}'",
                route.id, method
            ))
        })?);
    }
    if let Some(timeout) = route.timeout_seconds {
        if timeout == 0 || timeout > 300 {
            return Err(ConfigError::Validation(format!(
                "route '{}' timeout_seconds must be between 1 and 300",
                route.id
            )));
        }
    }
    if let Some(limit) = route.max_request_body_bytes {
        if limit == 0 || limit > 64 * 1024 * 1024 {
            return Err(ConfigError::Validation(format!(
                "route '{}' max_request_body_bytes must be between 1 and {}",
                route.id,
                64 * 1024 * 1024
            )));
        }
    }
    Ok(CompiledRoute {
        id: route.id.clone(),
        host,
        path,
        methods,
        backend_id: route.backend.clone(),
        strip_prefix: route.strip_prefix,
        priority: route.priority,
        timeout: route.timeout_seconds.map(Duration::from_secs),
        max_request_body_bytes: route.max_request_body_bytes,
    })
}

fn reject_ambiguous_routes(routes: &[CompiledRoute]) -> Result<(), ConfigError> {
    for (index, left) in routes.iter().enumerate() {
        for right in routes.iter().skip(index + 1) {
            if left.priority == right.priority
                && left.host == right.host
                && left.path == right.path
                && methods_overlap(&left.methods, &right.methods)
            {
                return Err(ConfigError::Validation(format!(
                    "routes '{}' and '{}' conflict; set a unique priority or a more specific match",
                    left.id, right.id
                )));
            }
        }
    }
    Ok(())
}

fn methods_overlap(left: &HashSet<Method>, right: &HashSet<Method>) -> bool {
    left.is_empty() || right.is_empty() || left.iter().any(|method| right.contains(method))
}

fn is_war_route_id(id: &str) -> bool {
    id.starts_with("war-")
}

fn is_dynamic_route_id(id: &str) -> bool {
    is_war_route_id(id) || id.starts_with("jar-")
}

fn normalize_war_prefix(context_path: &str) -> String {
    if context_path.is_empty() {
        "/".to_owned()
    } else {
        context_path.to_owned()
    }
}

fn path_matches_prefix(path: &str, prefix: &str) -> bool {
    if prefix == "/" {
        return path.starts_with('/');
    }
    path == prefix || path.starts_with(&format!("{prefix}/"))
}

fn normalize_path(path: &str) -> Result<String, ConfigError> {
    if !path.starts_with('/') {
        return Err(ConfigError::Validation(format!(
            "route path must start with '/', got '{path}'"
        )));
    }
    Ok(path.to_owned())
}

/// Normalize a Host header by stripping the port and lowercasing.
pub fn normalize_host(host: &str) -> String {
    let host = host.trim().trim_end_matches('.');
    let without_port = if let Some(stripped) = host.strip_prefix('[') {
        stripped.split(']').next().unwrap_or(host).to_owned()
    } else {
        host.split(':').next().unwrap_or(host).to_owned()
    };
    without_port.to_ascii_lowercase()
}

/// Return whether `ip` is inside `cidr`.
pub fn cidr_contains(cidr: &str, ip: IpAddr) -> Result<bool, ConfigError> {
    let (network, prefix) = parse_cidr(cidr)?;
    Ok(match (network, ip) {
        (IpAddr::V4(network), IpAddr::V4(ip)) => {
            let mask = prefix_mask_v4(prefix)?;
            u32::from(network) & mask == u32::from(ip) & mask
        }
        (IpAddr::V6(network), IpAddr::V6(ip)) => {
            let mask = prefix_mask_v6(prefix)?;
            u128::from(network) & mask == u128::from(ip) & mask
        }
        _ => false,
    })
}

fn parse_cidr(cidr: &str) -> Result<(IpAddr, u8), ConfigError> {
    let (addr, prefix) = match cidr.split_once('/') {
        Some((addr, prefix)) => {
            let prefix = prefix
                .parse::<u8>()
                .map_err(|_| ConfigError::Validation(format!("invalid CIDR prefix in '{cidr}'")))?;
            (addr, prefix)
        }
        None => (cidr, if cidr.contains(':') { 128 } else { 32 }),
    };
    let ip = addr
        .parse::<IpAddr>()
        .map_err(|_| ConfigError::Validation(format!("invalid CIDR address in '{cidr}'")))?;
    match ip {
        IpAddr::V4(_) if prefix > 32 => Err(ConfigError::Validation(format!(
            "IPv4 CIDR prefix must be <= 32 in '{cidr}'"
        ))),
        IpAddr::V6(_) if prefix > 128 => Err(ConfigError::Validation(format!(
            "IPv6 CIDR prefix must be <= 128 in '{cidr}'"
        ))),
        _ => Ok((ip, prefix)),
    }
}

fn prefix_mask_v4(prefix: u8) -> Result<u32, ConfigError> {
    if prefix == 0 {
        Ok(0)
    } else if prefix <= 32 {
        Ok(u32::MAX << (32 - prefix))
    } else {
        Err(ConfigError::Validation(
            "IPv4 CIDR prefix must be <= 32".to_owned(),
        ))
    }
}

fn prefix_mask_v6(prefix: u8) -> Result<u128, ConfigError> {
    if prefix == 0 {
        Ok(0)
    } else if prefix <= 128 {
        Ok(u128::MAX << (128 - prefix))
    } else {
        Err(ConfigError::Validation(
            "IPv6 CIDR prefix must be <= 128".to_owned(),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{normalize_host, Router};
    use crate::config::AppConfig;
    use http::Method;

    fn sample_config() -> AppConfig {
        AppConfig::parse(
            r#"
            [[backends]]
            id = "app"
            address = "127.0.0.1:18081"

            [[backends]]
            id = "other"
            address = "127.0.0.1:18082"

            [[routes]]
            id = "exact"
            path_exact = "/exact"
            backend = "app"

            [[routes]]
            id = "api"
            path_prefix = "/api"
            backend = "other"
            strip_prefix = true

            [[routes]]
            id = "api-v1"
            path_prefix = "/api/v1"
            backend = "app"
            "#,
        )
        .expect("sample routing config")
    }

    #[test]
    fn prefers_exact_and_longer_prefix() {
        let router = Router::from_config(&sample_config()).expect("router");
        let exact = router
            .match_request(Some("example.local"), "/exact", &Method::GET)
            .expect("exact");
        assert_eq!(exact.route_id, "exact");

        let versioned = router
            .match_request(Some("example.local"), "/api/v1/users", &Method::GET)
            .expect("v1");
        assert_eq!(versioned.route_id, "api-v1");

        let api = router
            .match_request(Some("example.local"), "/api/users", &Method::GET)
            .expect("api");
        assert_eq!(api.route_id, "api");
        assert_eq!(api.upstream_path, "/users");
    }

    #[test]
    fn rejects_conflicting_routes() {
        let error = AppConfig::parse(
            r#"
            [[backends]]
            id = "app"
            address = "127.0.0.1:18081"

            [[routes]]
            id = "one"
            path_prefix = "/api"
            backend = "app"

            [[routes]]
            id = "two"
            path_prefix = "/api"
            backend = "app"
            "#,
        )
        .expect_err("conflict");
        assert!(error.to_string().contains("conflict"));
    }

    #[test]
    fn invalid_reload_keeps_previous_snapshot() {
        let router = Router::from_config(&sample_config()).expect("router");
        let mut invalid = sample_config();
        invalid.routes[0].backend = "missing".to_owned();
        let error = router.try_reload(&invalid).expect_err("invalid reload");
        assert!(error.to_string().contains("unknown backend"));
        let matched = router
            .match_request(None, "/exact", &Method::GET)
            .expect("old snapshot");
        assert_eq!(matched.route_id, "exact");
    }

    #[test]
    fn rejects_backend_outside_allowed_cidrs() {
        let error = AppConfig::parse(
            r#"
            [[backends]]
            id = "metadata"
            address = "169.254.169.254:80"
            "#,
        )
        .expect_err("ssrf");
        assert!(error.to_string().contains("blocked"));
    }

    #[test]
    fn prefers_exact_host_over_wildcard() {
        let config = AppConfig::parse(
            r#"
            [[backends]]
            id = "wild"
            address = "127.0.0.1:18081"

            [[backends]]
            id = "exact"
            address = "127.0.0.1:18082"

            [[routes]]
            id = "wildcard"
            host = "*.example.local"
            path_prefix = "/"
            backend = "wild"

            [[routes]]
            id = "exact-host"
            host = "api.example.local"
            path_prefix = "/"
            backend = "exact"
            "#,
        )
        .expect("host routes");
        let router = Router::from_config(&config).expect("router");
        let matched = router
            .match_request(Some("api.example.local"), "/users", &Method::GET)
            .expect("match");
        assert_eq!(matched.route_id, "exact-host");
        let wildcard = router
            .match_request(Some("www.example.local"), "/users", &Method::GET)
            .expect("wildcard");
        assert_eq!(wildcard.route_id, "wildcard");
    }

    #[test]
    fn strips_port_from_host() {
        assert_eq!(normalize_host("Example.Local:8080"), "example.local");
    }

    #[test]
    fn reload_preserves_dynamic_war_routes() {
        let router = Router::from_config(&sample_config()).expect("router");
        router
            .upsert_war_runtime(
                "hello",
                "127.0.0.1:19001".parse().expect("addr"),
                "/warapp",
                "token-one".to_owned(),
            )
            .expect("publish war");
        router.try_reload(&sample_config()).expect("reload");
        let matched = router
            .match_request(None, "/warapp/hello", &Method::GET)
            .expect("war route");
        assert_eq!(matched.route_id, "war-hello");
        assert_eq!(matched.backend_address.port(), 19001);
        assert_eq!(matched.runtime_token.as_deref(), Some("token-one"));
        let debug = format!("{matched:?}");
        assert!(debug.contains("<redacted>"), "{debug}");
        assert!(!debug.contains("token-one"), "{debug}");
        let exact = router
            .match_request(Some("example.local"), "/exact", &Method::GET)
            .expect("static route");
        assert_eq!(exact.route_id, "exact");
    }

    #[test]
    fn rejects_duplicate_war_context_paths() {
        let router = Router::from_config(&AppConfig::parse("").expect("defaults")).expect("router");
        router
            .upsert_war_runtime(
                "one",
                "127.0.0.1:19011".parse().expect("addr"),
                "/apps",
                "token-a".to_owned(),
            )
            .expect("first war");
        let error = router
            .upsert_war_runtime(
                "two",
                "127.0.0.1:19012".parse().expect("addr"),
                "/apps",
                "token-b".to_owned(),
            )
            .expect_err("duplicate context");
        assert!(error.to_string().contains("conflict"));
        let matched = router
            .match_request(None, "/apps/id", &Method::GET)
            .expect("first remains");
        assert_eq!(matched.route_id, "war-one");
    }

    #[test]
    fn keeps_war_routes_isolated_by_context() {
        let router = Router::from_config(&AppConfig::parse("").expect("defaults")).expect("router");
        router
            .upsert_war_runtime(
                "iso-a",
                "127.0.0.1:19021".parse().expect("addr"),
                "/a",
                "token-a".to_owned(),
            )
            .expect("a");
        router
            .upsert_war_runtime(
                "iso-b",
                "127.0.0.1:19022".parse().expect("addr"),
                "/b",
                "token-b".to_owned(),
            )
            .expect("b");
        let a = router
            .match_request(None, "/a/id", &Method::GET)
            .expect("a");
        let b = router
            .match_request(None, "/b/id", &Method::GET)
            .expect("b");
        assert_eq!(a.route_id, "war-iso-a");
        assert_eq!(b.route_id, "war-iso-b");
        assert!(router.match_request(None, "/id", &Method::GET).is_none());
    }

    #[test]
    fn disabled_health_checks_start_eligible() {
        let router = Router::from_config(&sample_config()).expect("router");
        assert!(router.is_healthy("app"));
        assert_eq!(
            router.health_state("app"),
            crate::health::BackendHealthState::Healthy
        );
    }

    #[test]
    fn enabled_health_checks_start_ineligible_until_recovery() {
        let config = AppConfig::parse(
            r#"
            [[backends]]
            id = "app"
            address = "127.0.0.1:18081"

            [backends.health]
            enabled = true
            type = "tcp"
            healthy_threshold = 2
            unhealthy_threshold = 2

            [[routes]]
            id = "app"
            path_prefix = "/"
            backend = "app"
            "#,
        )
        .expect("health config");
        let router = Router::from_config(&config).expect("router");
        assert!(!router.is_healthy("app"));
        assert_eq!(
            router.health_state("app"),
            crate::health::BackendHealthState::Starting
        );
        router.record_probe("app", true);
        assert!(!router.is_healthy("app"));
        assert_eq!(
            router.health_state("app"),
            crate::health::BackendHealthState::Recovering
        );
        router.record_probe("app", true);
        assert!(router.is_healthy("app"));
        router.record_probe("app", false);
        assert!(router.is_healthy("app"));
        router.record_probe("app", false);
        assert!(!router.is_healthy("app"));
        router.try_reload(&config).expect("reload");
        assert!(!router.is_healthy("app"));
        assert_eq!(
            router.health_state("app"),
            crate::health::BackendHealthState::Unhealthy
        );
    }

    #[test]
    fn publishes_and_removes_jar_routes() {
        let router = Router::from_config(&AppConfig::parse("").expect("defaults")).expect("router");
        let health = crate::config::HealthCheckConfig::default();
        router
            .upsert_jar_runtime(
                "sample",
                "127.0.0.1:19031".parse().expect("addr"),
                "/",
                &health,
            )
            .expect("publish jar");
        let matched = router
            .match_request(None, "/hello", &Method::GET)
            .expect("jar route");
        assert_eq!(matched.route_id, "jar-sample");
        assert_eq!(matched.backend_address.port(), 19031);
        assert!(matched.runtime_token.is_none());
        router.remove_jar_runtime("sample");
        assert!(router.match_request(None, "/hello", &Method::GET).is_none());
    }

    #[test]
    fn reload_preserves_dynamic_jar_routes() {
        let router = Router::from_config(&sample_config()).expect("router");
        let health = crate::config::HealthCheckConfig::default();
        router
            .upsert_jar_runtime(
                "hello",
                "127.0.0.1:19032".parse().expect("addr"),
                "/",
                &health,
            )
            .expect("publish jar");
        router.try_reload(&sample_config()).expect("reload");
        let matched = router
            .match_request(None, "/hello", &Method::GET)
            .expect("jar route");
        assert_eq!(matched.route_id, "jar-hello");
        assert_eq!(matched.backend_address.port(), 19032);
        let exact = router
            .match_request(Some("example.local"), "/exact", &Method::GET)
            .expect("static route");
        assert_eq!(exact.route_id, "exact");
        let api = router
            .match_request(None, "/api/users", &Method::GET)
            .expect("static prefix");
        assert_eq!(api.route_id, "api");
    }

    #[test]
    fn rejects_duplicate_jar_context_paths() {
        let router = Router::from_config(&AppConfig::parse("").expect("defaults")).expect("router");
        let health = crate::config::HealthCheckConfig::default();
        router
            .upsert_jar_runtime(
                "one",
                "127.0.0.1:19041".parse().expect("addr"),
                "/apps",
                &health,
            )
            .expect("first jar");
        let error = router
            .upsert_jar_runtime(
                "two",
                "127.0.0.1:19042".parse().expect("addr"),
                "/apps",
                &health,
            )
            .expect_err("duplicate context");
        assert!(error.to_string().contains("conflict"));
        let matched = router
            .match_request(None, "/apps/id", &Method::GET)
            .expect("first remains");
        assert_eq!(matched.route_id, "jar-one");
    }
}
