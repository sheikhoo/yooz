//! Streaming HTTP/1.1 reverse proxy with pooled backend connections.

use std::error::Error;
use std::future::Future;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use http::header::{HeaderMap, HeaderName, HeaderValue, HOST};
use http::{Request, Response, Uri};
use http_body::{Body, Frame};
use http_body_util::BodyExt;
use hyper::body::Incoming;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::Client;
use hyper_util::rt::{TokioExecutor, TokioTimer};
use tokio::time::Sleep;

use crate::config::ProxyConfig;
use crate::routing::RouteMatch;

/// Boxed body used by local responses and proxied streams.
pub type GatewayBody = http_body_util::combinators::BoxBody<Bytes, Box<dyn Error + Send + Sync>>;

/// HTTP client with connection pooling.
#[derive(Clone)]
pub struct ProxyClient {
    client: Client<HttpConnector, GatewayBody>,
    preserve_host: bool,
    read_timeout: Duration,
}

/// Failure while proxying to a backend.
#[derive(Debug, thiserror::Error)]
pub enum ProxyError {
    /// The backend could not be reached before the connect timeout.
    #[error("backend connect failed")]
    Connect,
    /// The proxied request exceeded its timeout.
    #[error("backend request timed out")]
    Timeout,
    /// The outbound request could not be constructed.
    #[error("invalid proxy request")]
    InvalidRequest,
}

impl ProxyClient {
    /// Create a pooled HTTP client from proxy settings.
    pub fn new(config: &ProxyConfig) -> Self {
        let mut connector = HttpConnector::new();
        connector.set_connect_timeout(Some(config.connect_timeout()));
        connector.set_nodelay(true);
        connector.enforce_http(true);
        let client = Client::builder(TokioExecutor::new())
            .pool_timer(TokioTimer::new())
            .pool_idle_timeout(config.pool_idle_timeout())
            .build(connector);
        Self {
            client,
            preserve_host: config.preserve_host,
            read_timeout: config.read_timeout(),
        }
    }

    /// Forward a request to the matched backend and stream the response.
    ///
    /// The request is sent once. Failed attempts are not retried.
    pub async fn forward(
        &self,
        request: Request<GatewayBody>,
        matched: &RouteMatch,
        timeout: Duration,
    ) -> Result<Response<GatewayBody>, ProxyError> {
        let outbound = build_outbound_request(request, matched, self.preserve_host)?;
        let header_timeout = timeout.min(self.read_timeout);
        match tokio::time::timeout(header_timeout, self.client.request(outbound)).await {
            Ok(Ok(response)) => {
                let read_timeout = self.read_timeout;
                Ok(response.map(move |body| {
                    timeout_body(
                        body.map_err(|error| Box::new(error) as Box<dyn Error + Send + Sync>)
                            .boxed(),
                        read_timeout,
                    )
                }))
            }
            Ok(Err(_)) => Err(ProxyError::Connect),
            Err(_) => Err(ProxyError::Timeout),
        }
    }
}

/// Prepare inbound headers for proxying.
pub fn prepare_forward_headers(
    headers: &mut HeaderMap,
    peer: SocketAddr,
    request_id: &str,
    trust_forwarded: bool,
) {
    strip_hop_by_hop(headers);
    headers.remove("x-yooz-runtime-token");
    headers.remove("x-yooz-runtime-protocol");
    if !trust_forwarded {
        headers.remove("forwarded");
        headers.remove("x-forwarded-for");
        headers.remove("x-forwarded-proto");
        headers.remove("x-forwarded-host");
        headers.remove("x-forwarded-port");
    }

    let forwarded_for = if trust_forwarded {
        headers
            .get("x-forwarded-for")
            .and_then(|value| value.to_str().ok())
            .map(|existing| format!("{existing}, {}", peer.ip()))
            .unwrap_or_else(|| peer.ip().to_string())
    } else {
        peer.ip().to_string()
    };
    if let Ok(value) = HeaderValue::from_str(&forwarded_for) {
        headers.insert("x-forwarded-for", value);
    }
    headers.insert("x-forwarded-proto", HeaderValue::from_static("http"));
    if let Some(host) = headers.get(HOST).cloned() {
        headers.insert("x-forwarded-host", host);
    }
    if let Ok(value) = HeaderValue::from_str(request_id) {
        headers.insert("x-request-id", value);
    }
}

/// Convert an incoming body into a boxed gateway body.
pub fn box_incoming(body: Incoming) -> GatewayBody {
    body.map_err(|error| Box::new(error) as Box<dyn Error + Send + Sync>)
        .boxed()
}

