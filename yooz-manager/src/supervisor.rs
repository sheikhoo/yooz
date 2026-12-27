//! Application lifecycle supervision, health tracking, and bounded restarts.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use tokio::process::Child;
use tokio::sync::{watch, Mutex};
use tokio::task::JoinHandle;
use tokio::time::sleep;
use tracing::{info, warn};
use yooz_core::{ApplicationConfig, ExtractLimits, IsolationConfig, JavaConfig, Router};
use yooz_isolate::AppliedIsolation;

use crate::error::ManagerError;
use crate::health::{probe_with_access, ProbeAccess, ProbeResult};
use crate::java::{detect_java, JavaRuntime};
use crate::logs::LogBuffer;
use crate::process::{spawn_jar, stop_process, RunningProcess};
use crate::war::{cleanup_extract_dir, spawn_war, WarRuntime};

/// Observable application lifecycle state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplicationState {
    /// Configured but not running.
    Stopped,
    /// Process launched; waiting for health.
    Starting,
    /// Process is running and healthy.
    Running,
    /// Process is running but health checks failed.
    Unhealthy,
    /// Stop requested.
    Stopping,
    /// Start or restart policy failed.
    Failed,
}

impl ApplicationState {
    /// Stable state name used in errors and logs.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Stopped => "stopped",
            Self::Starting => "starting",
            Self::Running => "running",
            Self::Unhealthy => "unhealthy",
            Self::Stopping => "stopping",
            Self::Failed => "failed",
        }
    }
}

/// Snapshot of one supervised application.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApplicationStatus {
    /// Application identifier.
    pub id: String,
    /// Current lifecycle state.
    pub state: ApplicationState,
    /// Child PID when running.
    pub pid: Option<u32>,
    /// Last recorded exit code.
    pub exit_code: Option<i32>,
    /// Unix start timestamp in seconds.
    pub started_at_unix: Option<u64>,
    /// Unix stop timestamp in seconds.
    pub stopped_at_unix: Option<u64>,
    /// Restarts attempted in the current window.
    pub restart_count: u32,
    /// Last failure reason safe for operators.
    pub failure_reason: Option<String>,
    /// Requested isolation mode.
    pub isolation_mode: String,
    /// True only when the OS applied a process or identity control.
    pub isolation_applied: bool,
    /// Operator-facing isolation summary that never claims an unapplied control.
    pub isolation_summary: String,
}

/// Healthy WAR runtime prepared for cutover while the previous JVM stays up.
pub struct PreparedWarReplacement {
    application_id: String,
    config: ApplicationConfig,
    java: JavaRuntime,
    process: RunningProcess,
    runtime: WarRuntime,
}

impl PreparedWarReplacement {
    /// Application identifier for this candidate runtime.
    pub fn application_id(&self) -> &str {
        &self.application_id
    }

    /// Candidate WAR runtime endpoint.
    pub fn runtime(&self) -> &WarRuntime {
        &self.runtime
    }
}

struct ApplicationSlot {
    config: ApplicationConfig,
    java: JavaRuntime,
    status: Arc<Mutex<ApplicationStatus>>,
    logs: Arc<Mutex<LogBuffer>>,
    war: Arc<Mutex<Option<WarRuntime>>>,
    stop: Option<watch::Sender<bool>>,
    task: Option<JoinHandle<()>>,
    handoff: Arc<AtomicBool>,
    cutover: Arc<AtomicBool>,
    adopted: Arc<Mutex<Option<(RunningProcess, WarRuntime)>>>,
}

/// Supervises configured executable JAR and WAR applications.
#[derive(Clone)]
pub struct Supervisor {
    inner: Arc<Mutex<HashMap<String, ApplicationSlot>>>,
    java: JavaConfig,
    runtime_root: Arc<Mutex<PathBuf>>,
    extract_limits: Arc<Mutex<ExtractLimits>>,
    isolation: Arc<Mutex<IsolationConfig>>,
    probe_access: Arc<Mutex<ProbeAccess>>,
    router: Arc<Mutex<Option<Arc<Router>>>>,
}

