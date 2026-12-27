//! HTTP/1.1 request handling for health checks and reverse proxying.

use std::convert::Infallible;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Instant;

use bytes::Bytes;
use http::header::{HeaderValue, CONTENT_LENGTH, CONTENT_TYPE, HOST};
use http::{Method, Request, Response, StatusCode};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use serde::Serialize;
use tokio::sync::Semaphore;
use tracing::{info, warn};

use crate::config::{LimitsConfig, ProxyConfig};
use crate::metrics::RequestMetrics;
use crate::proxy::{
    box_incoming, limit_body, prepare_forward_headers, GatewayBody, ProxyClient, ProxyError,
};
use crate::routing::{normalize_host, Router};

const REQUEST_ID_HEADER: &str = "x-request-id";
const MAX_REQUEST_ID_LEN: usize = 128;

/// Shared request-handling state. Routing snapshots are swapped atomically.
#[derive(Clone)]
pub struct HttpState {
    limits: LimitsConfig,
    proxy_config: ProxyConfig,
    request_slots: Arc<Semaphore>,
    router: Arc<Router>,
    client: ProxyClient,
    metrics: RequestMetrics,
}

impl HttpState {
    /// Create handler state from validated configuration.
    #[allow(dead_code)]
    pub fn new(limits: LimitsConfig, proxy_config: ProxyConfig, router: Arc<Router>) -> Self {
        Self::with_metrics(limits, proxy_config, router, RequestMetrics::new())
    }

    /// Create handler state that records into a shared metrics registry.
    pub fn with_metrics(
        limits: LimitsConfig,
        proxy_config: ProxyConfig,
        router: Arc<Router>,
        metrics: RequestMetrics,
    ) -> Self {
        let permits = limits.max_concurrent_requests as usize;
        let client = ProxyClient::new(&proxy_config);
        Self {
            limits,
            proxy_config,
            request_slots: Arc::new(Semaphore::new(permits)),
            router,
            client,
            metrics,
        }
    }

    /// Shared request metrics.
    #[allow(dead_code)]
    pub fn metrics(&self) -> RequestMetrics {
        self.metrics.clone()
    }
}

/// Handle one HTTP request without blocking the Tokio runtime.
pub async fn handle_request(
    state: HttpState,
    peer: SocketAddr,
    request: Request<Incoming>,
) -> Result<Response<GatewayBody>, Infallible> {
    let started = Instant::now();
    let request_id = resolve_request_id(request.headers().get(REQUEST_ID_HEADER));
    let method = request.method().clone();
    let path = request.uri().path().to_owned();

    let response = match state.request_slots.clone().try_acquire_owned() {
        Ok(_permit) => {
            match tokio::time::timeout(state.limits.request_timeout(), async {
                process_request(&state, peer, request, &request_id).await
            })
            .await
            {
                Ok(response) => response,
                Err(_) => error_response(
                    StatusCode::REQUEST_TIMEOUT,
                    "request_timeout",
                    "request timed out",
                    &request_id,
                ),
            }
        }
        Err(_) => error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "too_many_requests",
            "server is at its concurrent request limit",
            &request_id,
        ),
    };

    info!(
        request_id = %request_id,
        method = %method,
        path = %path,
        status = response.status().as_u16(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "request completed"
    );
    state
        .metrics
        .record(response.status().as_u16(), started.elapsed());

    Ok(response)
}

async fn process_request(
    state: &HttpState,
    peer: SocketAddr,
    request: Request<Incoming>,
    request_id: &str,
) -> Response<GatewayBody> {
    let (mut parts, body) = request.into_parts();
    if parts.uri.path() == "/health" {
        if let Some(length) = content_length(&parts.headers) {
            if length > state.limits.max_request_body_bytes {
                return error_response(
                    StatusCode::PAYLOAD_TOO_LARGE,
                    "payload_too_large",
                    "request body exceeds the configured limit",
                    request_id,
                );
            }
        }
        return health_or_method(&parts.method, body, state, request_id).await;
    }

    let host = parts
        .headers
        .get(HOST)
        .and_then(|value| value.to_str().ok())
        .map(normalize_host);
    let Some(matched) =
        state
            .router
            .match_request(host.as_deref(), parts.uri.path(), &parts.method)
    else {
        if drain_body(body, state.limits.max_request_body_bytes)
            .await
            .is_err()
        {
            return error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "request body exceeds the configured limit",
                request_id,
            );
        }
        return error_response(
            StatusCode::NOT_FOUND,
            "not_found",
            "resource not found",
            request_id,
        );
    };

    if !state.router.is_healthy(&matched.backend_id) {
        if drain_body(body, state.limits.max_request_body_bytes)
            .await
            .is_err()
        {
            return error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "request body exceeds the configured limit",
                request_id,
            );
        }
        return error_response(
            StatusCode::SERVICE_UNAVAILABLE,
            "backend_unavailable",
            "no healthy backend is available",
            request_id,
        );
    }

    let body_limit = matched
        .max_request_body_bytes
        .unwrap_or(state.limits.max_request_body_bytes);
    if let Some(length) = content_length(&parts.headers) {
        if length > body_limit {
            return error_response(
                StatusCode::PAYLOAD_TOO_LARGE,
                "payload_too_large",
                "request body exceeds the configured limit",
                request_id,
            );
        }
    }

    let trust_forwarded = state.proxy_config.peer_is_trusted(peer.ip());
    prepare_forward_headers(&mut parts.headers, peer, request_id, trust_forwarded);
    let exceeded = Arc::new(AtomicBool::new(false));
    let outbound = Request::from_parts(
        parts,
        limit_body(box_incoming(body), body_limit, Arc::clone(&exceeded)),
    );
    let timeout = matched
        .timeout
        .unwrap_or_else(|| state.limits.request_timeout());

    match state.client.forward(outbound, &matched, timeout).await {
        Ok(mut response) => {
            strip_response_hop_by_hop(response.headers_mut());
            if let Ok(value) = HeaderValue::from_str(request_id) {
                response.headers_mut().insert(REQUEST_ID_HEADER, value);
            }
            response
        }
        Err(_) if exceeded.load(Ordering::Relaxed) => error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "request body exceeds the configured limit",
            request_id,
        ),
        Err(ProxyError::Timeout) => error_response(
            StatusCode::GATEWAY_TIMEOUT,
            "backend_timeout",
            "backend request timed out",
            request_id,
        ),
        Err(_) => {
            warn!(
                request_id,
                backend = %matched.backend_id,
                healthy = state.router.is_healthy(&matched.backend_id),
                "backend request failed"
            );
            error_response(
                StatusCode::BAD_GATEWAY,
                "backend_error",
                "backend request failed",
                request_id,
            )
        }
    }
}