/// Enforce a streaming request-body limit.
pub fn limit_body(body: GatewayBody, limit: u64, exceeded: Arc<AtomicBool>) -> GatewayBody {
    LimitedBody {
        inner: body,
        seen: 0,
        limit,
        exceeded,
    }
    .boxed()
}

/// Apply an idle read timeout to a streamed body.
pub fn timeout_body(body: GatewayBody, idle: Duration) -> GatewayBody {
    IdleTimeoutBody {
        inner: body,
        idle,
        sleep: None,
    }
    .boxed()
}

fn build_outbound_request(
    request: Request<GatewayBody>,
    matched: &RouteMatch,
    preserve_host: bool,
) -> Result<Request<GatewayBody>, ProxyError> {
    let (mut parts, body) = request.into_parts();
    let path_and_query = match parts.uri.query() {
        Some(query) => format!("{}?{query}", matched.upstream_path),
        None => matched.upstream_path.clone(),
    };
    let uri = format!("http://{}{path_and_query}", matched.backend_address)
        .parse::<Uri>()
        .map_err(|_| ProxyError::InvalidRequest)?;
    parts.uri = uri;
    parts.headers.remove("x-yooz-runtime-token");
    parts.headers.remove("x-yooz-runtime-protocol");
    if let Some(token) = &matched.runtime_token {
        parts
            .headers
            .insert("x-yooz-runtime-protocol", HeaderValue::from_static("1"));
        parts.headers.insert(
            "x-yooz-runtime-token",
            HeaderValue::from_str(token).map_err(|_| ProxyError::InvalidRequest)?,
        );
    }
    if !preserve_host {
        parts.headers.remove(HOST);
        let host = matched.backend_address.to_string();
        parts.headers.insert(
            HOST,
            HeaderValue::from_str(&host).map_err(|_| ProxyError::InvalidRequest)?,
        );
    }
    Ok(Request::from_parts(parts, body))
}

fn strip_hop_by_hop(headers: &mut HeaderMap) {
    const HOP_BY_HOP: [&str; 8] = [
        "connection",
        "keep-alive",
        "proxy-authenticate",
        "proxy-authorization",
        "proxy-connection",
        "te",
        "trailer",
        "transfer-encoding",
    ];
    if let Some(connection) = headers.get("connection").cloned() {
        if let Ok(value) = connection.to_str() {
            for name in value.split(',') {
                if let Ok(header) = HeaderName::from_bytes(name.trim().as_bytes()) {
                    headers.remove(header);
                }
            }
        }
    }
    for name in HOP_BY_HOP {
        headers.remove(name);
    }
    headers.remove("upgrade");
}

struct LimitedBody {
    inner: GatewayBody,
    seen: u64,
    limit: u64,
    exceeded: Arc<AtomicBool>,
}

impl Body for LimitedBody {
    type Data = Bytes;
    type Error = Box<dyn Error + Send + Sync>;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match Pin::new(&mut self.inner).poll_frame(cx) {
            Poll::Ready(Some(Ok(frame))) => {
                if let Some(data) = frame.data_ref() {
                    self.seen = self.seen.saturating_add(data.len() as u64);
                    if self.seen > self.limit {
                        self.exceeded.store(true, Ordering::Relaxed);
                        return Poll::Ready(Some(Err(
                            "request body exceeds the configured limit".into()
                        )));
                    }
                }
                Poll::Ready(Some(Ok(frame)))
            }
            other => other,
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.inner.size_hint()
    }
}

struct IdleTimeoutBody {
    inner: GatewayBody,
    idle: Duration,
    sleep: Option<Pin<Box<Sleep>>>,
}

impl Body for IdleTimeoutBody {
    type Data = Bytes;
    type Error = Box<dyn Error + Send + Sync>;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Self::Data>, Self::Error>>> {
        match Pin::new(&mut self.inner).poll_frame(cx) {
            Poll::Pending => {
                if self.sleep.is_none() {
                    self.sleep = Some(Box::pin(tokio::time::sleep(self.idle)));
                }
                if let Some(sleep) = self.sleep.as_mut() {
                    if sleep.as_mut().poll(cx).is_ready() {
                        return Poll::Ready(Some(Err("backend idle timeout".into())));
                    }
                }
                Poll::Pending
            }
            other => {
                self.sleep = None;
                other
            }
        }
    }

    fn is_end_stream(&self) -> bool {
        self.inner.is_end_stream()
    }

    fn size_hint(&self) -> http_body::SizeHint {
        self.inner.size_hint()
    }
}
