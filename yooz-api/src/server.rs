//! Management API listener with optional TLS.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{DefaultBodyLimit, State};
use axum::http::{header, HeaderValue, Method, Request, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::TcpListener;
use tokio::sync::{watch, OwnedSemaphorePermit, Semaphore};
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tracing::{info, warn};
use yooz_core::{load_acceptor, tls_configured, AppConfig, LimitsConfig, RequestMetrics};
use yooz_manager::Supervisor;

use crate::error::ApiError;
use crate::events::EventBus;
use crate::guard::{auth_middleware, LoginLimiter};
use crate::routes::{self, ApiState};
use crate::store::Store;

const JSON_BODY_HEADROOM_BYTES: u64 = 1024 * 1024;

tokio::task_local! {
    static REQUEST_ID: String;
}

/// Return the current request identifier, if the handler is inside a request.
pub fn current_request_id() -> String {
    REQUEST_ID
        .try_with(Clone::clone)
        .unwrap_or_else(|_| format!("req-{}", uuid::Uuid::new_v4()))
}

/// Bound management listener ready to serve `/api/v1`.
pub struct BoundManagement {
    local_addr: SocketAddr,
    listener: TcpListener,
    state: ApiState,
    tls: Option<TlsAcceptor>,
    limits: LimitsConfig,
    shutdown_timeout: Duration,
}

impl BoundManagement {
    /// Bind the configured management listener.
    pub async fn bind(
        config: AppConfig,
        supervisor: Supervisor,
        store: Store,
    ) -> Result<Self, ApiError> {
        Self::bind_with_metrics(config, supervisor, store, RequestMetrics::new()).await
    }

    /// Bind the management listener and publish WAR routes onto the application router.
    pub async fn bind_with_router(
        config: AppConfig,
        supervisor: Supervisor,
        store: Store,
        request_metrics: RequestMetrics,
        app_router: Arc<yooz_core::Router>,
        app_listen: SocketAddr,
    ) -> Result<Self, ApiError> {
        supervisor.attach_router(Arc::clone(&app_router)).await;
        let mut bound = Self::bind_with_metrics(config, supervisor, store, request_metrics).await?;
        bound.state.app_router = Some(app_router);
        bound.state.app_listen = Some(app_listen);
        Ok(bound)
    }

    /// Bind the management listener and share application request metrics.
    pub async fn bind_with_metrics(
        config: AppConfig,
        supervisor: Supervisor,
        store: Store,
        request_metrics: RequestMetrics,
    ) -> Result<Self, ApiError> {
        yooz_core::install_crypto_provider();
        supervisor
            .set_extract_limits(config.storage.extract_limits())
            .await;
        supervisor.set_isolation(config.isolation.clone()).await;
        supervisor
            .set_probe_access(yooz_manager::ProbeAccess {
                allow_private: config.health.allow_private_application_probes,
                allowed_cidrs: config.proxy.allowed_backend_cidrs.clone(),
            })
            .await;
        let address = config
            .management_bind_address()
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        let listener = TcpListener::bind(address)
            .await
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        let local_addr = listener
            .local_addr()
            .map_err(|error| ApiError::Internal(error.to_string()))?;
        let tls = match (
            config.server.management_tls_cert.as_deref(),
            config.server.management_tls_key.as_deref(),
        ) {
            (Some(cert), Some(key))
                if tls_configured(
                    &config.server.management_tls_cert,
                    &config.server.management_tls_key,
                ) =>
            {
                Some(
                    load_acceptor(cert, key)
                        .map_err(|error| ApiError::Internal(error.to_string()))?,
                )
            }
            _ => None,
        };
        let limits = config.limits.clone();
        let shutdown_timeout = config.server.shutdown_timeout();
        Ok(Self {
            local_addr,
            listener,
            tls,
            limits,
            shutdown_timeout,
            state: ApiState {
                config: Arc::new(config),
                supervisor,
                store,
                events: EventBus::new(),
                started_at: Instant::now(),
                request_metrics,
                login_limiter: LoginLimiter::default(),
                app_router: None,
                app_listen: None,
            },
        })
    }

    /// Address actually bound by the management listener.
    pub fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    /// Serve until `shutdown` becomes true.
    pub async fn run(self, shutdown: watch::Receiver<bool>) -> Result<(), ApiError> {
        info!(
            address = %self.local_addr,
            tls = self.tls.is_some(),
            "management api listening"
        );
        let app = management_app(self.state);
        serve_management(
            self.listener,
            self.tls,
            app,
            self.limits,
            self.shutdown_timeout,
            shutdown,
        )
        .await
    }
}

fn management_app(state: ApiState) -> axum::Router {
    let upload_limit = state
        .config
        .storage
        .max_upload_bytes
        .saturating_add(JSON_BODY_HEADROOM_BYTES);
    routes::router(state.clone())
        .layer(DefaultBodyLimit::max(upload_limit as usize))
        .layer(middleware::from_fn_with_state(
            state.clone(),
            auth_middleware,
        ))
        .layer(middleware::from_fn(request_id_middleware))
        .layer(middleware::from_fn(security_headers_middleware))
        .layer(middleware::from_fn_with_state(state, cors_middleware))
}

async fn serve_management(
    listener: TcpListener,
    tls: Option<TlsAcceptor>,
    app: axum::Router,
    limits: LimitsConfig,
    shutdown_timeout: Duration,
    mut shutdown: watch::Receiver<bool>,
) -> Result<(), ApiError> {
    let connection_slots = Arc::new(Semaphore::new(limits.max_connections as usize));
    let mut connections = JoinSet::new();
    loop {
        tokio::select! {
            changed = shutdown.changed() => {
                if changed.is_err() || *shutdown.borrow() {
                    break;
                }
            }
            accepted = listener.accept() => {
                let (stream, peer) = accepted.map_err(|error| ApiError::Internal(error.to_string()))?;
                match connection_slots.clone().try_acquire_owned() {
                    Ok(permit) => {
                        let app = app.clone();
                        let limits = limits.clone();
                        let conn_shutdown = shutdown.clone();
                        let tls = tls.clone();
                        connections.spawn(async move {
                            serve_accepted(stream, peer, tls, app, limits, conn_shutdown, permit).await;
                        });
                    }
                    Err(_) => {
                        warn!(%peer, "dropping management connection because max_connections was reached");
                        drop(stream);
                    }
                }
            }
        }
        while connections.try_join_next().is_some() {}
    }
    drop(listener);
    let drain = async { while connections.join_next().await.is_some() {} };
    if tokio::time::timeout(shutdown_timeout, drain).await.is_err() {
        warn!(
            timeout_seconds = shutdown_timeout.as_secs(),
            "management shutdown timeout reached; aborting remaining connections"
        );
    }
    Ok(())
}

async fn serve_accepted(
    stream: tokio::net::TcpStream,
    peer: SocketAddr,
    tls: Option<TlsAcceptor>,
    app: axum::Router,
    limits: LimitsConfig,
    shutdown: watch::Receiver<bool>,
    _permit: OwnedSemaphorePermit,
) {
    if let Some(acceptor) = tls {
        match tokio::time::timeout(limits.idle_timeout(), acceptor.accept(stream)).await {
            Ok(Ok(tls_stream)) => {
                serve_http(tls_stream, peer, app, limits, shutdown).await;
            }
            Ok(Err(error)) => {
                warn!(%peer, error = %error, "management tls handshake failed");
            }
            Err(_) => {
                warn!(%peer, "management tls handshake timed out");
            }
        }
    } else {
        serve_http(stream, peer, app, limits, shutdown).await;
    }
}

async fn serve_http<S>(
    stream: S,
    peer: SocketAddr,
    app: axum::Router,
    limits: LimitsConfig,
    mut shutdown: watch::Receiver<bool>,
) where
    S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let io = TokioIo::new(stream);
    let request_timeout = limits.request_timeout();
    let service = service_fn(move |request: Request<hyper::body::Incoming>| {
        let mut app = app.clone();
        async move {
            match tokio::time::timeout(
                request_timeout,
                tower::Service::call(&mut app, request.map(Body::new)),
            )
            .await
            {
                Ok(Ok(response)) => Ok::<_, Infallible>(response),
                Ok(Err(error)) => match error {},
                Err(_) => Ok(timeout_response()),
            }
        }
    });
    let mut builder = http1::Builder::new();
    builder
        .keep_alive(true)
        .timer(TokioTimer::new())
        .header_read_timeout(limits.idle_timeout())
        .max_headers(limits.max_header_count as usize)
        .max_header_size(limits.max_header_bytes as usize)
        .max_buf_size((limits.max_header_bytes as usize).max(8192));
    let connection = builder.serve_connection(io, service);
    tokio::pin!(connection);
    tokio::select! {
        result = connection.as_mut() => {
            if let Err(error) = result {
                warn!(%peer, error = %error, "management connection closed");
            }
        }
        changed = shutdown.changed() => {
            if changed.is_ok() && *shutdown.borrow() {
                connection.as_mut().graceful_shutdown();
                if let Err(error) = connection.await {
                    warn!(%peer, error = %error, "management connection closed during shutdown");
                }
            }
        }
    }
}