impl Supervisor {
    /// Create a supervisor and detect Java when applications are configured.
    pub async fn new(
        java: &JavaConfig,
        applications: Vec<ApplicationConfig>,
    ) -> Result<Self, ManagerError> {
        let mut slots = HashMap::new();
        for application in applications {
            slots.insert(application.id.clone(), build_slot(java, application).await?);
        }

        Ok(Self {
            inner: Arc::new(Mutex::new(slots)),
            java: java.clone(),
            runtime_root: Arc::new(Mutex::new(std::env::temp_dir().join("yooz-war-runtime"))),
            extract_limits: Arc::new(Mutex::new(
                yooz_core::StorageConfig::default().extract_limits(),
            )),
            isolation: Arc::new(Mutex::new(IsolationConfig::default())),
            probe_access: Arc::new(Mutex::new(ProbeAccess::default())),
            router: Arc::new(Mutex::new(None)),
        })
    }

    /// Attach the application router so crash restarts can republish routes.
    pub async fn attach_router(&self, router: Arc<Router>) {
        *self.router.lock().await = Some(router);
    }

    /// Set the directory used for extracted WAR runtimes.
    pub async fn set_runtime_root(&self, path: PathBuf) {
        *self.runtime_root.lock().await = path;
    }

    /// Set WAR extraction limits applied to later runtime launches.
    pub async fn set_extract_limits(&self, limits: ExtractLimits) {
        *self.extract_limits.lock().await = limits;
    }

    /// Set the child-process isolation policy used by later launches.
    pub async fn set_isolation(&self, isolation: IsolationConfig) {
        *self.isolation.lock().await = isolation;
    }

    /// Set the destination policy used by application health probes.
    pub async fn set_probe_access(&self, access: ProbeAccess) {
        *self.probe_access.lock().await = access;
    }

    /// Return the live WAR runtime endpoint, if the application is a running WAR.
    pub async fn war_runtime(&self, id: &str) -> Option<WarRuntime> {
        let war = {
            let slots = self.inner.lock().await;
            slots.get(id).map(|slot| Arc::clone(&slot.war))?
        };
        let runtime = war.lock().await.clone();
        runtime
    }

    /// Return live WAR runtime endpoints for routing.
    pub async fn war_runtimes(&self) -> Vec<(String, WarRuntime)> {
        let handles = {
            let slots = self.inner.lock().await;
            slots
                .iter()
                .map(|(id, slot)| (id.clone(), Arc::clone(&slot.war)))
                .collect::<Vec<_>>()
        };
        let mut runtimes = Vec::new();
        for (id, handle) in handles {
            if let Some(runtime) = handle.lock().await.clone() {
                runtimes.push((id, runtime));
            }
        }
        runtimes
    }

    /// Register a new application without starting it.
    pub async fn register(&self, application: ApplicationConfig) -> Result<(), ManagerError> {
        let slot = build_slot(&self.java, application.clone()).await?;
        let mut slots = self.inner.lock().await;
        if slots.contains_key(&application.id) {
            return Err(ManagerError::AlreadyRegistered(application.id));
        }
        slots.insert(application.id, slot);
        Ok(())
    }

    /// Stop and unregister an application.
    pub async fn unregister(&self, id: &str) -> Result<(), ManagerError> {
        self.stop(id).await?;
        let mut slots = self.inner.lock().await;
        slots
            .remove(id)
            .ok_or_else(|| ManagerError::UnknownApplication(id.to_owned()))?;
        Ok(())
    }

    /// Return whether an application is registered.
    pub async fn contains(&self, id: &str) -> bool {
        self.inner.lock().await.contains_key(id)
    }

    /// Replace the stored configuration of a stopped or failed application.
    pub async fn update_config(&self, application: ApplicationConfig) -> Result<(), ManagerError> {
        let runtime = {
            let home = application
                .java_home
                .as_deref()
                .or(self.java.home.as_deref());
            detect_java(home, self.java.min_version).await?
        };
        let mut slots = self.inner.lock().await;
        let slot = slots
            .get_mut(&application.id)
            .ok_or_else(|| ManagerError::UnknownApplication(application.id.clone()))?;
        let state = slot.status.lock().await.state;
        if !matches!(state, ApplicationState::Stopped | ApplicationState::Failed) {
            return Err(ManagerError::InvalidState {
                id: application.id,
                action: "update",
                state: state.as_str(),
            });
        }
        slot.config = application;
        slot.java = runtime;
        Ok(())
    }

