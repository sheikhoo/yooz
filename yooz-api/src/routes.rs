//! `/api/v1` route handlers.

use std::convert::Infallible;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::multipart::MultipartRejection;
use axum::extract::rejection::{JsonRejection, QueryRejection};
use axum::extract::{Multipart, Path as AxumPath, Query, State};
use axum::http::{HeaderMap, Method, StatusCode};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Serialize;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_stream::wrappers::errors::BroadcastStreamRecvError;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;
use yooz_core::{AppConfig, RequestMetrics, Router as AppRouter};
use yooz_manager::{detect_java, redact_argument, ApplicationState, Supervisor};

use crate::auth::{hash_password, hash_token, new_session_token, verify_password, Action, Role};
use crate::error::ApiError;
use crate::events::EventBus;
use crate::guard::{audit, require_action, LoginLimiter};
use crate::jvm_metrics::sample_jvm_internals;
use crate::models::{
    AcceptedOperation, ApplicationResource, CreateApplicationRequest, EventResource,
    OperationResource, Page, PageQuery, StoredApplication,
};
use crate::process_metrics::{sample_current, sample_processes};
use crate::server::current_request_id;
use crate::store::Store;
use crate::timeutil::{expires_at, now_utc};

const OPENAPI: &str = include_str!("../openapi/openapi.json");

/// Shared Management API state.
#[derive(Clone)]
pub struct ApiState {
    /// Loaded server configuration.
    pub config: Arc<AppConfig>,
    /// Process supervisor.
    pub supervisor: Supervisor,
    /// SQLite metadata store.
    pub store: Store,
    /// SSE event bus.
    pub events: EventBus,
    /// Process start time.
    pub started_at: Instant,
    /// Application-plane request metrics.
    pub request_metrics: RequestMetrics,
    /// Login rate limiter.
    pub login_limiter: LoginLimiter,
    /// Application router used to publish WAR runtime backends.
    pub app_router: Option<Arc<AppRouter>>,
    /// Bound application listener used to verify published WAR routes.
    pub app_listen: Option<std::net::SocketAddr>,
}

/// Build the `/api/v1` router.
pub fn router(state: ApiState) -> Router {
    Router::new()
        .route("/api/v1/auth/status", get(auth_status))
        .route("/api/v1/auth/bootstrap", post(auth_bootstrap))
        .route("/api/v1/auth/login", post(auth_login))
        .route("/api/v1/auth/logout", post(auth_logout))
        .route("/api/v1/auth/me", get(auth_me))
        .route("/api/v1/audit", get(list_audit))
        .route("/api/v1/openapi.json", get(openapi))
        .route("/api/v1/system/info", get(system_info))
        .route(
            "/api/v1/system/metrics/history",
            get(system_metrics_history),
        )
        .route("/api/v1/system/health", get(system_health))
        .route("/api/v1/system/metrics/summary", get(system_metrics))
        .route("/api/v1/system/configuration", get(system_configuration))
        .route(
            "/api/v1/applications",
            get(list_applications).post(create_application),
        )
        .route(
            "/api/v1/applications/{applicationId}",
            get(get_application).delete(delete_application),
        )
        .route(
            "/api/v1/applications/{applicationId}/start",
            post(start_application),
        )
        .route(
            "/api/v1/applications/{applicationId}/stop",
            post(stop_application),
        )
        .route(
            "/api/v1/applications/{applicationId}/restart",
            post(restart_application),
        )
        .route(
            "/api/v1/applications/{applicationId}/logs",
            get(application_logs),
        )
        .route(
            "/api/v1/applications/{applicationId}/logs/stream",
            get(application_logs_stream),
        )
        .route(
            "/api/v1/applications/{applicationId}/metrics",
            get(application_metrics),
        )
        .route(
            "/api/v1/applications/{applicationId}/jvm",
            get(application_jvm),
        )
        .route(
            "/api/v1/deployments",
            get(list_deployments).post(upload_deployment),
        )
        .route("/api/v1/deployments/{deploymentId}", get(get_deployment))
        .route(
            "/api/v1/deployments/{deploymentId}/activate",
            post(activate_deployment),
        )
        .route(
            "/api/v1/deployments/{deploymentId}/rollback",
            post(rollback_deployment),
        )
        .route("/api/v1/operations", get(list_operations))
        .route("/api/v1/operations/{operationId}", get(get_operation))
        .route("/api/v1/events/stream", get(event_stream))
        .fallback(console_or_not_found)
        .with_state(state)
}

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        self.into_response_with_id(current_request_id())
    }
}

async fn openapi() -> impl IntoResponse {
    (
        StatusCode::OK,
        [(axum::http::header::CONTENT_TYPE, "application/json")],
        OPENAPI,
    )
}

async fn not_found() -> ApiError {
    ApiError::NotFound("resource was not found".to_owned())
}

async fn console_or_not_found(
    State(state): State<ApiState>,
    request: axum::extract::Request,
) -> Response {
    let path = request.uri().path();
    if path == "/api" || path.starts_with("/api/") {
        return not_found().await.into_response();
    }
    crate::console::serve(&state.config.server.console_dir, path).await
}

#[derive(Debug, serde::Deserialize)]
struct CredentialsRequest {
    username: String,
    password: String,
}

#[derive(Debug, serde::Deserialize)]
struct BootstrapRequest {
    username: String,
    password: String,
}

async fn auth_status(State(state): State<ApiState>) -> Result<Json<serde_json::Value>, ApiError> {
    let store = state.store.clone();
    let count = db(move || store.user_count()).await?;
    Ok(Json(json!({
        "bootstrapRequired": count == 0,
        "authenticated": false,
    })))
}

async fn auth_bootstrap(
    State(state): State<ApiState>,
    request: Result<Json<BootstrapRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(request) = request.map_err(json_error)?;
    validate_username(&request.username)?;
    let store = state.store.clone();
    if db({
        let store = store.clone();
        move || store.user_count()
    })
    .await?
        > 0
    {
        return Err(ApiError::Conflict(
            "bootstrap is available only when no users exist".to_owned(),
        ));
    }
    let password_hash = hash_password(&request.password)?;
    let username = request.username.clone();
    db(move || store.create_user(&username, &password_hash, Role::SuperAdmin.as_str())).await?;
    issue_session(
        &state,
        &request.username,
        &request.password,
        "auth.bootstrap",
    )
    .await
}

async fn auth_login(
    State(state): State<ApiState>,
    request: Result<Json<CredentialsRequest>, JsonRejection>,
) -> Result<Response, ApiError> {
    let Json(request) = request.map_err(json_error)?;
    let window = Duration::from_secs(state.config.auth.login_window_seconds);
    if !state.login_limiter.check(
        &request.username,
        state.config.auth.login_max_attempts,
        window,
    ) {
        audit(
            &state,
            "auth.login",
            Some("USER"),
            Some(&request.username),
            "RATE_LIMITED",
        )
        .await;
        return Err(ApiError::TooManyRequests(
            "too many login attempts".to_owned(),
        ));
    }
    issue_session(&state, &request.username, &request.password, "auth.login").await
}

async fn auth_logout(
    State(state): State<ApiState>,
    headers: HeaderMap,
) -> Result<Response, ApiError> {
    require_action(Action::Read)?;
    if let Some(token) = request_token(&headers) {
        let store = state.store.clone();
        let token_hash = hash_token(&token);
        db(move || store.delete_session(&token_hash)).await?;
    }
    audit(&state, "auth.logout", Some("USER"), None, "SUCCESS").await;
    let mut response = Json(json!({ "ok": true })).into_response();
    response.headers_mut().insert(
        axum::http::header::SET_COOKIE,
        axum::http::HeaderValue::from_str(&session_cookie(&state, "", 0))
            .unwrap_or_else(|_| axum::http::HeaderValue::from_static("yooz_session=; Max-Age=0")),
    );
    Ok(response)
}

async fn auth_me() -> Result<Json<serde_json::Value>, ApiError> {
    let principal = require_action(Action::Read)?;
    Ok(Json(json!({
        "username": principal.username,
        "role": principal.role.as_str(),
        "userId": principal.user_id,
    })))
}

async fn list_audit(
    State(state): State<ApiState>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Admin)?;
    let Query(query) = query.map_err(query_error)?;
    let (page, size) = query.normalized()?;
    let store = state.store.clone();
    let (items, total) = db(move || store.list_audit(page, size)).await?;
    Ok(Json(json!({
        "items": items,
        "page": page,
        "size": size,
        "totalItems": total,
        "totalPages": total.div_ceil(u64::from(size)),
    })))
}

