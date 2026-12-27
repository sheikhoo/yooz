//! Integration tests for health-gated reverse proxying.

use std::net::SocketAddr;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{watch, Notify};
use yooz_core::{AppConfig, BackendHealthState, BoundServer};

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
    healthy: Arc<AtomicBool>,
    hold: Arc<Notify>,
    release: Arc<Notify>,
    shutdown: watch::Sender<bool>,
}

impl MockBackend {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind backend");
        let addr = listener.local_addr().expect("backend addr");
        let hits = Arc::new(AtomicUsize::new(0));
        let healthy = Arc::new(AtomicBool::new(true));
        let hold = Arc::new(Notify::new());
        let release = Arc::new(Notify::new());
        let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
        let hits_clone = Arc::clone(&hits);
        let healthy_clone = Arc::clone(&healthy);
        let hold_clone = Arc::clone(&hold);
        let release_clone = Arc::clone(&release);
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
                        let healthy = Arc::clone(&healthy_clone);
                        let hold = Arc::clone(&hold_clone);
                        let release = Arc::clone(&release_clone);
                        tokio::spawn(async move {
                            handle_backend_connection(stream, hits, healthy, hold, release).await;
                        });
                    }
                }
            }
        });
        wait_until_ready(addr).await;
        Self {
            addr,
            hits,
            healthy,
            hold,
            release,
            shutdown: shutdown_tx,
        }
    }

    fn set_healthy(&self, healthy: bool) {
        self.healthy.store(healthy, Ordering::SeqCst);
    }

    async fn stop(self) {
        let _ = self.shutdown.send(true);
    }
}

async fn handle_backend_connection(
    mut stream: TcpStream,
    hits: Arc<AtomicUsize>,
    healthy: Arc<AtomicBool>,
    hold: Arc<Notify>,
    release: Arc<Notify>,
) {
    let Some(request) = read_http_request(&mut stream).await else {
        return;
    };
    hits.fetch_add(1, Ordering::SeqCst);
    if request.path == "/hold" {
        hold.notify_one();
        release.notified().await;
    }
    if !healthy.load(Ordering::SeqCst) && request.path == "/health" {
        let _ = stream
            .write_all(b"HTTP/1.1 500 Internal Server Error\r\nContent-Length: 4\r\nConnection: close\r\n\r\nfail")
            .await;
        return;
    }
    if request.path == "/health" && healthy.load(Ordering::SeqCst) {
        let _ = stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
            .await;
        return;
    }
    let payload = format!("{}|ok", request.path);
    let response = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/plain\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = stream.write_all(response.as_bytes()).await;
}

struct ParsedRequest {
    path: String,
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
        if let Some(end) = buffer.windows(4).position(|window| window == b"\r\n\r\n") {
            let header = String::from_utf8_lossy(&buffer[..end]);
            let path = header
                .lines()
                .next()
                .and_then(|line| line.split_whitespace().nth(1))
                .unwrap_or("/")
                .to_owned();
            return Some(ParsedRequest { path });
        }
        if buffer.len() > 16 * 1024 {
            return None;
        }
    }
}

fn gated_config(backends: &str) -> AppConfig {
    AppConfig::parse(&format!(
        r#"
        [server]
        name = "yooz-health-gate"
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5

        [limits]
        max_connections = 16
        max_concurrent_requests = 8
        max_request_body_bytes = 1024
        max_header_bytes = 4096
        max_header_count = 32
        request_timeout_seconds = 15
        idle_timeout_seconds = 15

        [proxy]
        connect_timeout_seconds = 1
        pool_idle_timeout_seconds = 5
        read_timeout_seconds = 10

        {backends}
        "#
    ))
    .expect("health gate config")
}