    /// Return the stored configuration for one application.
    pub async fn application_config(&self, id: &str) -> Result<ApplicationConfig, ManagerError> {
        let slots = self.inner.lock().await;
        slots
            .get(id)
            .map(|slot| slot.config.clone())
            .ok_or_else(|| ManagerError::UnknownApplication(id.to_owned()))
    }

    /// Start every application marked `auto_start`.
    pub async fn start_auto(&self) -> Result<(), ManagerError> {
        let ids = {
            let slots = self.inner.lock().await;
            slots
                .values()
                .filter(|slot| slot.config.auto_start)
                .map(|slot| slot.config.id.clone())
                .collect::<Vec<_>>()
        };
        for id in ids {
            self.start(&id).await?;
        }
        Ok(())
    }

    /// Start one application.
    pub async fn start(&self, id: &str) -> Result<(), ManagerError> {
        let router = self.router.lock().await.clone();
        let mut slots = self.inner.lock().await;
        let slot = slots
            .get_mut(id)
            .ok_or_else(|| ManagerError::UnknownApplication(id.to_owned()))?;
        let state = slot.status.lock().await.state;
        match state {
            ApplicationState::Stopped | ApplicationState::Failed => {}
            other => {
                return Err(ManagerError::InvalidState {
                    id: id.to_owned(),
                    action: "start",
                    state: other.as_str(),
                });
            }
        }
        let runtime_root = self.runtime_root.lock().await.clone();
        let extract_limits = *self.extract_limits.lock().await;
        let isolation = self.isolation.lock().await.clone();
        let probe_access = self.probe_access.lock().await.clone();
        spawn_slot_task(
            slot,
            runtime_root,
            extract_limits,
            isolation,
            probe_access,
            router,
            false,
        )
        .await;
        Ok(())
    }

    /// Stop one application and wait until it exits.
    pub async fn stop(&self, id: &str) -> Result<(), ManagerError> {
        let task = {
            let mut slots = self.inner.lock().await;
            let slot = slots
                .get_mut(id)
                .ok_or_else(|| ManagerError::UnknownApplication(id.to_owned()))?;
            let state = slot.status.lock().await.state;
            if matches!(state, ApplicationState::Stopped | ApplicationState::Failed) {
                return Ok(());
            }
            slot.handoff.store(false, Ordering::SeqCst);
            {
                let mut status = slot.status.lock().await;
                status.state = ApplicationState::Stopping;
            }
            if let Some(stop) = &slot.stop {
                let _ = stop.send(true);
            }
            slot.task.take()
        };
        if let Some(task) = task {
            let _ = task.await;
        }
        self.unpublish_war_route(id).await;
        Ok(())
    }

    /// Restart one application.
    pub async fn restart(&self, id: &str) -> Result<(), ManagerError> {
        self.stop(id).await?;
        self.start(id).await
    }