async fn issue_session(
    state: &ApiState,
    username: &str,
    password: &str,
    action: &str,
) -> Result<Response, ApiError> {
    let store = state.store.clone();
    let lookup = username.to_owned();
    let user = db(move || store.find_user(&lookup)).await?;
    let Some((user_id, stored_username, password_hash, role)) = user else {
        audit(state, action, Some("USER"), Some(username), "FAILURE").await;
        return Err(ApiError::Unauthorized(
            "invalid username or password".to_owned(),
        ));
    };
    if !verify_password(password, &password_hash) {
        audit(state, action, Some("USER"), Some(username), "FAILURE").await;
        return Err(ApiError::Unauthorized(
            "invalid username or password".to_owned(),
        ));
    }
    let (token, token_hash) = new_session_token();
    let expires = expires_at(state.config.auth.session_ttl_seconds);
    let store = state.store.clone();
    db(move || store.insert_session(&token_hash, &user_id, &expires)).await?;
    audit(
        state,
        action,
        Some("USER"),
        Some(&stored_username),
        "SUCCESS",
    )
    .await;
    let cookie = session_cookie(state, &token, state.config.auth.session_ttl_seconds);
    let mut response = Json(json!({
        "token": token,
        "username": stored_username,
        "role": role,
    }))
    .into_response();
    if let Ok(value) = axum::http::HeaderValue::from_str(&cookie) {
        response
            .headers_mut()
            .insert(axum::http::header::SET_COOKIE, value);
    }
    Ok(response)
}

fn request_token(headers: &HeaderMap) -> Option<String> {
    if let Some(value) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
    {
        let token = value.trim();
        if !token.is_empty() {
            return Some(token.to_owned());
        }
    }
    headers
        .get(axum::http::header::COOKIE)
        .and_then(|value| value.to_str().ok())
        .and_then(|cookies| {
            cookies.split(';').find_map(|part| {
                part.trim()
                    .strip_prefix("yooz_session=")
                    .map(ToOwned::to_owned)
            })
        })
}

fn validate_username(username: &str) -> Result<(), ApiError> {
    if username.len() < 3
        || username.len() > 64
        || !username.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-' || byte == b'.'
        })
    {
        return Err(ApiError::Validation {
            message: "username must be 3-64 ASCII letters, digits, '.', '_' or '-'".to_owned(),
            details: Vec::new(),
        });
    }
    Ok(())
}

async fn system_info(State(state): State<ApiState>) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Read)?;
    Ok(Json(json!({
        "name": state.config.server.name,
        "version": env!("CARGO_PKG_VERSION"),
        "phase": 12,
        "serverId": state.store.server_id()?,
        "managementBind": state.config.server.management_bind,
        "httpBind": state.config.server.http_bind,
        "uptimeSeconds": state.started_at.elapsed().as_secs(),
    })))
}

async fn system_health(State(state): State<ApiState>) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Read)?;
    let statuses = state.supervisor.statuses().await;
    let applications: Vec<_> = statuses
        .iter()
        .map(|status| {
            json!({
                "id": status.id,
                "status": map_live_status(status.state, "STOPPED"),
            })
        })
        .collect();
    Ok(Json(json!({
        "status": "UP",
        "applications": applications,
    })))
}

async fn system_metrics(
    State(state): State<ApiState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Read)?;
    let statuses = state.supervisor.statuses().await;
    let running = statuses
        .iter()
        .filter(|status| {
            matches!(
                status.state,
                ApplicationState::Running | ApplicationState::Unhealthy
            )
        })
        .count();
    let core = sample_current();
    let request = state.request_metrics.snapshot();
    let child_pids: Vec<u32> = statuses.iter().filter_map(|status| status.pid).collect();
    let child_usage = sample_processes(&child_pids);
    let sampled_children: Vec<_> = child_usage.iter().flatten().copied().collect();
    let jvm_rss = if child_pids.is_empty() {
        Some(0)
    } else if sampled_children.is_empty() {
        None
    } else {
        Some(
            sampled_children
                .iter()
                .map(|usage| usage.rss_bytes)
                .sum::<u64>(),
        )
    };
    let backend_health = state.app_router.as_ref().map(|router| {
        router
            .health_targets()
            .into_iter()
            .map(|target| {
                json!({
                    "id": target.backend_id,
                    "state": router.health_state(&target.backend_id).as_str(),
                })
            })
            .collect::<Vec<_>>()
    });
    let has_requests = request.request_count > 0;
    Ok(Json(json!({
        "applicationCount": statuses.len(),
        "runningCount": running,
        "uptimeSeconds": state.started_at.elapsed().as_secs(),
        "coreCpuPercent": core.map(|usage| usage.cpu_percent),
        "coreRssBytes": core.map(|usage| usage.rss_bytes),
        "jvmRssBytes": jvm_rss,
        "requestCount": request.request_count,
        "errorCount": request.error_count,
        "proxyErrorCount": request.error_count,
        "requestsPerSecond": request.requests_per_second,
        "averageLatencyMs": has_requests.then_some(request.average_latency_ms),
        "p95LatencyMs": has_requests.then_some(request.p95_latency_ms),
        "errorRate": has_requests.then_some(request.error_rate),
        "activeConnections": request.active_connections,
        "backendHealth": backend_health,
        "note": "Core and JVM memory are reported separately. Latency is unavailable until a request is recorded."
    })))
}

async fn system_metrics_history(
    State(state): State<ApiState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Read)?;
    let items: Vec<_> = state
        .request_metrics
        .history()
        .into_iter()
        .map(|sample| {
            json!({
                "elapsedSeconds": sample.elapsed_seconds,
                "requestCount": sample.snapshot.request_count,
                "requestsPerSecond": sample.snapshot.requests_per_second,
                "p95LatencyMs": sample.snapshot.p95_latency_ms,
                "errorRate": sample.snapshot.error_rate,
            })
        })
        .collect();
    Ok(Json(json!({ "items": items, "retained": items.len() })))
}

async fn system_configuration(
    State(state): State<ApiState>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Read)?;
    let applications: Vec<_> = state
        .config
        .applications
        .iter()
        .map(|application| {
            json!({
                "id": application.id,
                "name": application.display_name(),
                "jar": application.jar,
                "envKeys": application.env.keys().cloned().collect::<Vec<_>>(),
                "jvmArgs": application.jvm_args.iter().map(|arg| redact_argument(arg)).collect::<Vec<_>>(),
                "autoStart": application.auto_start,
            })
        })
        .collect();
    Ok(Json(json!({
        "server": {
            "name": state.config.server.name,
            "httpBind": state.config.server.http_bind,
            "managementBind": state.config.server.management_bind,
        },
        "storage": {
            "dataDir": state.config.storage.data_dir,
            "database": state.config.storage.database,
            "logsDir": state.config.storage.logs_dir,
        },
        "java": {
            "home": state.config.java.home,
            "minVersion": state.config.java.min_version,
        },
        "applications": applications,
    })))
}

async fn list_applications(
    State(state): State<ApiState>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Page<ApplicationResource>>, ApiError> {
    require_action(Action::Read)?;
    let Query(query) = query.map_err(query_error)?;
    let (page, size) = query.normalized()?;
    let store = state.store.clone();
    let (items, total) = db(move || store.list_applications(page, size)).await?;
    let mut resources = Vec::new();
    for item in items {
        resources.push(to_resource(&state, item).await?);
    }
    Ok(Json(page_of(resources, page, size, total)))
}

async fn create_application(
    State(state): State<ApiState>,
    request: Result<Json<CreateApplicationRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<ApplicationResource>), ApiError> {
    require_action(Action::Deploy)?;
    let Json(request) = request.map_err(json_error)?;
    let (config, version, backend_address) = request.into_config()?;
    validate_jar_path(&config.jar).await?;
    reject_war_context_conflict(&state, &config).await?;
    reject_jar_context_conflict(&state, &config).await?;
    if let Some(address) = backend_address.as_deref() {
        let parsed = address
            .parse::<std::net::SocketAddr>()
            .map_err(|_| ApiError::Validation {
                message: "backendAddress must be an IP socket address".to_owned(),
                details: Vec::new(),
            })?;
        if yooz_core::is_blocked_probe_ip(parsed.ip()) {
            return Err(ApiError::Validation {
                message: format!(
                    "backendAddress {address} is a blocked metadata or link-local address"
                ),
                details: Vec::new(),
            });
        }
        if !state.config.proxy.backend_allowed(parsed.ip()) {
            return Err(ApiError::Validation {
                message: format!("backendAddress {address} is not in proxy.allowed_backend_cidrs"),
                details: Vec::new(),
            });
        }
    }
    if config.health.r#type != "process" {
        yooz_core::application_probe_host_allowed(
            &config.health.host,
            state.config.health.allow_private_application_probes,
            &state.config.proxy.allowed_backend_cidrs,
        )
        .map_err(|message| ApiError::Validation {
            message,
            details: Vec::new(),
        })?;
    }
    let auto_start = config.auto_start;
    let id = config.id.clone();
    state.supervisor.register(config.clone()).await?;
    let store = state.store.clone();
    let stored = match db({
        let config = config.clone();
        move || store.create_application(&config, version, backend_address)
    })
    .await
    {
        Ok(stored) => stored,
        Err(error) => {
            let _ = state.supervisor.unregister(&id).await;
            return Err(error);
        }
    };
    publish_event(
        &state,
        "application.registered",
        Some(id.clone()),
        json!({ "id": id }),
    )
    .await?;
    audit(
        &state,
        "application.create",
        Some("APPLICATION"),
        Some(&id),
        "SUCCESS",
    )
    .await;
    if auto_start {
        let _ = enqueue_lifecycle(&state, &id, "START", false).await;
    }
    Ok((
        StatusCode::CREATED,
        Json(to_resource(&state, stored).await?),
    ))
}

