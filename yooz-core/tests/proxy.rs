//! Integration tests for Phase 2 routing and reverse proxying.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::watch;
use yooz_core::{AppConfig, BoundServer};

struct TestServer {
    addr: SocketAddr,
    router: Arc<yooz_core::Router>,
    shutdown: watch::Sender<bool>,
    task: tokio::task::JoinHandle<Result<(), yooz_core::ServerError>>,
}

impl TestServer {
    async fn start(config: AppConfig) -> Self {
        let server = BoundServer::bind(config).await.expect("bind test server");
        let addr = server.local_addr();
        let router = server.router();
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(async move { server.run(shutdown_rx).await });
        wait_until_ready(addr).await;
        Self {
            addr,
            router,
            shutdown: shutdown_tx,
            task,
        }
    }

    async fn stop(self) {
        let _ = self.shutdown.send(true);
        tokio::time::timeout(Duration::from_secs(5), self.task)
            .await
            .expect("server stopped before timeout")
            .expect("server task")
            .expect("server run");
    }
}

struct MockBackend {
    addr: SocketAddr,
    hits: Arc<AtomicUsize>,
    last_forwarded_for: Arc<std::sync::Mutex<Option<String>>>,
    shutdown: watch::Sender<bool>,
}

#[derive(Clone, Copy)]
enum BackendHandler {
    Echo,
    Stream,
    Hang,
    Drop,
}

impl MockBackend {
    async fn start(handler: BackendHandler) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind backend");
        let addr = listener.local_addr().expect("backend addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let last_forwarded_for = Arc::new(std::sync::Mutex::new(None));
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let hits_clone = Arc::clone(&hits);
        let forwarded_clone = Arc::clone(&last_forwarded_for);
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    changed = shutdown_rx.changed() => {
                        if changed.is_err() || *shutdown_rx.borrow() {
                            break;
                        }
                    }
                    accepted = listener.accept() => {
                        let Ok((stream, _)) = accepted else { break };
                        let hits = Arc::clone(&hits_clone);
                        let forwarded = Arc::clone(&forwarded_clone);
                        tokio::spawn(async move {
                            handle_backend_connection(stream, hits, forwarded, handler).await;
                        });
                    }
                }
            }
        });
        wait_until_ready(addr).await;
        Self {
            addr,
            hits,
            last_forwarded_for,
            shutdown: shutdown_tx,
        }
    }

    async fn stop(self) {
        let _ = self.shutdown.send(true);
    }
}

async fn handle_backend_connection(
    mut stream: TcpStream,
    hits: Arc<AtomicUsize>,
    last_forwarded_for: Arc<std::sync::Mutex<Option<String>>>,
    handler: BackendHandler,
) {
    let Some(request) = read_http_request(&mut stream).await else {
        return;
    };
    hits.fetch_add(1, Ordering::SeqCst);
    if let Some(value) = request.header("x-forwarded-for") {
        *last_forwarded_for
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = Some(value.to_owned());
    }

    match handler {
        BackendHandler::Echo => {
            let payload = format!(
                "{}|{}|{}",
                request.path,
                request.header("host").unwrap_or_default(),
                String::from_utf8_lossy(&request.body)
            );
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
                payload.len()
            );
            let _ = stream.write_all(response.as_bytes()).await;
        }
        BackendHandler::Stream => {
            let _ = stream
                .write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n",
                )
                .await;
            let _ = stream.write_all(b"9\r\nchunk-one\r\n").await;
            let _ = stream.flush().await;
            tokio::time::sleep(Duration::from_millis(50)).await;
            let _ = stream.write_all(b"9\r\nchunk-two\r\n0\r\n\r\n").await;
        }
        BackendHandler::Hang => {
            tokio::time::sleep(Duration::from_secs(30)).await;
        }
        BackendHandler::Drop => {}
    }
}