fn one_backend(addr: SocketAddr, extra: &str) -> String {
    format!(
        r#"
        [[backends]]
        id = "app"
        address = "{addr}"

        [backends.health]
        enabled = true
        type = "http"
        path = "/health"
        interval_seconds = 1
        connect_timeout_seconds = 1
        timeout_seconds = 1
        unhealthy_threshold = 3
        healthy_threshold = 2
        {extra}

        [[routes]]
        id = "app"
        path_prefix = "/"
        backend = "app"
        "#
    )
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

async fn wait_for_state(router: &yooz_core::Router, backend: &str, state: BackendHealthState) {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
    while tokio::time::Instant::now() < deadline {
        if router.health_state(backend) == state {
            return;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!(
        "timed out waiting for {backend} to become {}",
        state.as_str()
    );
}

async fn send_request(addr: SocketAddr, path: &str) -> (StatusCode, Vec<u8>) {
    let stream = TcpStream::connect(addr).await.expect("connect");
    let io = TokioIo::new(stream);
    let (mut sender, connection) = hyper::client::conn::http1::handshake(io)
        .await
        .expect("handshake");
    tokio::spawn(async move {
        let _ = connection.await;
    });
    let request = Request::builder()
        .method(Method::GET)
        .uri(path)
        .header(http::header::HOST, "app.example.local")
        .body(Full::new(Bytes::new()))
        .expect("request");
    let response = sender.send_request(request).await.expect("send request");
    let status = response.status();
    let collected = response
        .into_body()
        .collect()
        .await
        .expect("read body")
        .to_bytes()
        .to_vec();
    (status, collected)
}

#[tokio::test]
async fn healthy_backend_receives_traffic() {
    let backend = MockBackend::start().await;
    let server = TestServer::start(gated_config(&one_backend(backend.addr, ""))).await;
    wait_for_state(&server.router, "app", BackendHealthState::Healthy).await;

    let (status, body) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(String::from_utf8_lossy(&body), "/hello|ok");
    assert!(backend.hits.load(Ordering::SeqCst) >= 1);

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn unhealthy_backend_receives_no_new_traffic() {
    let backend = MockBackend::start().await;
    let server = TestServer::start(gated_config(&one_backend(backend.addr, ""))).await;
    wait_for_state(&server.router, "app", BackendHealthState::Healthy).await;
    backend.set_healthy(false);
    wait_for_state(&server.router, "app", BackendHealthState::Unhealthy).await;
    let hits_before = backend.hits.load(Ordering::SeqCst);

    let (status, body) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["error"]["code"], "backend_unavailable");
    assert_eq!(backend.hits.load(Ordering::SeqCst), hits_before);

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn no_healthy_backend_returns_503() {
    let backend = MockBackend::start().await;
    backend.set_healthy(false);
    let server = TestServer::start(gated_config(&one_backend(backend.addr, ""))).await;
    wait_for_state(&server.router, "app", BackendHealthState::Unhealthy).await;

    let (status, body) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["error"]["code"], "backend_unavailable");

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn temporary_failure_does_not_flap_before_threshold() {
    let backend = MockBackend::start().await;
    let server = TestServer::start(gated_config(&one_backend(backend.addr, ""))).await;
    wait_for_state(&server.router, "app", BackendHealthState::Healthy).await;
    backend.set_healthy(false);
    tokio::time::sleep(Duration::from_millis(1100)).await;
    assert_eq!(
        server.router.health_state("app"),
        BackendHealthState::Healthy
    );
    backend.set_healthy(true);
    let (status, _) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::OK);

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn recovered_backend_receives_traffic_again() {
    let backend = MockBackend::start().await;
    let server = TestServer::start(gated_config(&one_backend(backend.addr, ""))).await;
    wait_for_state(&server.router, "app", BackendHealthState::Healthy).await;
    backend.set_healthy(false);
    wait_for_state(&server.router, "app", BackendHealthState::Unhealthy).await;
    backend.set_healthy(true);
    wait_for_state(&server.router, "app", BackendHealthState::Healthy).await;

    let (status, body) = send_request(server.addr, "/back").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(String::from_utf8_lossy(&body), "/back|ok");

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn slow_start_stays_unavailable_until_backend_listens() {
    let reserved = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("reserve port");
    let addr = reserved.local_addr().expect("addr");
    drop(reserved);

    let server = TestServer::start(gated_config(&one_backend(addr, ""))).await;
    let (status, _) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    let listener = TcpListener::bind(addr).await.expect("late backend");
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buffer = vec![0_u8; 1024];
                let _ = stream.read(&mut buffer).await;
                let _ = stream
                    .write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    )
                    .await;
            });
        }
    });
    wait_for_state(&server.router, "app", BackendHealthState::Healthy).await;
    let (status, body) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::OK);
    assert!(String::from_utf8_lossy(&body).contains("ok"));

    server.stop().await;
}