async fn get_application(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
) -> Result<Json<ApplicationResource>, ApiError> {
    require_action(Action::Read)?;
    let stored = load_application(&state, &application_id).await?;
    Ok(Json(to_resource(&state, stored).await?))
}

async fn delete_application(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
) -> Result<StatusCode, ApiError> {
    require_action(Action::Deploy)?;
    load_application(&state, &application_id).await?;
    let store = state.store.clone();
    let artifact_app = application_id.clone();
    let deployments = db(move || store.deployments_for_application(&artifact_app)).await?;
    if state.supervisor.contains(&application_id).await {
        state.supervisor.unregister(&application_id).await?;
    }
    if let Some(router) = &state.app_router {
        router.remove_war_runtime(&application_id);
        router.remove_jar_runtime(&application_id);
    }
    let store = state.store.clone();
    let id = application_id.clone();
    db(move || store.delete_application(&id)).await?;
    remove_application_artifacts(&state, &deployments).await;
    publish_event(
        &state,
        "application.deleted",
        Some(application_id.clone()),
        json!({ "id": application_id }),
    )
    .await?;
    audit(
        &state,
        "application.delete",
        Some("APPLICATION"),
        Some(&application_id),
        "SUCCESS",
    )
    .await;
    Ok(StatusCode::NO_CONTENT)
}

async fn start_application(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
) -> Result<(StatusCode, Json<AcceptedOperation>), ApiError> {
    enqueue_lifecycle(&state, &application_id, "START", true).await
}

async fn stop_application(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
) -> Result<(StatusCode, Json<AcceptedOperation>), ApiError> {
    enqueue_lifecycle(&state, &application_id, "STOP", true).await
}

async fn restart_application(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
) -> Result<(StatusCode, Json<AcceptedOperation>), ApiError> {
    enqueue_lifecycle(&state, &application_id, "RESTART", true).await
}

#[derive(Debug, serde::Deserialize)]
struct LogQuery {
    q: Option<String>,
    level: Option<String>,
    limit: Option<usize>,
}

async fn application_logs(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
    query: Query<LogQuery>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Read)?;
    let lines = filter_logs(
        state.supervisor.logs(&application_id).await?,
        query.q.as_deref(),
        query.level.as_deref(),
        query.limit.unwrap_or(200),
    );
    Ok(Json(json!({ "items": lines })))
}

async fn application_logs_stream(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
    query: Query<LogQuery>,
) -> Result<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    require_action(Action::Read)?;
    let _ = state.supervisor.logs(&application_id).await?;
    let stream_state = state.clone();
    let application_id_stream = application_id.clone();
    let q = query.q.clone();
    let level = query.level.clone();
    let stream = async_stream_logs(stream_state, application_id_stream, q, level);
    Ok(Sse::new(stream).keep_alive(KeepAlive::default()))
}

fn async_stream_logs(
    state: ApiState,
    application_id: String,
    q: Option<String>,
    level: Option<String>,
) -> impl tokio_stream::Stream<Item = Result<Event, Infallible>> {
    tokio_stream::wrappers::IntervalStream::new(tokio::time::interval(Duration::from_secs(1))).then(
        move |_| {
            let state = state.clone();
            let application_id = application_id.clone();
            let q = q.clone();
            let level = level.clone();
            async move {
                let lines = state
                    .supervisor
                    .logs(&application_id)
                    .await
                    .unwrap_or_default();
                let filtered = filter_logs(lines, q.as_deref(), level.as_deref(), 50);
                Ok(Event::default()
                    .json_data(json!({ "items": filtered }))
                    .unwrap_or_else(|_| Event::default().data("{\"items\":[]}")))
            }
        },
    )
}

fn filter_logs(
    lines: Vec<String>,
    query: Option<&str>,
    level: Option<&str>,
    limit: usize,
) -> Vec<String> {
    let limit = limit.clamp(1, 500);
    let query = query.map(str::to_ascii_lowercase);
    let level = level.map(str::to_ascii_uppercase);
    let mut filtered: Vec<String> = lines
        .into_iter()
        .filter(|line| {
            let matches_query = query
                .as_ref()
                .is_none_or(|needle| line.to_ascii_lowercase().contains(needle));
            let matches_level = level
                .as_ref()
                .is_none_or(|wanted| line.to_ascii_uppercase().contains(wanted));
            matches_query && matches_level
        })
        .collect();
    if filtered.len() > limit {
        filtered = filtered.split_off(filtered.len() - limit);
    }
    filtered
}

async fn application_metrics(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Read)?;
    let status = state.supervisor.status(&application_id).await?;
    let usage = status
        .pid
        .and_then(|pid| sample_processes(&[pid]).into_iter().next().flatten());
    let uptime_seconds = status.started_at_unix.and_then(|started| {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs();
        now.checked_sub(started)
    });
    let backend_health = application_backend_health(&state, &application_id);
    Ok(Json(json!({
        "id": status.id,
        "status": map_live_status(status.state, "STOPPED"),
        "pid": status.pid,
        "restartCount": status.restart_count,
        "uptimeSeconds": uptime_seconds,
        "cpuPercent": usage.map(|value| value.cpu_percent),
        "rssBytes": usage.map(|value| value.rss_bytes),
        "health": map_live_status(status.state, "STOPPED"),
        "failureReason": status.failure_reason,
        "backendHealth": backend_health,
        "isolationMode": status.isolation_mode,
        "isolationApplied": status.isolation_applied,
        "isolationSummary": status.isolation_summary,
        "note": "Application CPU/RSS are JVM process metrics and are distinct from Core RSS."
    })))
}

async fn application_jvm(
    State(state): State<ApiState>,
    AxumPath(application_id): AxumPath<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    require_action(Action::Read)?;
    let stored = load_application(&state, &application_id).await?;
    let home = stored
        .config
        .java_home
        .as_deref()
        .or(state.config.java.home.as_deref());
    let runtime = detect_java(home, state.config.java.min_version).await?;
    let status = state.supervisor.status(&application_id).await.ok();
    let usage = status.as_ref().and_then(|item| {
        item.pid
            .and_then(|pid| sample_processes(&[pid]).into_iter().next().flatten())
    });
    let internals = match status.as_ref().and_then(|item| item.pid) {
        Some(pid) => sample_jvm_internals(&runtime.executable, pid).await,
        None => crate::jvm_metrics::JvmInternals::default(),
    };
    let uptime_seconds = status.as_ref().and_then(|item| {
        item.started_at_unix.and_then(|started| {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .ok()?
                .as_secs();
            now.checked_sub(started)
        })
    });
    Ok(Json(json!({
        "id": application_id,
        "javaHome": runtime.home.as_ref().map(|path| path.display().to_string()),
        "executable": runtime.executable.display().to_string(),
        "majorVersion": runtime.major_version,
        "version": runtime.version_text,
        "status": status.as_ref().map(|item| map_live_status(item.state, "STOPPED")),
        "pid": status.as_ref().and_then(|item| item.pid),
        "uptimeSeconds": uptime_seconds,
        "cpuPercent": usage.map(|value| value.cpu_percent),
        "rssBytes": usage.map(|value| value.rss_bytes),
        "heapUsedBytes": internals.heap_used_bytes,
        "heapCommittedBytes": internals.heap_committed_bytes,
        "threadCount": internals.thread_count,
        "gcCollectionCount": serde_json::Value::Null,
        "jmxAvailable": internals.available,
        "jfrAvailable": false,
        "note": "Heap and thread counts come from jcmd when the JDK tool can attach. GC totals and JFR stay unavailable."
    })))
}