    /// Start a candidate WAR runtime without stopping the current process.
    pub async fn prepare_war_replacement(
        &self,
        id: &str,
        new_config: ApplicationConfig,
    ) -> Result<PreparedWarReplacement, ManagerError> {
        if new_config.artifact_type != "WAR" {
            return Err(ManagerError::StartFailed {
                id: id.to_owned(),
                message: "WAR replacement requires a WAR application".to_owned(),
            });
        }
        let (java, logs, state) = {
            let slots = self.inner.lock().await;
            let slot = slots
                .get(id)
                .ok_or_else(|| ManagerError::UnknownApplication(id.to_owned()))?;
            if slot.config.artifact_type != "WAR" {
                return Err(ManagerError::StartFailed {
                    id: id.to_owned(),
                    message: "WAR replacement requires a WAR application".to_owned(),
                });
            }
            let java = slot.java.clone();
            let logs = Arc::clone(&slot.logs);
            let state = slot.status.lock().await.state;
            (java, logs, state)
        };
        if !matches!(
            state,
            ApplicationState::Running | ApplicationState::Unhealthy
        ) {
            return Err(ManagerError::InvalidState {
                id: id.to_owned(),
                action: "replace",
                state: state.as_str(),
            });
        }
        {
            let slots = self.inner.lock().await;
            let slot = slots
                .get(id)
                .ok_or_else(|| ManagerError::UnknownApplication(id.to_owned()))?;
            slot.cutover.store(true, Ordering::SeqCst);
        }
        let runtime_root = self.runtime_root.lock().await.clone();
        let extract_limits = *self.extract_limits.lock().await;
        let isolation = self.isolation.lock().await.clone();
        let spawned = spawn_war(
            &new_config,
            &java,
            &runtime_root,
            logs,
            extract_limits,
            &isolation,
        )
        .await;
        let (process, runtime) = match spawned {
            Ok(value) => value,
            Err(error) => {
                self.clear_cutover(id).await;
                return Err(error);
            }
        };
        Ok(PreparedWarReplacement {
            application_id: id.to_owned(),
            config: new_config,
            java,
            process,
            runtime,
        })
    }

    /// Stop a prepared WAR runtime and keep the current deployment serving.
    pub async fn abort_war_replacement(&self, mut replacement: PreparedWarReplacement) {
        let _ = stop_process(
            &replacement.application_id,
            &mut replacement.process.child,
            replacement.process.pid,
            Duration::from_secs(replacement.config.shutdown_timeout_seconds),
        )
        .await;
        cleanup_extract_dir(&replacement.runtime.extract_dir);
        self.clear_cutover(&replacement.application_id).await;
    }

    /// Adopt a prepared WAR runtime and drain the previous process.
    pub async fn commit_war_replacement(
        &self,
        replacement: PreparedWarReplacement,
    ) -> Result<WarRuntime, ManagerError> {
        let id = replacement.application_id.clone();
        let runtime = replacement.runtime.clone();
        let task = {
            let mut slots = self.inner.lock().await;
            let slot = slots
                .get_mut(&id)
                .ok_or_else(|| ManagerError::UnknownApplication(id.clone()))?;
            slot.config = replacement.config;
            slot.java = replacement.java;
            *slot.war.lock().await = Some(replacement.runtime.clone());
            *slot.adopted.lock().await = Some((replacement.process, replacement.runtime));
            slot.handoff.store(true, Ordering::SeqCst);
            if let Some(stop) = &slot.stop {
                let _ = stop.send(true);
            }
            slot.task.take()
        };
        if let Some(task) = task {
            let _ = task.await;
        }
        let router = self.router.lock().await.clone();
        let runtime_root = self.runtime_root.lock().await.clone();
        let extract_limits = *self.extract_limits.lock().await;
        let isolation = self.isolation.lock().await.clone();
        let probe_access = self.probe_access.lock().await.clone();
        let mut slots = self.inner.lock().await;
        let slot = slots
            .get_mut(&id)
            .ok_or(ManagerError::UnknownApplication(id))?;
        slot.handoff.store(false, Ordering::SeqCst);
        slot.cutover.store(false, Ordering::SeqCst);
        spawn_slot_task(
            slot,
            runtime_root,
            extract_limits,
            isolation,
            probe_access,
            router,
            true,
        )
        .await;
        Ok(runtime)
    }

    /// Wait until no application remains in the starting state.
    pub async fn wait_until_settled(&self, timeout: Duration) {
        let deadline = Instant::now() + timeout;
        loop {
            let starting = self
                .statuses()
                .await
                .iter()
                .any(|status| status.state == ApplicationState::Starting);
            if !starting || Instant::now() >= deadline {
                return;
            }
            sleep(Duration::from_millis(100)).await;
        }
    }

    /// Stop every running application.
    pub async fn shutdown(&self) -> Result<(), ManagerError> {
        let ids = {
            let slots = self.inner.lock().await;
            slots.keys().cloned().collect::<Vec<_>>()
        };
        for id in ids {
            self.stop(&id).await?;
        }
        Ok(())
    }