struct ParsedRequest {
    path: String,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl ParsedRequest {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

async fn read_http_request(stream: &mut TcpStream) -> Option<ParsedRequest> {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 1024];
    loop {
        let read = stream.read(&mut chunk).await.ok()?;
        if read == 0 {
            return None;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(header_end) = find_header_end(&buffer) {
            let header_text = String::from_utf8_lossy(&buffer[..header_end]).into_owned();
            let mut lines = header_text.split("\r\n");
            let request_line = lines.next()?;
            let path = request_line.split_whitespace().nth(1)?.to_owned();
            let mut headers = Vec::new();
            let mut content_length = 0_usize;
            for line in lines {
                if let Some((name, value)) = line.split_once(':') {
                    let name = name.trim().to_owned();
                    let value = value.trim().to_owned();
                    if name.eq_ignore_ascii_case("content-length") {
                        content_length = value.parse().unwrap_or(0);
                    }
                    headers.push((name, value));
                }
            }
            let mut body = buffer[header_end + 4..].to_vec();
            while body.len() < content_length {
                let read = stream.read(&mut chunk).await.ok()?;
                if read == 0 {
                    break;
                }
                body.extend_from_slice(&chunk[..read]);
            }
            body.truncate(content_length);
            return Some(ParsedRequest {
                path,
                headers,
                body,
            });
        }
        if buffer.len() > 16 * 1024 {
            return None;
        }
    }
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

fn proxy_config(backend: SocketAddr, extra_route: &str) -> AppConfig {
    AppConfig::parse(&format!(
        r#"
        [server]
        name = "yooz-proxy-test"
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5

        [limits]
        max_connections = 16
        max_concurrent_requests = 8
        max_request_body_bytes = 64
        max_header_bytes = 4096
        max_header_count = 32
        request_timeout_seconds = 5
        idle_timeout_seconds = 5

        [proxy]
        preserve_host = true
        trust_forwarded_headers = false
        connect_timeout_seconds = 1
        pool_idle_timeout_seconds = 5
        read_timeout_seconds = 2

        [[backends]]
        id = "app"
        address = "{backend}"

        [[routes]]
        id = "app"
        path_prefix = "/"
        backend = "app"
        {extra_route}
        "#
    ))
    .expect("proxy config")
}

async fn wait_until_ready(addr: SocketAddr) {
    for _ in 0..50 {
        if TcpStream::connect(addr).await.is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("listener did not start on {addr}");
}

async fn send_request(
    addr: SocketAddr,
    method: Method,
    path: &str,
    body: Option<&[u8]>,
    headers: &[(&str, String)],
) -> (StatusCode, Vec<u8>, http::HeaderMap) {
    let stream = TcpStream::connect(addr).await.expect("connect");
    let io = TokioIo::new(stream);
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .expect("handshake");
    tokio::spawn(async move {
        let _ = connection.await;
    });

    let mut builder = Request::builder().method(method).uri(path);
    {
        let headers_mut = builder.headers_mut().expect("headers");
        headers_mut.insert(
            http::header::HOST,
            "app.example.local".parse().expect("host"),
        );
        for (name, value) in headers {
            headers_mut.insert(
                http::HeaderName::from_bytes(name.as_bytes()).expect("header name"),
                value.parse().expect("header value"),
            );
        }
    }

    let request_body = match body {
        Some(bytes) => Full::new(Bytes::from(bytes.to_vec())),
        None => Full::new(Bytes::new()),
    };
    let request = builder.body(request_body).expect("request");
    let response = sender.send_request(request).await.expect("send request");
    let status = response.status();
    let headers = response.headers().clone();
    let collected = response
        .into_body()
        .collect()
        .await
        .expect("read body")
        .to_bytes()
        .to_vec();
    (status, collected, headers)
}

#[tokio::test]
async fn proxies_request_to_configured_backend() {
    let backend = MockBackend::start(BackendHandler::Echo).await;
    let server = TestServer::start(proxy_config(backend.addr, "")).await;

    let (status, body, headers) = send_request(server.addr, Method::GET, "/hello", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(String::from_utf8_lossy(&body), "/hello|app.example.local|");
    assert!(headers.get("x-request-id").is_some());
    assert_eq!(backend.hits.load(Ordering::SeqCst), 1);

    let (health, _, _) = send_request(server.addr, Method::GET, "/health", None, &[]).await;
    assert_eq!(health, StatusCode::OK);

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn streams_response_body_from_backend() {
    let backend = MockBackend::start(BackendHandler::Stream).await;
    let server = TestServer::start(proxy_config(backend.addr, "")).await;

    let (status, body, _) = send_request(server.addr, Method::GET, "/stream", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body, b"chunk-onechunk-two");

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn streams_request_body_to_backend() {
    let backend = MockBackend::start(BackendHandler::Echo).await;
    let server = TestServer::start(proxy_config(backend.addr, "")).await;

    let (status, body, _) = send_request(
        server.addr,
        Method::POST,
        "/echo",
        Some(b"payload"),
        &[("content-type", "text/plain".to_owned())],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        String::from_utf8_lossy(&body),
        "/echo|app.example.local|payload"
    );

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn strips_untrusted_forwarded_headers() {
    let backend = MockBackend::start(BackendHandler::Echo).await;
    let server = TestServer::start(proxy_config(backend.addr, "")).await;

    let (status, _, _) = send_request(
        server.addr,
        Method::GET,
        "/fwd",
        None,
        &[("x-forwarded-for", "203.0.113.10".to_owned())],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let forwarded = backend
        .last_forwarded_for
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .expect("forwarded-for");
    assert_eq!(forwarded, "127.0.0.1");

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn trusts_forwarded_headers_from_configured_peers() {
    let backend = MockBackend::start(BackendHandler::Echo).await;
    let mut config = proxy_config(backend.addr, "");
    config.proxy.trust_forwarded_headers = true;
    config.proxy.trusted_proxies = vec!["127.0.0.1/32".to_owned()];
    let server = TestServer::start(config).await;

    let (status, _, _) = send_request(
        server.addr,
        Method::GET,
        "/fwd",
        None,
        &[("x-forwarded-for", "203.0.113.10".to_owned())],
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let forwarded = backend
        .last_forwarded_for
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
        .clone()
        .expect("forwarded-for");
    assert_eq!(forwarded, "203.0.113.10, 127.0.0.1");

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn failed_post_is_not_retried() {
    let backend = MockBackend::start(BackendHandler::Drop).await;
    let server = TestServer::start(proxy_config(backend.addr, "")).await;

    let (status, body, _) = send_request(
        server.addr,
        Method::POST,
        "/once",
        Some(b"create"),
        &[("content-type", "text/plain".to_owned())],
    )
    .await;
    assert_eq!(status, StatusCode::BAD_GATEWAY);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["error"]["code"], "backend_error");
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(backend.hits.load(Ordering::SeqCst), 1);
    assert!(server.router.is_healthy("app"));

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn request_timeout_returns_408() {
    let backend = MockBackend::start(BackendHandler::Hang).await;
    let config = AppConfig::parse(&format!(
        r#"
        [server]
        name = "yooz-proxy-test"
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5

        [limits]
        max_connections = 16
        max_concurrent_requests = 8
        max_request_body_bytes = 64
        max_header_bytes = 4096
        max_header_count = 32
        request_timeout_seconds = 1
        idle_timeout_seconds = 5

        [proxy]
        preserve_host = true
        trust_forwarded_headers = false
        connect_timeout_seconds = 1
        pool_idle_timeout_seconds = 5
        read_timeout_seconds = 5

        [[backends]]
        id = "app"
        address = "{}"

        [[routes]]
        id = "app"
        path_prefix = "/"
        backend = "app"
        timeout_seconds = 5
        "#,
        backend.addr
    ))
    .expect("proxy config");
    let server = TestServer::start(config).await;
    let (status, body, _) = send_request(server.addr, Method::GET, "/slow", None, &[]).await;
    assert_eq!(status, StatusCode::REQUEST_TIMEOUT);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["error"]["code"], "request_timeout");

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn backend_timeout_returns_504() {
    let backend = MockBackend::start(BackendHandler::Hang).await;
    let server = TestServer::start(proxy_config(backend.addr, "timeout_seconds = 1")).await;

    let (status, body, _) = send_request(server.addr, Method::GET, "/slow", None, &[]).await;
    assert_eq!(status, StatusCode::GATEWAY_TIMEOUT);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["error"]["code"], "backend_timeout");

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn invalid_reload_keeps_active_routes() {
    let first = MockBackend::start(BackendHandler::Echo).await;
    let second = MockBackend::start(BackendHandler::Echo).await;
    let server = TestServer::start(proxy_config(first.addr, "")).await;

    let (status, body, _) = send_request(server.addr, Method::GET, "/one", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&body).starts_with("/one|"));
    assert_eq!(first.hits.load(Ordering::SeqCst), 1);

    let reloaded = proxy_config(second.addr, "");
    server.router.try_reload(&reloaded).expect("valid reload");
    let (status, _, _) = send_request(server.addr, Method::GET, "/two", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second.hits.load(Ordering::SeqCst), 1);
    assert_eq!(first.hits.load(Ordering::SeqCst), 1);

    let mut invalid = reloaded.clone();
    invalid.routes[0].backend = "missing".to_owned();
    assert!(server.router.try_reload(&invalid).is_err());
    let (status, _, _) = send_request(server.addr, Method::GET, "/three", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(second.hits.load(Ordering::SeqCst), 2);

    server.stop().await;
    first.stop().await;
    second.stop().await;
}

#[tokio::test]
async fn oversized_proxied_body_is_rejected() {
    let backend = MockBackend::start(BackendHandler::Echo).await;
    let server = TestServer::start(proxy_config(backend.addr, "")).await;
    let body = vec![b'x'; 128];
    let (status, response, _) = send_request(
        server.addr,
        Method::POST,
        "/big",
        Some(&body),
        &[("content-type", "text/plain".to_owned())],
    )
    .await;
    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let json: serde_json::Value = serde_json::from_slice(&response).expect("json");
    assert_eq!(json["error"]["code"], "payload_too_large");
    assert_eq!(backend.hits.load(Ordering::SeqCst), 0);

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn unmatched_path_without_catch_all_returns_404() {
    let backend = MockBackend::start(BackendHandler::Echo).await;
    let config = AppConfig::parse(&format!(
        r#"
        [server]
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5

        [limits]
        max_request_body_bytes = 64
        request_timeout_seconds = 2
        idle_timeout_seconds = 5

        [[backends]]
        id = "app"
        address = "{}"

        [[routes]]
        id = "api"
        path_prefix = "/api"
        backend = "app"
        "#,
        backend.addr
    ))
    .expect("config");
    let server = TestServer::start(config).await;
    let (status, body, _) = send_request(server.addr, Method::GET, "/missing", None, &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["error"]["code"], "not_found");
    assert_eq!(backend.hits.load(Ordering::SeqCst), 0);

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn strip_prefix_rewrites_upstream_path() {
    let backend = MockBackend::start(BackendHandler::Echo).await;
    let config = AppConfig::parse(&format!(
        r#"
        [server]
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5

        [limits]
        request_timeout_seconds = 5
        idle_timeout_seconds = 5

        [[backends]]
        id = "app"
        address = "{}"

        [[routes]]
        id = "api"
        path_prefix = "/api"
        backend = "app"
        strip_prefix = true
        "#,
        backend.addr
    ))
    .expect("config");
    let server = TestServer::start(config).await;
    let (status, body, _) = send_request(server.addr, Method::GET, "/api/users", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(
        String::from_utf8_lossy(&body).starts_with("/users|"),
        "unexpected upstream path: {}",
        String::from_utf8_lossy(&body)
    );

    server.stop().await;
    backend.stop().await;
}