fn application_backend_health(state: &ApiState, application_id: &str) -> Option<String> {
    let router = state.app_router.as_ref()?;
    for backend_id in [
        format!("war-{application_id}"),
        format!("jar-{application_id}"),
    ] {
        let health = router.health_state(&backend_id);
        if health != yooz_core::BackendHealthState::Unknown {
            return Some(health.as_str().to_owned());
        }
    }
    None
}

async fn list_deployments(
    State(state): State<ApiState>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Page<crate::models::DeploymentResource>>, ApiError> {
    require_action(Action::Read)?;
    let Query(query) = query.map_err(query_error)?;
    let (page, size) = query.normalized()?;
    let store = state.store.clone();
    let (items, total) = db(move || store.list_deployments(page, size)).await?;
    Ok(Json(page_of(items, page, size, total)))
}

async fn get_deployment(
    State(state): State<ApiState>,
    AxumPath(deployment_id): AxumPath<String>,
) -> Result<Json<crate::models::DeploymentResource>, ApiError> {
    require_action(Action::Read)?;
    let store = state.store.clone();
    let id = deployment_id.clone();
    let item = db(move || store.get_deployment(&id))
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("deployment '{deployment_id}' was not found")))?;
    Ok(Json(item))
}

async fn upload_deployment(
    State(state): State<ApiState>,
    multipart: Result<Multipart, MultipartRejection>,
) -> Result<(StatusCode, Json<crate::models::DeploymentResource>), ApiError> {
    require_action(Action::Deploy)?;
    let mut multipart = multipart.map_err(|error| ApiError::Validation {
        message: "multipart upload is invalid".to_owned(),
        details: vec![crate::error::ErrorDetail {
            field: "body".to_owned(),
            reason: error.body_text(),
        }],
    })?;
    let mut application_id = None;
    let mut version = None;
    let mut file_name = None;
    let mut file_bytes = None;
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|error| ApiError::Validation {
            message: "multipart upload is invalid".to_owned(),
            details: vec![crate::error::ErrorDetail {
                field: "body".to_owned(),
                reason: error.body_text(),
            }],
        })?
    {
        let name = field.name().unwrap_or("").to_owned();
        match name.as_str() {
            "applicationId" => {
                application_id =
                    Some(field.text().await.map_err(|error| ApiError::Validation {
                        message: "applicationId is invalid".to_owned(),
                        details: vec![crate::error::ErrorDetail {
                            field: "applicationId".to_owned(),
                            reason: error.body_text(),
                        }],
                    })?);
            }
            "version" => {
                version = Some(field.text().await.map_err(|error| ApiError::Validation {
                    message: "version is invalid".to_owned(),
                    details: vec![crate::error::ErrorDetail {
                        field: "version".to_owned(),
                        reason: error.body_text(),
                    }],
                })?);
            }
            "file" | "artifact" => {
                file_name = field.file_name().map(ToOwned::to_owned);
                let bytes = field.bytes().await.map_err(|error| {
                    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
                        ApiError::PayloadTooLarge(
                            "artifact exceeds the configured upload limit".to_owned(),
                        )
                    } else {
                        ApiError::Validation {
                            message: "artifact bytes are invalid".to_owned(),
                            details: vec![crate::error::ErrorDetail {
                                field: "file".to_owned(),
                                reason: error.body_text(),
                            }],
                        }
                    }
                })?;
                file_bytes = Some(bytes);
            }
            _ => {}
        }
    }

    let application_id = application_id
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ApiError::Validation {
            message: "applicationId is required".to_owned(),
            details: vec![crate::error::ErrorDetail {
                field: "applicationId".to_owned(),
                reason: "must be provided".to_owned(),
            }],
        })?;
    let application = load_application(&state, &application_id).await?;
    let default_name = if application.artifact_type == "WAR" {
        "application.war"
    } else {
        "application.jar"
    };
    let artifact_name = crate::artifact::sanitize_artifact_name(
        file_name.as_deref().unwrap_or(default_name),
        &application.artifact_type,
    )?;
    let bytes = file_bytes.ok_or_else(|| ApiError::Validation {
        message: "file is required".to_owned(),
        details: vec![crate::error::ErrorDetail {
            field: "file".to_owned(),
            reason: "must be provided".to_owned(),
        }],
    })?;
    let max_bytes = state.config.storage.max_upload_bytes;
    if bytes.len() as u64 > max_bytes {
        return Err(ApiError::PayloadTooLarge(format!(
            "artifact exceeds the {max_bytes} byte upload limit"
        )));
    }

    let deployment_id = format!("dep-{}", uuid::Uuid::new_v4());
    let staging_dir = PathBuf::from(&state.config.storage.staging_dir);
    let artifacts_dir = PathBuf::from(&state.config.storage.artifacts_dir);
    let staged_ext = if application.artifact_type == "WAR" {
        "war"
    } else {
        "jar"
    };
    let staged_path = staging_dir.join(format!("{deployment_id}.{staged_ext}"));
    let destination = crate::artifact::immutable_artifact_path(
        &artifacts_dir,
        &application_id,
        &deployment_id,
        &artifact_name,
    );

    let staged_clone = staged_path.clone();
    let bytes_clone = bytes.clone();
    db(move || crate::artifact::write_staging_file(&staged_clone, &bytes_clone, max_bytes)).await?;

    let staged_for_validate = staged_path.clone();
    let extract_limits = state.config.storage.extract_limits();
    let validated = match db({
        let artifact_type = application.artifact_type.clone();
        move || {
            if artifact_type == "WAR" {
                crate::artifact::validate_war_file(&staged_for_validate, extract_limits)
            } else {
                crate::artifact::validate_jar_file(&staged_for_validate, max_bytes)
            }
        }
    })
    .await
    {
        Ok(validated) => validated,
        Err(error) => {
            let _ = tokio::fs::remove_file(&staged_path).await;
            return Err(error);
        }
    };

    let staged_for_promote = staged_path.clone();
    let destination_clone = destination.clone();
    if let Err(error) = db(move || {
        crate::artifact::promote_staged_artifact(&staged_for_promote, &destination_clone)
    })
    .await
    {
        let _ = tokio::fs::remove_file(&staged_path).await;
        return Err(error);
    }
    let _ = tokio::fs::remove_file(&staged_path).await;

    let deployment = crate::models::DeploymentResource {
        id: deployment_id.clone(),
        application_id: application_id.clone(),
        artifact_name,
        artifact_type: application.artifact_type.clone(),
        artifact_checksum: Some(validated.checksum),
        version: version.filter(|value| !value.trim().is_empty()),
        storage_path: destination.display().to_string(),
        status: "VALIDATED".to_owned(),
        created_at: now_utc(),
        activated_at: None,
        size_bytes: Some(validated.size_bytes as i64),
        previous_deployment_id: None,
    };
    let store = state.store.clone();
    let stored = db({
        let deployment = deployment.clone();
        move || store.insert_uploaded_deployment(&deployment, "system")
    })
    .await?;
    publish_event(
        &state,
        "deployment.uploaded",
        Some(application_id.clone()),
        json!({ "deploymentId": stored.id, "checksum": stored.artifact_checksum }),
    )
    .await?;
    audit(
        &state,
        "deployment.upload",
        Some("DEPLOYMENT"),
        Some(&stored.id),
        "SUCCESS",
    )
    .await;
    Ok((StatusCode::CREATED, Json(stored)))
}

async fn activate_deployment(
    State(state): State<ApiState>,
    AxumPath(deployment_id): AxumPath<String>,
) -> Result<(StatusCode, Json<AcceptedOperation>), ApiError> {
    enqueue_deployment_operation(&state, &deployment_id, "ACTIVATE").await
}

async fn rollback_deployment(
    State(state): State<ApiState>,
    AxumPath(deployment_id): AxumPath<String>,
) -> Result<(StatusCode, Json<AcceptedOperation>), ApiError> {
    enqueue_deployment_operation(&state, &deployment_id, "ROLLBACK").await
}