    /// Return one application status snapshot.
    pub async fn status(&self, id: &str) -> Result<ApplicationStatus, ManagerError> {
        let status = {
            let slots = self.inner.lock().await;
            slots
                .get(id)
                .map(|slot| Arc::clone(&slot.status))
                .ok_or_else(|| ManagerError::UnknownApplication(id.to_owned()))?
        };
        let snapshot = status.lock().await.clone();
        Ok(snapshot)
    }

    /// Return all application status snapshots.
    pub async fn statuses(&self) -> Vec<ApplicationStatus> {
        let handles = {
            let slots = self.inner.lock().await;
            slots
                .values()
                .map(|slot| Arc::clone(&slot.status))
                .collect::<Vec<_>>()
        };
        let mut statuses = Vec::new();
        for handle in handles {
            statuses.push(handle.lock().await.clone());
        }
        statuses
    }

    /// Return retained logs for one application.
    pub async fn logs(&self, id: &str) -> Result<Vec<String>, ManagerError> {
        let logs = {
            let slots = self.inner.lock().await;
            slots
                .get(id)
                .map(|slot| Arc::clone(&slot.logs))
                .ok_or_else(|| ManagerError::UnknownApplication(id.to_owned()))?
        };
        let snapshot = logs.lock().await.snapshot();
        Ok(snapshot)
    }

    async fn unpublish_war_route(&self, id: &str) {
        if let Some(router) = self.router.lock().await.clone() {
            router.remove_war_runtime(id);
        }
    }

    async fn clear_cutover(&self, id: &str) {
        if let Some(slot) = self.inner.lock().await.get(id) {
            slot.cutover.store(false, Ordering::SeqCst);
        }
    }
}

async fn spawn_slot_task(
    slot: &mut ApplicationSlot,
    runtime_root: PathBuf,
    extract_limits: ExtractLimits,
    isolation: IsolationConfig,
    probe_access: ProbeAccess,
    router: Option<Arc<Router>>,
    adopted: bool,
) {
    let (stop_tx, stop_rx) = watch::channel(false);
    slot.stop = Some(stop_tx);
    {
        let mut status = slot.status.lock().await;
        if adopted {
            status.state = ApplicationState::Running;
            status.failure_reason = None;
        } else {
            status.state = ApplicationState::Starting;
            status.failure_reason = None;
            status.exit_code = None;
        }
    }
    slot.task = Some(tokio::spawn(run_application(
        slot.config.clone(),
        slot.java.clone(),
        runtime_root,
        extract_limits,
        isolation,
        probe_access,
        Arc::clone(&slot.logs),
        Arc::clone(&slot.war),
        stop_rx,
        Arc::clone(&slot.status),
        Arc::clone(&slot.handoff),
        Arc::clone(&slot.cutover),
        Arc::clone(&slot.adopted),
        router,
    )));
}

/// Parse a stored JAR backend address.
pub fn parse_backend_address(value: &str) -> Option<std::net::SocketAddr> {
    value.parse().ok()
}