#[tokio::test]
async fn independent_backends_are_gated_separately() {
    let first = MockBackend::start().await;
    let second = MockBackend::start().await;
    let config = gated_config(&format!(
        r#"
        [[backends]]
        id = "one"
        address = "{}"

        [backends.health]
        enabled = true
        type = "http"
        path = "/health"
        interval_seconds = 1
        unhealthy_threshold = 2
        healthy_threshold = 1

        [[backends]]
        id = "two"
        address = "{}"

        [backends.health]
        enabled = true
        type = "http"
        path = "/health"
        interval_seconds = 1
        unhealthy_threshold = 2
        healthy_threshold = 1

        [[routes]]
        id = "one"
        path_prefix = "/one"
        backend = "one"

        [[routes]]
        id = "two"
        path_prefix = "/two"
        backend = "two"
        "#,
        first.addr, second.addr
    ));
    let server = TestServer::start(config).await;
    wait_for_state(&server.router, "one", BackendHealthState::Healthy).await;
    wait_for_state(&server.router, "two", BackendHealthState::Healthy).await;
    first.set_healthy(false);
    wait_for_state(&server.router, "one", BackendHealthState::Unhealthy).await;

    let (one_status, _) = send_request(server.addr, "/one").await;
    let (two_status, two_body) = send_request(server.addr, "/two").await;
    assert_eq!(one_status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(two_status, StatusCode::OK);
    assert_eq!(String::from_utf8_lossy(&two_body), "/two|ok");

    first.set_healthy(true);
    wait_for_state(&server.router, "one", BackendHealthState::Healthy).await;
    let (one_status, _) = send_request(server.addr, "/one").await;
    assert_eq!(one_status, StatusCode::OK);

    server.stop().await;
    first.stop().await;
    second.stop().await;
}

#[tokio::test]
async fn in_flight_request_is_not_cancelled_when_health_changes() {
    let backend = MockBackend::start().await;
    let server = TestServer::start(gated_config(&one_backend(backend.addr, ""))).await;
    wait_for_state(&server.router, "app", BackendHealthState::Healthy).await;

    let hold = backend.hold.notified();
    let server_addr = server.addr;
    let inflight = tokio::spawn(async move { send_request(server_addr, "/hold").await });
    hold.await;
    backend.set_healthy(false);
    wait_for_state(&server.router, "app", BackendHealthState::Unhealthy).await;
    backend.release.notify_one();
    let (status, body) = inflight.await.expect("in-flight task");
    assert_eq!(status, StatusCode::OK);
    assert_eq!(String::from_utf8_lossy(&body), "/hold|ok");

    let (next_status, _) = send_request(server.addr, "/hello").await;
    assert_eq!(next_status, StatusCode::SERVICE_UNAVAILABLE);

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn reload_preserves_unhealthy_backend_state() {
    let backend = MockBackend::start().await;
    let config = gated_config(&one_backend(backend.addr, ""));
    let server = TestServer::start(config.clone()).await;
    wait_for_state(&server.router, "app", BackendHealthState::Healthy).await;
    backend.set_healthy(false);
    wait_for_state(&server.router, "app", BackendHealthState::Unhealthy).await;

    server.router.try_reload(&config).expect("reload");
    assert_eq!(
        server.router.health_state("app"),
        BackendHealthState::Unhealthy
    );
    let (status, _) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn disabled_health_checks_keep_routing_without_probes() {
    let backend = MockBackend::start().await;
    backend.set_healthy(false);
    let config = gated_config(&format!(
        r#"
        [[backends]]
        id = "app"
        address = "{}"

        [[routes]]
        id = "app"
        path_prefix = "/"
        backend = "app"
        "#,
        backend.addr
    ));
    let server = TestServer::start(config).await;
    assert!(server.router.is_healthy("app"));
    let (status, body) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(String::from_utf8_lossy(&body), "/hello|ok");

    server.stop().await;
    backend.stop().await;
}

#[tokio::test]
async fn unexpected_health_status_marks_backend_unavailable() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind backend");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buffer = vec![0_u8; 1024];
                let _ = stream.read(&mut buffer).await;
                let _ = stream
                    .write_all(b"HTTP/1.1 418 I am a teapot\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                    .await;
            });
        }
    });
    let server = TestServer::start(gated_config(&one_backend(addr, ""))).await;
    wait_for_state(&server.router, "app", BackendHealthState::Unhealthy).await;
    let (status, _) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    server.stop().await;
}

#[tokio::test]
async fn health_timeout_marks_backend_unavailable() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind backend");
    let addr = listener.local_addr().expect("addr");
    tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            tokio::spawn(async move {
                let mut buffer = vec![0_u8; 1024];
                let _ = stream.read(&mut buffer).await;
                tokio::time::sleep(Duration::from_secs(5)).await;
            });
        }
    });
    let config = gated_config(&format!(
        r#"
        [[backends]]
        id = "app"
        address = "{addr}"

        [backends.health]
        enabled = true
        type = "http"
        path = "/health"
        interval_seconds = 1
        connect_timeout_seconds = 1
        timeout_seconds = 1
        unhealthy_threshold = 1
        healthy_threshold = 1

        [[routes]]
        id = "app"
        path_prefix = "/"
        backend = "app"
        "#
    ));
    let server = TestServer::start(config).await;
    wait_for_state(&server.router, "app", BackendHealthState::Unhealthy).await;
    let (status, _) = send_request(server.addr, "/hello").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    server.stop().await;
}