fn timeout_response() -> Response {
    let mut response = Response::new(Body::from(
        r#"{"error":{"code":"timeout","message":"management request timed out"}}"#,
    ));
    *response.status_mut() = StatusCode::GATEWAY_TIMEOUT;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

/// Start the management API and return after shutdown.
pub async fn run_management_api(
    config: AppConfig,
    supervisor: Supervisor,
    store: Store,
    shutdown: watch::Receiver<bool>,
) -> Result<(), ApiError> {
    BoundManagement::bind(config, supervisor, store)
        .await?
        .run(shutdown)
        .await
}

async fn request_id_middleware(request: axum::extract::Request, next: Next) -> Response {
    let request_id = request
        .headers()
        .get("x-request-id")
        .and_then(|value| value.to_str().ok())
        .filter(|value| !value.is_empty() && value.len() <= 128)
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("req-{}", uuid::Uuid::new_v4()));
    REQUEST_ID
        .scope(request_id.clone(), async move {
            let mut response = next.run(request).await;
            if let Ok(value) = axum::http::HeaderValue::from_str(&request_id) {
                response.headers_mut().insert("x-request-id", value);
            }
            response
        })
        .await
}

async fn security_headers_middleware(request: axum::extract::Request, next: Next) -> Response {
    let api = request.uri().path().starts_with("/api/");
    let mut response = next.run(request).await;
    let headers = response.headers_mut();
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
    headers.insert(
        header::HeaderName::from_static("permissions-policy"),
        HeaderValue::from_static("camera=(), microphone=(), geolocation=()"),
    );
    if api {
        headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    }
    response
}