#[allow(clippy::too_many_arguments)]
async fn run_application(
    mut config: ApplicationConfig,
    java: JavaRuntime,
    runtime_root: PathBuf,
    extract_limits: ExtractLimits,
    isolation: IsolationConfig,
    probe_access: ProbeAccess,
    logs: Arc<Mutex<LogBuffer>>,
    war: Arc<Mutex<Option<WarRuntime>>>,
    mut stop: watch::Receiver<bool>,
    status: Arc<Mutex<ApplicationStatus>>,
    handoff: Arc<AtomicBool>,
    cutover: Arc<AtomicBool>,
    adopted: Arc<Mutex<Option<(RunningProcess, WarRuntime)>>>,
    router: Option<Arc<Router>>,
) {
    let mut restart_count = 0_u32;
    let mut window_started = Instant::now();
    loop {
        if *stop.borrow() && !handoff.load(Ordering::SeqCst) {
            set_stopped(&status, None).await;
            return;
        }

        let adopted_now = adopted.lock().await.take();
        let mut owned_runtime = None;
        let mut process = if let Some((process, runtime)) = adopted_now {
            apply_war_health(&mut config, &runtime);
            owned_runtime = Some(runtime.clone());
            *war.lock().await = Some(runtime.clone());
            publish_war_route(router.as_ref(), &config.id, &runtime);
            {
                let mut current = status.lock().await;
                current.pid = Some(process.pid);
                current.started_at_unix = Some(now_unix());
                current.exit_code = None;
                current.state = ApplicationState::Running;
            }
            record_isolation(&status, &process.isolation).await;
            process
        } else {
            {
                let mut current = status.lock().await;
                current.state = ApplicationState::Starting;
                current.pid = None;
            }
            if !handoff.load(Ordering::SeqCst) {
                *war.lock().await = None;
                unpublish_war_route(router.as_ref(), &config.id);
                unpublish_jar_route(router.as_ref(), &config.id);
            }
            let spawned = if config.artifact_type == "WAR" {
                match spawn_war(
                    &config,
                    &java,
                    &runtime_root,
                    Arc::clone(&logs),
                    extract_limits,
                    &isolation,
                )
                .await
                {
                    Ok((process, runtime)) => {
                        apply_war_health(&mut config, &runtime);
                        owned_runtime = Some(runtime.clone());
                        *war.lock().await = Some(runtime.clone());
                        {
                            let mut current = status.lock().await;
                            current.state = ApplicationState::Running;
                            current.failure_reason = None;
                        }
                        publish_war_route(router.as_ref(), &config.id, &runtime);
                        Ok(process)
                    }
                    Err(error) => Err(error),
                }
            } else {
                spawn_jar(&config, &java, Arc::clone(&logs), &isolation).await
            };
            match spawned {
                Ok(process) => process,
                Err(error) => {
                    unpublish_war_route(router.as_ref(), &config.id);
                    unpublish_jar_route(router.as_ref(), &config.id);
                    let mut current = status.lock().await;
                    current.state = ApplicationState::Failed;
                    current.failure_reason = Some(error.to_string());
                    current.stopped_at_unix = Some(now_unix());
                    return;
                }
            }
        };

        {
            let mut current = status.lock().await;
            current.pid = Some(process.pid);
            current.started_at_unix = Some(now_unix());
            current.exit_code = None;
        }
        record_isolation(&status, &process.isolation).await;

        let runtime_token = owned_runtime.as_ref().map(|runtime| runtime.token.clone());
        match monitor_process(
            &config,
            &mut process.child,
            process.pid,
            &mut stop,
            &status,
            runtime_token.as_deref(),
            router.as_ref(),
            &probe_access,
        )
        .await
        {
            MonitorOutcome::Stopped(code) => {
                if let Some(runtime) = owned_runtime.take() {
                    cleanup_extract_dir(&runtime.extract_dir);
                }
                if handoff.load(Ordering::SeqCst) {
                    return;
                }
                *war.lock().await = None;
                unpublish_war_route(router.as_ref(), &config.id);
                unpublish_jar_route(router.as_ref(), &config.id);
                set_stopped(&status, code).await;
                return;
            }
            MonitorOutcome::Exited(code) => {
                if let Some(runtime) = owned_runtime.take() {
                    cleanup_extract_dir(&runtime.extract_dir);
                }
                if cutover.load(Ordering::SeqCst) {
                    return;
                }
                *war.lock().await = None;
                unpublish_war_route(router.as_ref(), &config.id);
                unpublish_jar_route(router.as_ref(), &config.id);
                {
                    let mut current = status.lock().await;
                    current.exit_code = code;
                    current.pid = None;
                    current.stopped_at_unix = Some(now_unix());
                }
                if *stop.borrow() || !config.restart.enabled {
                    let mut current = status.lock().await;
                    current.state = if *stop.borrow() {
                        ApplicationState::Stopped
                    } else {
                        ApplicationState::Failed
                    };
                    current.failure_reason = Some(format!("process exited with code {code:?}"));
                    return;
                }
                if window_started.elapsed() > Duration::from_secs(config.restart.window_seconds) {
                    restart_count = 0;
                    window_started = Instant::now();
                }
                if restart_count >= config.restart.max_restarts {
                    let mut current = status.lock().await;
                    current.state = ApplicationState::Failed;
                    current.failure_reason =
                        Some("restart limit reached after unexpected exit".to_owned());
                    current.restart_count = restart_count;
                    warn!(application = %config.id, "restart limit reached");
                    return;
                }
                restart_count = restart_count.saturating_add(1);
                {
                    let mut current = status.lock().await;
                    current.restart_count = restart_count;
                    current.state = ApplicationState::Starting;
                }
                let backoff = backoff_delay(&config, restart_count);
                info!(
                    application = %config.id,
                    restart_count,
                    backoff_seconds = backoff.as_secs(),
                    "restarting application after unexpected exit"
                );
                tokio::select! {
                    _ = sleep(backoff) => {}
                    changed = stop.changed() => {
                        if changed.is_ok() && *stop.borrow() {
                            if !handoff.load(Ordering::SeqCst) {
                                set_stopped(&status, code).await;
                            }
                            return;
                        }
                    }
                }
            }
        }
    }
}