async fn enqueue_deployment_operation(
    state: &ApiState,
    deployment_id: &str,
    action: &str,
) -> Result<(StatusCode, Json<AcceptedOperation>), ApiError> {
    require_action(Action::Deploy)?;
    let store = state.store.clone();
    let id = deployment_id.to_owned();
    let deployment = db(move || store.get_deployment(&id))
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("deployment '{deployment_id}' was not found")))?;
    let store = state.store.clone();
    let target = deployment.id.clone();
    let operation_type = action.to_owned();
    let operation =
        db(move || store.create_operation(&operation_type, "DEPLOYMENT", &target)).await?;
    let worker = state.clone();
    let operation_id = operation.operation_id.clone();
    let deployment_id = deployment.id;
    let action = action.to_owned();
    let worker_deployment_id = deployment_id.clone();
    let worker_action = action.clone();
    tokio::spawn(async move {
        if let Err(error) = run_deployment_operation(
            &worker,
            &operation_id,
            &worker_deployment_id,
            &worker_action,
        )
        .await
        {
            tracing::error!(error = %error, operation_id, "deployment operation failed");
        }
    });
    audit(
        state,
        &format!("deployment.{}", action.to_ascii_lowercase()),
        Some("DEPLOYMENT"),
        Some(&deployment_id),
        "ACCEPTED",
    )
    .await;
    Ok((
        StatusCode::ACCEPTED,
        Json(AcceptedOperation {
            operation_id: operation.operation_id,
            status: "ACCEPTED".to_owned(),
            resource: operation.resource,
        }),
    ))
}

async fn run_deployment_operation(
    state: &ApiState,
    operation_id: &str,
    deployment_id: &str,
    action: &str,
) -> Result<(), ApiError> {
    let store = state.store.clone();
    let id = operation_id.to_owned();
    db(move || store.update_operation(&id, "RUNNING", None, None, None, false)).await?;

    let result = apply_deployment_change(state, deployment_id, action).await;
    match result {
        Ok(summary) => {
            complete_operation(state, operation_id, "SUCCEEDED", Some(&summary), None, None)
                .await?;
        }
        Err(error) => {
            complete_operation(
                state,
                operation_id,
                "FAILED",
                None,
                Some("DEPLOYMENT_FAILED"),
                Some(&error.to_string()),
            )
            .await?;
        }
    }
    Ok(())
}

async fn apply_deployment_change(
    state: &ApiState,
    deployment_id: &str,
    action: &str,
) -> Result<String, ApiError> {
    let store = state.store.clone();
    let id = deployment_id.to_owned();
    let requested = db(move || store.get_deployment(&id))
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("deployment '{deployment_id}' was not found")))?;

    let target_id = if action == "ROLLBACK" {
        resolve_rollback_target(state, &requested).await?
    } else {
        requested.id.clone()
    };

    let store = state.store.clone();
    let target_lookup = target_id.clone();
    let target = db(move || store.get_deployment(&target_lookup))
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("deployment '{target_id}' was not found")))?;

    if !Path::new(&target.storage_path).is_file() {
        return Err(ApiError::Validation {
            message: "deployment artifact is missing".to_owned(),
            details: Vec::new(),
        });
    }

    let application_id = target.application_id.clone();
    let live = state.supervisor.status(&application_id).await.ok();
    let was_running = live.as_ref().is_some_and(|status| {
        matches!(
            status.state,
            ApplicationState::Running | ApplicationState::Unhealthy | ApplicationState::Starting
        )
    });
    let previous_config = state
        .supervisor
        .application_config(&application_id)
        .await
        .ok();
    let is_war = previous_config
        .as_ref()
        .is_some_and(|config| config.artifact_type == "WAR");
    if is_war && was_running {
        return apply_war_cutover(state, action, &target, previous_config).await;
    }
    if was_running {
        state.supervisor.stop(&application_id).await?;
    }
    let store = state.store.clone();
    let activate_id = target.id.clone();
    let (activated, previous_id) = db(move || store.activate_deployment(&activate_id)).await?;

    if let Some(mut config) = previous_config.clone() {
        config.jar = activated.storage_path.clone();
        if let Err(error) = state.supervisor.update_config(config).await {
            let store = state.store.clone();
            let app_id = application_id.clone();
            let failed = activated.id.clone();
            let previous = previous_id.clone();
            let _ =
                db(move || store.restore_activation(&app_id, &failed, previous.as_deref())).await;
            if let Some(config) = previous_config {
                let _ = state.supervisor.update_config(config).await;
            }
            if was_running {
                let _ = state.supervisor.start(&application_id).await;
            }
            return Err(error.into());
        }
    }

    if was_running {
        if let Err(error) = state.supervisor.start(&application_id).await {
            restore_previous_runtime(
                state,
                &application_id,
                &activated.id,
                previous_id.as_deref(),
                previous_config,
                was_running,
            )
            .await;
            return Err(error.into());
        }
        let timeout = state
            .supervisor
            .application_config(&application_id)
            .await
            .map(|config| config.startup_timeout_seconds)
            .unwrap_or(60);
        wait_until_not_starting(
            &state.supervisor,
            &application_id,
            Duration::from_secs(timeout),
        )
        .await;
        if let Ok(status) = state.supervisor.status(&application_id).await {
            if status.state == ApplicationState::Failed {
                restore_previous_runtime(
                    state,
                    &application_id,
                    &activated.id,
                    previous_id.as_deref(),
                    previous_config,
                    was_running,
                )
                .await;
                return Err(ApiError::Conflict(
                    "activation failed to start the new artifact; previous deployment restored"
                        .to_owned(),
                ));
            }
        }
    }

    cleanup_deployments(state, &application_id).await?;
    sync_application_route(state, &application_id).await?;
    publish_event(
        state,
        if action == "ROLLBACK" {
            "deployment.rolled_back"
        } else {
            "deployment.activated"
        },
        Some(application_id),
        json!({ "deploymentId": activated.id, "previousDeploymentId": previous_id }),
    )
    .await?;
    Ok(format!("{action} completed"))
}

async fn apply_war_cutover(
    state: &ApiState,
    action: &str,
    target: &crate::models::DeploymentResource,
    previous_config: Option<yooz_core::ApplicationConfig>,
) -> Result<String, ApiError> {
    let application_id = target.application_id.clone();
    wait_until_not_starting(
        &state.supervisor,
        &application_id,
        Duration::from_secs(
            previous_config
                .as_ref()
                .map(|config| config.startup_timeout_seconds)
                .unwrap_or(60),
        ),
    )
    .await;
    let mut new_config = previous_config.clone().ok_or_else(|| {
        ApiError::NotFound(format!("application '{application_id}' was not found"))
    })?;
    new_config.jar = target.storage_path.clone();
    let previous_runtime = state.supervisor.war_runtime(&application_id).await;
    let replacement = match state
        .supervisor
        .prepare_war_replacement(&application_id, new_config)
        .await
    {
        Ok(replacement) => replacement,
        Err(error) => return Err(error.into()),
    };

    let store = state.store.clone();
    let activate_id = target.id.clone();
    let activated = match db(move || store.activate_deployment(&activate_id)).await {
        Ok(value) => value,
        Err(error) => {
            state.supervisor.abort_war_replacement(replacement).await;
            return Err(error);
        }
    };
    let (activated, previous_id) = activated;

    if let Err(error) = publish_war_runtime(state, &application_id, replacement.runtime()).await {
        restore_war_route(state, &application_id, previous_runtime.as_ref()).await;
        state.supervisor.abort_war_replacement(replacement).await;
        restore_activation_record(
            state,
            &application_id,
            &activated.id,
            previous_id.as_deref(),
        )
        .await;
        return Err(error);
    }

    if let Err(error) = state.supervisor.commit_war_replacement(replacement).await {
        restore_war_route(state, &application_id, previous_runtime.as_ref()).await;
        restore_activation_record(
            state,
            &application_id,
            &activated.id,
            previous_id.as_deref(),
        )
        .await;
        if previous_runtime.is_some() {
            let _ = state.supervisor.start(&application_id).await;
            let _ = sync_application_route(state, &application_id).await;
        }
        return Err(error.into());
    }

    cleanup_deployments(state, &application_id).await?;
    publish_event(
        state,
        if action == "ROLLBACK" {
            "deployment.rolled_back"
        } else {
            "deployment.activated"
        },
        Some(application_id),
        json!({ "deploymentId": activated.id, "previousDeploymentId": previous_id }),
    )
    .await?;
    Ok(format!("{action} completed"))
}