async fn cors_middleware(
    State(state): State<ApiState>,
    request: axum::extract::Request,
    next: Next,
) -> Response {
    let origin = request
        .headers()
        .get(header::ORIGIN)
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_allowed_origin(value, &state.config.server.console_origins))
        .map(ToOwned::to_owned);
    if request.method() == Method::OPTIONS {
        let mut response = StatusCode::NO_CONTENT.into_response();
        apply_cors_headers(response.headers_mut(), origin.as_deref());
        apply_security_headers(response.headers_mut());
        return response;
    }
    let mut response = next.run(request).await;
    apply_cors_headers(response.headers_mut(), origin.as_deref());
    response
}

fn apply_security_headers(headers: &mut axum::http::HeaderMap) {
    headers.insert(
        header::X_CONTENT_TYPE_OPTIONS,
        HeaderValue::from_static("nosniff"),
    );
    headers.insert(header::X_FRAME_OPTIONS, HeaderValue::from_static("DENY"));
    headers.insert(
        header::REFERRER_POLICY,
        HeaderValue::from_static("no-referrer"),
    );
}

fn apply_cors_headers(headers: &mut axum::http::HeaderMap, origin: Option<&str>) {
    let Some(origin) = origin else {
        return;
    };
    if let Ok(value) = HeaderValue::from_str(origin) {
        headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, value);
    }
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, DELETE, OPTIONS"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_HEADERS,
        HeaderValue::from_static("accept, authorization, content-type, x-request-id, x-yooz-csrf"),
    );
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_CREDENTIALS,
        HeaderValue::from_static("true"),
    );
    headers.insert(header::VARY, HeaderValue::from_static("Origin"));
}

fn is_allowed_origin(origin: &str, configured: &[String]) -> bool {
    is_loopback_origin(origin) || configured.iter().any(|allowed| allowed == origin)
}

fn is_loopback_origin(origin: &str) -> bool {
    let Some(rest) = origin
        .strip_prefix("http://")
        .or_else(|| origin.strip_prefix("https://"))
    else {
        return false;
    };
    if rest.contains('@') || rest.contains('/') {
        return false;
    }
    let host = if let Some(stripped) = rest.strip_prefix('[') {
        stripped.split(']').next().unwrap_or("")
    } else {
        rest.split(':').next().unwrap_or("")
    };
    host == "localhost" || host == "127.0.0.1" || host == "::1"
}