enum MonitorOutcome {
    Stopped(Option<i32>),
    Exited(Option<i32>),
}

#[allow(clippy::too_many_arguments)]
async fn monitor_process(
    config: &ApplicationConfig,
    child: &mut Child,
    pid: u32,
    stop: &mut watch::Receiver<bool>,
    status: &Arc<Mutex<ApplicationStatus>>,
    runtime_token: Option<&str>,
    router: Option<&Arc<Router>>,
    probe_access: &ProbeAccess,
) -> MonitorOutcome {
    if *stop.borrow() {
        let code = stop_process(
            &config.id,
            child,
            pid,
            Duration::from_secs(config.shutdown_timeout_seconds),
        )
        .await
        .ok()
        .flatten();
        return MonitorOutcome::Stopped(code);
    }

    let started = Instant::now();
    let mut consecutive_success = 0_u32;
    let mut consecutive_failure = 0_u32;
    let mut interval = tokio::time::interval(Duration::from_secs(config.health.interval_seconds));
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);

    loop {
        tokio::select! {
            changed = stop.changed() => {
                if changed.is_err() || *stop.borrow() {
                    let code = stop_process(
                        &config.id,
                        child,
                        pid,
                        Duration::from_secs(config.shutdown_timeout_seconds),
                    )
                    .await
                    .ok()
                    .flatten();
                    return MonitorOutcome::Stopped(code);
                }
            }
            wait = child.wait() => {
                let code = wait.ok().and_then(|exit| exit.code());
                return MonitorOutcome::Exited(code);
            }
            _ = interval.tick() => {
                if let Ok(Some(exit)) = child.try_wait() {
                    return MonitorOutcome::Exited(exit.code());
                }
                let result =
                    probe_with_access(&config.health, true, runtime_token, probe_access).await;
                match result {
                    ProbeResult::Healthy => {
                        consecutive_success = consecutive_success.saturating_add(1);
                        consecutive_failure = 0;
                        if consecutive_success >= config.health.healthy_threshold {
                            let mut current = status.lock().await;
                            current.state = ApplicationState::Running;
                            current.failure_reason = None;
                            drop(current);
                            publish_jar_route_if_ready(router, config).await;
                        }
                    }
                    ProbeResult::Unhealthy => {
                        consecutive_failure = consecutive_failure.saturating_add(1);
                        consecutive_success = 0;
                        let in_grace = started.elapsed()
                            < Duration::from_secs(config.health.startup_grace_seconds);
                        if !in_grace && consecutive_failure >= config.health.unhealthy_threshold {
                            let mut current = status.lock().await;
                            current.state = ApplicationState::Unhealthy;
                            current.failure_reason = Some("health check failed".to_owned());
                        }
                    }
                }
                if started.elapsed() > Duration::from_secs(config.startup_timeout_seconds) {
                    let current_state = status.lock().await.state;
                    if current_state == ApplicationState::Starting {
                        let mut current = status.lock().await;
                        current.state = ApplicationState::Unhealthy;
                        current.failure_reason = Some("startup health timeout".to_owned());
                    }
                }
            }
        }
    }
}