async fn publish_war_runtime(
    state: &ApiState,
    application_id: &str,
    runtime: &yooz_manager::WarRuntime,
) -> Result<(), ApiError> {
    if let Some(router) = &state.app_router {
        router
            .upsert_war_runtime(
                application_id,
                runtime.address,
                &runtime.context_path,
                runtime.token.clone(),
            )
            .map_err(|error| ApiError::Conflict(error.to_string()))?;
    }
    verify_published_war_route(state, &runtime.context_path).await
}

async fn restore_war_route(
    state: &ApiState,
    application_id: &str,
    previous: Option<&yooz_manager::WarRuntime>,
) {
    let Some(router) = &state.app_router else {
        return;
    };
    match previous {
        Some(runtime) => {
            let _ = router.upsert_war_runtime(
                application_id,
                runtime.address,
                &runtime.context_path,
                runtime.token.clone(),
            );
        }
        None => router.remove_war_runtime(application_id),
    }
}

async fn restore_activation_record(
    state: &ApiState,
    application_id: &str,
    failed_deployment_id: &str,
    previous_deployment_id: Option<&str>,
) {
    let store = state.store.clone();
    let app_id = application_id.to_owned();
    let failed = failed_deployment_id.to_owned();
    let previous = previous_deployment_id.map(ToOwned::to_owned);
    let _ = db(move || store.restore_activation(&app_id, &failed, previous.as_deref())).await;
}

async fn resolve_rollback_target(
    state: &ApiState,
    requested: &crate::models::DeploymentResource,
) -> Result<String, ApiError> {
    if requested.status != "ACTIVE" {
        return Ok(requested.id.clone());
    }
    if let Some(previous) = &requested.previous_deployment_id {
        return Ok(previous.clone());
    }
    let store = state.store.clone();
    let application_id = requested.application_id.clone();
    let deployments = db(move || store.deployments_for_application(&application_id)).await?;
    deployments
        .into_iter()
        .find(|item| item.id != requested.id && item.status != "VALIDATED")
        .map(|item| item.id)
        .ok_or_else(|| {
            ApiError::Conflict("no previous deployment is available to roll back".to_owned())
        })
}

async fn restore_previous_runtime(
    state: &ApiState,
    application_id: &str,
    failed_deployment_id: &str,
    previous_deployment_id: Option<&str>,
    previous_config: Option<yooz_core::ApplicationConfig>,
    restart: bool,
) {
    let _ = state.supervisor.stop(application_id).await;
    let store = state.store.clone();
    let app_id = application_id.to_owned();
    let failed = failed_deployment_id.to_owned();
    let previous = previous_deployment_id.map(ToOwned::to_owned);
    let _ = db(move || store.restore_activation(&app_id, &failed, previous.as_deref())).await;
    if let Some(config) = previous_config {
        let _ = state.supervisor.update_config(config).await;
    }
    if restart {
        let _ = state.supervisor.start(application_id).await;
    }
}

async fn cleanup_deployments(state: &ApiState, application_id: &str) -> Result<(), ApiError> {
    let store = state.store.clone();
    let app_id = application_id.to_owned();
    let deployments = db(move || store.deployments_for_application(&app_id)).await?;
    let retain = state.config.storage.max_retained_deployments as usize;
    let inactive: Vec<_> = deployments
        .into_iter()
        .filter(|item| item.status != "ACTIVE")
        .collect();
    let artifacts_root = PathBuf::from(&state.config.storage.artifacts_dir);
    for stale in inactive.into_iter().skip(retain) {
        let path = PathBuf::from(&stale.storage_path);
        if path.starts_with(&artifacts_root) {
            let _ = clear_readonly_and_remove(&path).await;
            if let Some(parent) = path.parent() {
                let _ = tokio::fs::remove_dir(parent).await;
            }
        }
        let store = state.store.clone();
        let id = stale.id;
        let _ = db(move || store.delete_deployment(&id)).await;
    }
    Ok(())
}

async fn clear_readonly_and_remove(path: &Path) -> Result<(), ApiError> {
    if let Ok(metadata) = tokio::fs::metadata(path).await {
        let mut permissions = metadata.permissions();
        if permissions.readonly() {
            #[allow(clippy::permissions_set_readonly_false)]
            permissions.set_readonly(false);
            let _ = tokio::fs::set_permissions(path, permissions).await;
        }
    }
    tokio::fs::remove_file(path)
        .await
        .map_err(|error| ApiError::Internal(error.to_string()))
}

async fn list_operations(
    State(state): State<ApiState>,
    query: Result<Query<PageQuery>, QueryRejection>,
) -> Result<Json<Page<OperationResource>>, ApiError> {
    require_action(Action::Read)?;
    let Query(query) = query.map_err(query_error)?;
    let (page, size) = query.normalized()?;
    let store = state.store.clone();
    let (items, total) = db(move || store.list_operations(page, size)).await?;
    Ok(Json(page_of(items, page, size, total)))
}

async fn get_operation(
    State(state): State<ApiState>,
    AxumPath(operation_id): AxumPath<String>,
) -> Result<Json<OperationResource>, ApiError> {
    require_action(Action::Read)?;
    let store = state.store.clone();
    let id = operation_id.clone();
    let item = db(move || store.get_operation(&id))
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("operation '{operation_id}' was not found")))?;
    Ok(Json(item))
}