async fn health_or_method(
    method: &Method,
    body: Incoming,
    state: &HttpState,
    request_id: &str,
) -> Response<GatewayBody> {
    if drain_body(body, state.limits.max_request_body_bytes)
        .await
        .is_err()
    {
        return error_response(
            StatusCode::PAYLOAD_TOO_LARGE,
            "payload_too_large",
            "request body exceeds the configured limit",
            request_id,
        );
    }
    match *method {
        Method::GET => health_response(request_id),
        Method::HEAD => {
            let mut response = health_response(request_id);
            *response.body_mut() = Full::new(Bytes::new())
                .map_err(|never| match never {})
                .boxed();
            response
        }
        _ => error_response(
            StatusCode::METHOD_NOT_ALLOWED,
            "method_not_allowed",
            "method is not allowed for this resource",
            request_id,
        ),
    }
}

async fn drain_body(body: Incoming, limit: u64) -> Result<(), ()> {
    let mut body = body;
    let mut seen = 0_u64;
    while let Some(frame) = body.frame().await {
        let frame = frame.map_err(|_| ())?;
        if let Some(data) = frame.data_ref() {
            seen = seen.saturating_add(data.len() as u64);
            if seen > limit {
                return Err(());
            }
        }
    }
    Ok(())
}

fn content_length(headers: &http::HeaderMap) -> Option<u64> {
    headers
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
}

fn health_response(request_id: &str) -> Response<GatewayBody> {
    json_response(StatusCode::OK, &HealthBody { status: "ok" }, request_id)
}

fn error_response(
    status: StatusCode,
    code: &str,
    message: &str,
    request_id: &str,
) -> Response<GatewayBody> {
    json_response(
        status,
        &ErrorEnvelope {
            error: ErrorBody {
                code,
                message,
                request_id,
            },
        },
        request_id,
    )
}

fn json_response<T: Serialize>(
    status: StatusCode,
    payload: &T,
    request_id: &str,
) -> Response<GatewayBody> {
    let body = serde_json::to_vec(payload).unwrap_or_else(|_| {
        br#"{"error":{"code":"internal_error","message":"failed to encode response"}}"#.to_vec()
    });
    let mut response = Response::new(
        Full::new(Bytes::from(body))
            .map_err(|never| match never {})
            .boxed(),
    );
    *response.status_mut() = status;
    response
        .headers_mut()
        .insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    if let Ok(value) = HeaderValue::from_str(request_id) {
        response.headers_mut().insert(REQUEST_ID_HEADER, value);
    }
    response
}

fn strip_response_hop_by_hop(headers: &mut http::HeaderMap) {
    headers.remove("connection");
    headers.remove("keep-alive");
    headers.remove("proxy-connection");
    headers.remove("transfer-encoding");
}

fn resolve_request_id(header: Option<&HeaderValue>) -> String {
    header
        .and_then(|value| value.to_str().ok())
        .filter(|value| is_valid_request_id(value))
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string())
}

fn is_valid_request_id(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= MAX_REQUEST_ID_LEN
        && value
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

#[derive(Serialize)]
struct HealthBody {
    status: &'static str,
}

#[derive(Serialize)]
struct ErrorEnvelope<'a> {
    error: ErrorBody<'a>,
}

#[derive(Serialize)]
struct ErrorBody<'a> {
    code: &'a str,
    message: &'a str,
    request_id: &'a str,
}

#[cfg(test)]
mod tests {
    use super::{is_valid_request_id, resolve_request_id};
    use http::HeaderValue;

    #[test]
    fn generates_request_id_when_header_missing() {
        let request_id = resolve_request_id(None);
        assert!(is_valid_request_id(&request_id));
    }

    #[test]
    fn reuses_valid_incoming_request_id() {
        let header = HeaderValue::from_static("abc-123");
        assert_eq!(resolve_request_id(Some(&header)), "abc-123");
    }

    #[test]
    fn rejects_unsafe_request_id() {
        let header = HeaderValue::from_static("bad id");
        let request_id = resolve_request_id(Some(&header));
        assert_ne!(request_id, "bad id");
        assert!(is_valid_request_id(&request_id));
    }
}