async fn set_stopped(status: &Arc<Mutex<ApplicationStatus>>, code: Option<i32>) {
    let mut current = status.lock().await;
    current.state = ApplicationState::Stopped;
    current.pid = None;
    current.exit_code = code;
    current.stopped_at_unix = Some(now_unix());
}

fn apply_war_health(config: &mut ApplicationConfig, runtime: &WarRuntime) {
    config.health.r#type = "http".to_owned();
    config.health.host = "127.0.0.1".to_owned();
    config.health.port = Some(runtime.address.port());
    config.health.path = "/__yooz/health".to_owned();
}

fn publish_war_route(router: Option<&Arc<Router>>, application_id: &str, runtime: &WarRuntime) {
    if let Some(router) = router {
        if let Err(error) = router.upsert_war_runtime(
            application_id,
            runtime.address,
            &runtime.context_path,
            runtime.token.clone(),
        ) {
            warn!(
                application = application_id,
                error = %error,
                "failed to publish WAR route"
            );
        }
    }
}

fn unpublish_war_route(router: Option<&Arc<Router>>, application_id: &str) {
    if let Some(router) = router {
        router.remove_war_runtime(application_id);
    }
}

async fn publish_jar_route_if_ready(router: Option<&Arc<Router>>, config: &ApplicationConfig) {
    if config.artifact_type != "EXECUTABLE_JAR" {
        return;
    }
    let Some(address) = config
        .backend_address
        .as_deref()
        .and_then(parse_backend_address)
    else {
        return;
    };
    if !backend_accepts_connections(address).await {
        return;
    }
    if let Some(router) = router {
        if let Err(error) =
            router.upsert_jar_runtime(&config.id, address, &config.context_path, &config.health)
        {
            warn!(
                application = %config.id,
                error = %error,
                "failed to publish JAR route"
            );
        }
    }
}

async fn backend_accepts_connections(address: std::net::SocketAddr) -> bool {
    tokio::time::timeout(
        Duration::from_secs(1),
        tokio::net::TcpStream::connect(address),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .is_some()
}

fn unpublish_jar_route(router: Option<&Arc<Router>>, application_id: &str) {
    if let Some(router) = router {
        router.remove_jar_runtime(application_id);
    }
}

fn backoff_delay(config: &ApplicationConfig, restart_count: u32) -> Duration {
    let shift = restart_count.saturating_sub(1).min(8);
    let seconds = config
        .restart
        .backoff_seconds
        .saturating_mul(1_u64 << shift)
        .min(config.restart.max_backoff_seconds);
    Duration::from_secs(seconds)
}

async fn record_isolation(status: &Arc<Mutex<ApplicationStatus>>, applied: &AppliedIsolation) {
    let mut current = status.lock().await;
    current.isolation_mode = applied.mode.clone();
    current.isolation_applied = applied.process_limits || applied.dedicated_user;
    current.isolation_summary = applied.summary.clone();
}

fn now_unix() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0)
}

async fn build_slot(
    java: &JavaConfig,
    application: ApplicationConfig,
) -> Result<ApplicationSlot, ManagerError> {
    let home = application.java_home.as_deref().or(java.home.as_deref());
    let runtime = detect_java(home, java.min_version).await?;
    Ok(ApplicationSlot {
        status: Arc::new(Mutex::new(ApplicationStatus {
            id: application.id.clone(),
            state: ApplicationState::Stopped,
            pid: None,
            exit_code: None,
            started_at_unix: None,
            stopped_at_unix: None,
            restart_count: 0,
            failure_reason: None,
            isolation_mode: "off".to_owned(),
            isolation_applied: false,
            isolation_summary:
                "isolation is off; child uses the YOOZ account and inherited environment".to_owned(),
        })),
        config: application,
        java: runtime,
        logs: Arc::new(Mutex::new(LogBuffer::default())),
        war: Arc::new(Mutex::new(None)),
        stop: None,
        task: None,
        handoff: Arc::new(AtomicBool::new(false)),
        cutover: Arc::new(AtomicBool::new(false)),
        adopted: Arc::new(Mutex::new(None)),
    })
}