async fn event_stream(
    State(state): State<ApiState>,
) -> Result<Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>>, ApiError> {
    require_action(Action::Read)?;
    let stream = BroadcastStream::new(state.events.subscribe()).filter_map(|result| match result {
        Ok(event) => Event::default()
            .event(event.r#type.clone())
            .id(event.event_id.clone())
            .json_data(&event)
            .ok()
            .map(Ok),
        Err(BroadcastStreamRecvError::Lagged(_)) => None,
    });
    Ok(Sse::new(stream).keep_alive(KeepAlive::new().interval(Duration::from_secs(15))))
}

async fn enqueue_lifecycle(
    state: &ApiState,
    application_id: &str,
    action: &str,
    require_exists: bool,
) -> Result<(StatusCode, Json<AcceptedOperation>), ApiError> {
    require_action(Action::Operate)?;
    if require_exists {
        load_application(state, application_id).await?;
    }
    if !state.supervisor.contains(application_id).await {
        return Err(ApiError::NotFound(format!(
            "application '{application_id}' was not found"
        )));
    }
    let status = state.supervisor.status(application_id).await?;
    match (action, status.state) {
        ("START", ApplicationState::Starting | ApplicationState::Stopping) => {
            return Err(ApiError::Conflict(format!(
                "application '{application_id}' cannot start while {}",
                status.state.as_str()
            )));
        }
        ("RESTART", ApplicationState::Starting | ApplicationState::Stopping) => {
            return Err(ApiError::Conflict(format!(
                "application '{application_id}' cannot restart while {}",
                status.state.as_str()
            )));
        }
        _ => {}
    }

    let store = state.store.clone();
    let target = application_id.to_owned();
    let operation_type = action.to_owned();
    let operation = db({
        let target = target.clone();
        let operation_type = operation_type.clone();
        move || store.create_operation(&operation_type, "APPLICATION", &target)
    })
    .await?;

    if action == "START"
        && matches!(
            status.state,
            ApplicationState::Running | ApplicationState::Unhealthy
        )
    {
        complete_operation(
            state,
            &operation.operation_id,
            "SUCCEEDED",
            Some("already running"),
            None,
            None,
        )
        .await?;
        return Ok((
            StatusCode::ACCEPTED,
            Json(AcceptedOperation {
                operation_id: operation.operation_id.clone(),
                status: "SUCCEEDED".to_owned(),
                resource: operation.resource,
            }),
        ));
    }
    if action == "STOP" && matches!(status.state, ApplicationState::Stopped) {
        complete_operation(
            state,
            &operation.operation_id,
            "SUCCEEDED",
            Some("already stopped"),
            None,
            None,
        )
        .await?;
        return Ok((
            StatusCode::ACCEPTED,
            Json(AcceptedOperation {
                operation_id: operation.operation_id.clone(),
                status: "SUCCEEDED".to_owned(),
                resource: operation.resource,
            }),
        ));
    }

    let worker = state.clone();
    let operation_id = operation.operation_id.clone();
    let application_id = application_id.to_owned();
    let action = action.to_owned();
    let worker_application_id = application_id.clone();
    let worker_action = action.clone();
    tokio::spawn(async move {
        if let Err(error) = run_lifecycle_operation(
            &worker,
            &operation_id,
            &worker_application_id,
            &worker_action,
        )
        .await
        {
            tracing::error!(error = %error, operation_id, "lifecycle operation failed");
        }
    });
    audit(
        state,
        &format!("application.{}", action.to_ascii_lowercase()),
        Some("APPLICATION"),
        Some(&application_id),
        "ACCEPTED",
    )
    .await;

    Ok((
        StatusCode::ACCEPTED,
        Json(AcceptedOperation {
            operation_id: operation.operation_id,
            status: "ACCEPTED".to_owned(),
            resource: operation.resource,
        }),
    ))
}

async fn run_lifecycle_operation(
    state: &ApiState,
    operation_id: &str,
    application_id: &str,
    action: &str,
) -> Result<(), ApiError> {
    let store = state.store.clone();
    let id = operation_id.to_owned();
    db(move || store.update_operation(&id, "RUNNING", None, None, None, false)).await?;
    let transitional = if action == "STOP" {
        "STOPPING"
    } else {
        "STARTING"
    };
    persist_status(state, application_id, transitional).await?;

    let result = match action {
        "START" => state.supervisor.start(application_id).await,
        "STOP" => state.supervisor.stop(application_id).await,
        "RESTART" => state.supervisor.restart(application_id).await,
        _ => Ok(()),
    };

    if action != "STOP" {
        let timeout = state
            .supervisor
            .application_config(application_id)
            .await
            .map(|config| config.startup_timeout_seconds)
            .unwrap_or(60);
        wait_until_not_starting(
            &state.supervisor,
            application_id,
            Duration::from_secs(timeout),
        )
        .await;
        wait_for_jar_backend(state, application_id, Duration::from_secs(timeout)).await;
    }

    match result {
        Ok(()) => {
            let live = state
                .supervisor
                .status(application_id)
                .await
                .ok()
                .map(|status| map_live_status(status.state, "STOPPED"))
                .unwrap_or_else(|| "UNKNOWN".to_owned());
            persist_status(state, application_id, &live).await?;
            sync_application_route(state, application_id).await?;
            if live == "FAILED" {
                complete_operation(
                    state,
                    operation_id,
                    "FAILED",
                    None,
                    Some("APPLICATION_FAILED"),
                    Some("application entered FAILED state"),
                )
                .await?;
            } else {
                complete_operation(
                    state,
                    operation_id,
                    "SUCCEEDED",
                    Some(&format!("{action} completed")),
                    None,
                    None,
                )
                .await?;
            }
            publish_event(
                state,
                &format!("application.{}", action.to_ascii_lowercase()),
                Some(application_id.to_owned()),
                json!({ "id": application_id, "status": live }),
            )
            .await?;
        }
        Err(error) => {
            persist_status(state, application_id, "FAILED").await?;
            complete_operation(
                state,
                operation_id,
                "FAILED",
                None,
                Some("LIFECYCLE_FAILED"),
                Some(&error.to_string()),
            )
            .await?;
        }
    }
    Ok(())
}

async fn wait_until_not_starting(supervisor: &Supervisor, id: &str, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    loop {
        if let Ok(status) = supervisor.status(id).await {
            if status.state != ApplicationState::Starting {
                return;
            }
        } else {
            return;
        }
        if Instant::now() >= deadline {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn complete_operation(
    state: &ApiState,
    operation_id: &str,
    status: &str,
    summary: Option<&str>,
    error_code: Option<&str>,
    error_message: Option<&str>,
) -> Result<(), ApiError> {
    let store = state.store.clone();
    let id = operation_id.to_owned();
    let status = status.to_owned();
    let summary = summary.map(ToOwned::to_owned);
    let error_code = error_code.map(ToOwned::to_owned);
    let error_message = error_message.map(ToOwned::to_owned);
    db(move || {
        store.update_operation(
            &id,
            &status,
            summary.as_deref(),
            error_code.as_deref(),
            error_message.as_deref(),
            true,
        )
    })
    .await
}

async fn persist_status(
    state: &ApiState,
    application_id: &str,
    status: &str,
) -> Result<(), ApiError> {
    let store = state.store.clone();
    let id = application_id.to_owned();
    let status = status.to_owned();
    db(move || store.update_status(&id, &status)).await
}

async fn load_application(state: &ApiState, id: &str) -> Result<StoredApplication, ApiError> {
    let store = state.store.clone();
    let id_owned = id.to_owned();
    db(move || store.get_application(&id_owned))
        .await?
        .ok_or_else(|| ApiError::NotFound(format!("application '{id}' was not found")))
}

async fn to_resource(
    state: &ApiState,
    stored: StoredApplication,
) -> Result<ApplicationResource, ApiError> {
    let live = if state.supervisor.contains(&stored.config.id).await {
        state
            .supervisor
            .status(&stored.config.id)
            .await
            .ok()
            .map(|status| map_live_status(status.state, &stored.status))
            .unwrap_or_else(|| stored.status.clone())
    } else {
        stored.status.clone()
    };
    Ok(ApplicationResource {
        id: stored.config.id.clone(),
        name: stored.name,
        artifact_type: stored.artifact_type,
        version: stored.version,
        status: live,
        java_home: stored.config.java_home.clone(),
        backend_address: stored.backend_address,
        context_path: stored.config.context_path.clone(),
        deployment_id: stored.deployment_id,
        jar: stored.config.jar.clone(),
        jvm_args: stored
            .config
            .jvm_args
            .iter()
            .map(|arg| redact_argument(arg))
            .collect(),
        args: stored.config.args.clone(),
        env_keys: stored.config.env.keys().cloned().collect(),
        created_at: stored.created_at,
        updated_at: stored.updated_at,
        revision: stored.revision,
    })
}

fn map_live_status(state: ApplicationState, persisted: &str) -> String {
    match state {
        ApplicationState::Stopped if persisted == "REGISTERED" => "REGISTERED".to_owned(),
        ApplicationState::Stopped => "STOPPED".to_owned(),
        ApplicationState::Starting => "STARTING".to_owned(),
        ApplicationState::Running => "RUNNING".to_owned(),
        ApplicationState::Unhealthy => "UNHEALTHY".to_owned(),
        ApplicationState::Stopping => "STOPPING".to_owned(),
        ApplicationState::Failed => "FAILED".to_owned(),
    }
}

async fn sync_application_route(state: &ApiState, application_id: &str) -> Result<(), ApiError> {
    let Some(router) = &state.app_router else {
        return Ok(());
    };
    if let Some(runtime) = state.supervisor.war_runtime(application_id).await {
        router
            .upsert_war_runtime(
                application_id,
                runtime.address,
                &runtime.context_path,
                runtime.token,
            )
            .map_err(|error| ApiError::Conflict(error.to_string()))?;
        verify_published_war_route(state, &runtime.context_path).await?;
        return Ok(());
    }
    router.remove_war_runtime(application_id);
    sync_jar_route(state, application_id).await
}

async fn sync_jar_route(state: &ApiState, application_id: &str) -> Result<(), ApiError> {
    let Some(router) = &state.app_router else {
        return Ok(());
    };
    let stored = load_application(state, application_id).await.ok();
    let Some(stored) = stored else {
        router.remove_jar_runtime(application_id);
        return Ok(());
    };
    if stored.config.artifact_type != "EXECUTABLE_JAR" {
        router.remove_jar_runtime(application_id);
        return Ok(());
    }
    let Some(address) = stored
        .backend_address
        .as_deref()
        .or(stored.config.backend_address.as_deref())
        .and_then(|value| value.parse::<std::net::SocketAddr>().ok())
    else {
        router.remove_jar_runtime(application_id);
        return Ok(());
    };
    if !state.config.proxy.backend_allowed(address.ip()) {
        return Err(ApiError::Validation {
            message: format!("backend address {address} is not in proxy.allowed_backend_cidrs"),
            details: Vec::new(),
        });
    }
    let live = state.supervisor.status(application_id).await.ok();
    let ready = live
        .as_ref()
        .is_some_and(|status| status.state == ApplicationState::Running)
        && jar_backend_ready(address).await;
    if ready {
        router
            .upsert_jar_runtime(
                application_id,
                address,
                &stored.config.context_path,
                &stored.config.health,
            )
            .map_err(|error| ApiError::Conflict(error.to_string()))?;
        verify_published_jar_route(state, application_id, &stored.config.context_path).await?;
    } else {
        router.remove_jar_runtime(application_id);
    }
    Ok(())
}

async fn jar_backend_ready(address: std::net::SocketAddr) -> bool {
    tokio::time::timeout(
        Duration::from_secs(1),
        tokio::net::TcpStream::connect(address),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .is_some()
}

async fn wait_for_jar_backend(state: &ApiState, application_id: &str, timeout: Duration) {
    let Ok(stored) = load_application(state, application_id).await else {
        return;
    };
    if stored.config.artifact_type != "EXECUTABLE_JAR" {
        return;
    }
    let Some(address) = stored
        .backend_address
        .as_deref()
        .or(stored.config.backend_address.as_deref())
        .and_then(|value| value.parse().ok())
    else {
        return;
    };
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        let running = state
            .supervisor
            .status(application_id)
            .await
            .ok()
            .is_some_and(|status| status.state == ApplicationState::Running);
        if running && jar_backend_ready(address).await {
            return;
        }
        if state
            .supervisor
            .status(application_id)
            .await
            .ok()
            .is_some_and(|status| {
                matches!(
                    status.state,
                    ApplicationState::Failed | ApplicationState::Stopped
                )
            })
        {
            return;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

async fn verify_published_jar_route(
    state: &ApiState,
    application_id: &str,
    context_path: &str,
) -> Result<(), ApiError> {
    let Some(router) = &state.app_router else {
        return Ok(());
    };
    let expected = format!("jar-{application_id}");
    let probe_path = if context_path.is_empty() {
        "/"
    } else {
        context_path
    };
    let matched = router
        .snapshot()
        .match_request(None, probe_path, &Method::GET);
    if matched.as_ref().map(|item| item.route_id.as_str()) != Some(expected.as_str()) {
        return Err(ApiError::Conflict(
            "published JAR route is missing from the application listener".to_owned(),
        ));
    }
    let Some(listen) = state.app_listen else {
        return Ok(());
    };
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last = String::from("no response");
    while Instant::now() < deadline {
        match public_http_get(listen, probe_path).await {
            Ok((status, body)) => {
                if !matches!(status, 0 | 502 | 503 | 504) {
                    return Ok(());
                }
                last = format!("status={status} body={body}");
            }
            Err(error) => last = error,
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(ApiError::Conflict(format!(
        "published JAR route was not reachable: {last}"
    )))
}

async fn reject_war_context_conflict(
    state: &ApiState,
    config: &yooz_core::ApplicationConfig,
) -> Result<(), ApiError> {
    if config.artifact_type != "WAR" {
        return Ok(());
    }
    let store = state.store.clone();
    let applications = db(move || store.all_applications()).await?;
    if applications.iter().any(|item| {
        item.config.id != config.id
            && item.config.context_path == config.context_path
            && (item.config.artifact_type == "WAR"
                || (item.config.artifact_type == "EXECUTABLE_JAR"
                    && item.backend_address.is_some()))
    }) {
        return Err(ApiError::Conflict(format!(
            "context path '{}' is already in use",
            config.context_path
        )));
    }
    Ok(())
}

async fn reject_jar_context_conflict(
    state: &ApiState,
    config: &yooz_core::ApplicationConfig,
) -> Result<(), ApiError> {
    if config.artifact_type != "EXECUTABLE_JAR" || config.backend_address.is_none() {
        return Ok(());
    }
    let store = state.store.clone();
    let applications = db(move || store.all_applications()).await?;
    if applications.iter().any(|item| {
        item.config.id != config.id
            && item.config.context_path == config.context_path
            && (item.config.artifact_type == "WAR"
                || (item.config.artifact_type == "EXECUTABLE_JAR"
                    && item.backend_address.is_some()))
    }) {
        return Err(ApiError::Conflict(format!(
            "context path '{}' is already in use",
            config.context_path
        )));
    }
    Ok(())
}

async fn remove_application_artifacts(
    state: &ApiState,
    deployments: &[crate::models::DeploymentResource],
) {
    let artifacts_root = PathBuf::from(&state.config.storage.artifacts_dir);
    for deployment in deployments {
        let path = PathBuf::from(&deployment.storage_path);
        if path.starts_with(&artifacts_root) {
            let _ = clear_readonly_and_remove(&path).await;
            if let Some(parent) = path.parent() {
                let _ = tokio::fs::remove_dir(parent).await;
            }
        }
    }
}

async fn verify_published_war_route(state: &ApiState, context_path: &str) -> Result<(), ApiError> {
    let Some(addr) = state.app_listen else {
        return Ok(());
    };
    let path = public_war_probe_path(context_path);
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut last = String::from("no response");
    while Instant::now() < deadline {
        match public_http_get(addr, &path).await {
            Ok((status, body)) => {
                let usable = if context_path == "/" {
                    status == 200
                } else {
                    !matches!(status, 0 | 401 | 502 | 503 | 504)
                };
                if usable {
                    return Ok(());
                }
                last = format!("status={status} body={body}");
            }
            Err(error) => last = error,
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    Err(ApiError::Conflict(format!(
        "published WAR route is not usable: {last}"
    )))
}

fn public_war_probe_path(context_path: &str) -> String {
    if context_path == "/" {
        "/__yooz/health".to_owned()
    } else {
        context_path.to_owned()
    }
}

async fn public_http_get(addr: std::net::SocketAddr, path: &str) -> Result<(u16, String), String> {
    let mut stream = tokio::time::timeout(Duration::from_secs(3), TcpStream::connect(addr))
        .await
        .map_err(|_| "connect timeout".to_owned())?
        .map_err(|error| format!("connect: {error}"))?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|error| format!("write: {error}"))?;
    let mut response = Vec::new();
    tokio::time::timeout(Duration::from_secs(3), stream.read_to_end(&mut response))
        .await
        .map_err(|_| "read timeout".to_owned())?
        .map_err(|error| format!("read: {error}"))?;
    let text = String::from_utf8_lossy(&response);
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
    Ok((status, body))
}

async fn validate_jar_path(path: &str) -> Result<(), ApiError> {
    let parsed = Path::new(path);
    if parsed
        .components()
        .any(|component| matches!(component, Component::ParentDir))
    {
        return Err(ApiError::Validation {
            message: "jar path must not contain parent directory segments".to_owned(),
            details: vec![crate::error::ErrorDetail {
                field: "jar".to_owned(),
                reason: "must not contain '..'".to_owned(),
            }],
        });
    }
    let metadata = tokio::fs::metadata(parsed)
        .await
        .map_err(|_| ApiError::Validation {
            message: format!("jar '{path}' was not found"),
            details: vec![crate::error::ErrorDetail {
                field: "jar".to_owned(),
                reason: "file must exist".to_owned(),
            }],
        })?;
    if !metadata.is_file() {
        return Err(ApiError::Validation {
            message: format!("jar '{path}' is not a file"),
            details: vec![crate::error::ErrorDetail {
                field: "jar".to_owned(),
                reason: "must be a file".to_owned(),
            }],
        });
    }
    Ok(())
}

async fn publish_event(
    state: &ApiState,
    event_type: &str,
    application_id: Option<String>,
    data: serde_json::Value,
) -> Result<(), ApiError> {
    let event = EventResource {
        event_id: format!("evt-{}", uuid::Uuid::new_v4()),
        r#type: event_type.to_owned(),
        timestamp: now_utc(),
        server_id: state.config.server.name.clone(),
        application_id,
        data,
    };
    let store = state.store.clone();
    let stored = event.clone();
    db(move || store.insert_event(&stored)).await?;
    state.events.publish(event);
    Ok(())
}

fn json_error(error: JsonRejection) -> ApiError {
    ApiError::Validation {
        message: "request body is not valid JSON for this endpoint".to_owned(),
        details: vec![crate::error::ErrorDetail {
            field: "body".to_owned(),
            reason: error.body_text(),
        }],
    }
}

fn query_error(error: QueryRejection) -> ApiError {
    ApiError::Validation {
        message: "query parameters are invalid".to_owned(),
        details: vec![crate::error::ErrorDetail {
            field: "query".to_owned(),
            reason: error.body_text(),
        }],
    }
}

fn page_of<T: Serialize>(items: Vec<T>, page: u32, size: u32, total: u64) -> Page<T> {
    let total_pages = if total == 0 {
        0
    } else {
        total.div_ceil(u64::from(size))
    };
    Page {
        items,
        page,
        size,
        total_items: total,
        total_pages,
    }
}

async fn db<T, F>(f: F) -> Result<T, ApiError>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, ApiError> + Send + 'static,
{
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|error| ApiError::Internal(error.to_string()))?
}

fn session_cookie(state: &ApiState, token: &str, max_age: u64) -> String {
    let mut cookie =
        format!("yooz_session={token}; HttpOnly; SameSite=Strict; Path=/; Max-Age={max_age}");
    if yooz_core::tls_configured(
        &state.config.server.management_tls_cert,
        &state.config.server.management_tls_key,
    ) {
        cookie.push_str("; Secure");
    }
    cookie
}
