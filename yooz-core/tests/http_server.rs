//! Integration tests for the Phase 1 application listener.

use std::net::SocketAddr;
use std::time::Duration;

use http_body_util::{BodyExt, Full};
use hyper::body::Bytes;
use hyper::{Method, Request, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use yooz_core::{AppConfig, BoundServer};

struct TestServer {
    addr: SocketAddr,
    shutdown: watch::Sender<bool>,
    task: tokio::task::JoinHandle<Result<(), yooz_core::ServerError>>,
}

impl TestServer {
    async fn start(config: AppConfig) -> Self {
        let server = BoundServer::bind(config).await.expect("bind test server");
        let addr = server.local_addr();
        let (shutdown_tx, shutdown_rx) = watch::channel(false);
        let task = tokio::spawn(async move { server.run(shutdown_rx).await });
        wait_until_ready(addr).await;
        Self {
            addr,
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

fn test_config() -> AppConfig {
    AppConfig::parse(
        r#"
        [server]
        name = "yooz-test"
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5

        [limits]
        max_connections = 16
        max_concurrent_requests = 8
        max_request_body_bytes = 64
        max_header_bytes = 1024
        max_header_count = 16
        request_timeout_seconds = 5
        idle_timeout_seconds = 5
        "#,
    )
    .expect("test config")
}

async fn wait_until_ready(addr: SocketAddr) {
    for _ in 0..50 {
        if TcpStream::connect(addr).await.is_ok() {
            return;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("server did not start listening on {addr}");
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
        headers_mut.insert(http::header::HOST, "127.0.0.1".parse().expect("host"));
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

async fn send_raw(addr: SocketAddr, payload: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(addr).await.expect("connect raw");
    stream.write_all(payload).await.expect("write raw");
    let _ = stream.shutdown().await;
    let mut buffer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut buffer)).await;
    buffer
}

#[tokio::test]
async fn health_returns_200_and_json() {
    let server = TestServer::start(test_config()).await;
    let (status, body, headers) =
        send_request(server.addr, Method::GET, "/health", None, &[]).await;

    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(http::header::CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("application/json")
    );
    assert!(headers.get("x-request-id").is_some());
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["status"], "ok");

    server.stop().await;
}

#[tokio::test]
async fn unknown_path_returns_404() {
    let server = TestServer::start(test_config()).await;
    let (status, body, _) = send_request(server.addr, Method::GET, "/missing", None, &[]).await;

    assert_eq!(status, StatusCode::NOT_FOUND);
    let json: serde_json::Value = serde_json::from_slice(&body).expect("json");
    assert_eq!(json["error"]["code"], "not_found");

    server.stop().await;
}

#[tokio::test]
async fn malformed_request_is_handled_safely() {
    let server = TestServer::start(test_config()).await;
    let response = send_raw(server.addr, b"NOT A VALID HTTP REQUEST\r\n\r\n").await;
    let text = String::from_utf8_lossy(&response);
    assert!(
        text.is_empty() || text.contains("400") || text.contains("ERROR"),
        "unexpected malformed response: {text}"
    );

    let (status, _, _) = send_request(server.addr, Method::GET, "/health", None, &[]).await;
    assert_eq!(status, StatusCode::OK);

    server.stop().await;
}

#[tokio::test]
async fn oversized_headers_are_rejected() {
    let server = TestServer::start(test_config()).await;
    let oversized = "a".repeat(2048);
    let payload = format!("GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nX-Big: {oversized}\r\n\r\n");
    let response = send_raw(server.addr, payload.as_bytes()).await;
    let text = String::from_utf8_lossy(&response);
    assert!(
        text.contains("431") || text.is_empty(),
        "expected header rejection, got: {text}"
    );

    server.stop().await;
}

#[tokio::test]
async fn oversized_body_is_rejected() {
    let server = TestServer::start(test_config()).await;
    let body = vec![b'x'; 128];
    let (status, response, _) = send_request(
        server.addr,
        Method::POST,
        "/health",
        Some(&body),
        &[("content-type", "text/plain".to_owned())],
    )
    .await;

    assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
    let json: serde_json::Value = serde_json::from_slice(&response).expect("json");
    assert_eq!(json["error"]["code"], "payload_too_large");

    server.stop().await;
}

#[tokio::test]
async fn max_connections_drops_extra_clients() {
    let config = AppConfig::parse(
        r#"
        [server]
        name = "yooz-test"
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5

        [limits]
        max_connections = 1
        max_concurrent_requests = 8
        max_request_body_bytes = 64
        max_header_bytes = 1024
        max_header_count = 16
        request_timeout_seconds = 5
        idle_timeout_seconds = 5
        "#,
    )
    .expect("test config");
    let server = TestServer::start(config).await;
    let mut ready = false;
    for _ in 0..40 {
        if raw_health_ok(server.addr).await {
            ready = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        ready,
        "listener did not serve /health before the connection-limit check"
    );

    let held = TcpStream::connect(server.addr)
        .await
        .expect("hold connection");
    let mut dropped = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        if !raw_health_ok(server.addr).await {
            dropped = true;
            break;
        }
    }
    assert!(
        dropped,
        "extra connection was served while the limit was held"
    );
    drop(held);
    let mut recovered = false;
    for _ in 0..40 {
        tokio::time::sleep(Duration::from_millis(25)).await;
        if raw_health_ok(server.addr).await {
            recovered = true;
            break;
        }
    }
    assert!(
        recovered,
        "listener did not recover after the held connection closed"
    );
    server.stop().await;
}

async fn raw_health_ok(addr: SocketAddr) -> bool {
    let Ok(mut stream) = TcpStream::connect(addr).await else {
        return false;
    };
    if stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .is_err()
    {
        return false;
    }
    let mut buffer = Vec::new();
    let _ = tokio::time::timeout(Duration::from_millis(250), stream.read_to_end(&mut buffer)).await;
    String::from_utf8_lossy(&buffer).contains("\"status\":\"ok\"")
}

#[tokio::test]
async fn idle_timeout_closes_connection() {
    let config = AppConfig::parse(
        r#"
        [server]
        name = "yooz-test"
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5

        [limits]
        max_connections = 16
        max_concurrent_requests = 8
        max_request_body_bytes = 64
        max_header_bytes = 1024
        max_header_count = 16
        request_timeout_seconds = 5
        idle_timeout_seconds = 1
        "#,
    )
    .expect("test config");
    let server = TestServer::start(config).await;
    let mut stream = TcpStream::connect(server.addr).await.expect("connect");
    tokio::time::sleep(Duration::from_millis(1500)).await;
    let write = stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await;
    if write.is_ok() {
        let mut buffer = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(1), stream.read_to_end(&mut buffer)).await;
        let text = String::from_utf8_lossy(&buffer);
        assert!(
            text.is_empty() || !text.contains("\"status\":\"ok\""),
            "idle connection unexpectedly served a request: {text}"
        );
    }
    let (status, _, _) = send_request(server.addr, Method::GET, "/health", None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    server.stop().await;
}

#[tokio::test]
async fn shutdown_stops_accepting_new_connections() {
    let server = TestServer::start(test_config()).await;
    let addr = server.addr;
    let (status, _, _) = send_request(addr, Method::GET, "/health", None, &[]).await;
    assert_eq!(status, StatusCode::OK);

    server.stop().await;

    let connect = tokio::time::timeout(Duration::from_secs(1), TcpStream::connect(addr)).await;
    if let Ok(Ok(_)) = connect {
        panic!("server still accepted connections after shutdown");
    }
}

#[tokio::test]
async fn keep_alive_reuses_one_connection() {
    let server = TestServer::start(test_config()).await;
    let mut stream = TcpStream::connect(server.addr).await.expect("connect");
    stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: keep-alive\r\n\r\n")
        .await
        .expect("first request");
    let first = read_http_response(&mut stream).await;
    assert!(first.starts_with("HTTP/1.1 200"), "{first}");
    stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .await
        .expect("second request");
    let second = read_http_response(&mut stream).await;
    assert!(second.starts_with("HTTP/1.1 200"), "{second}");
    server.stop().await;
}

async fn read_http_response(stream: &mut TcpStream) -> String {
    let mut buffer = Vec::new();
    let mut chunk = [0_u8; 512];
    loop {
        let read = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut chunk))
            .await
            .expect("response timeout")
            .expect("read");
        if read == 0 {
            break;
        }
        buffer.extend_from_slice(&chunk[..read]);
        if let Some(header_end) = find_header_end(&buffer) {
            let headers = String::from_utf8_lossy(&buffer[..header_end]);
            let length = headers
                .lines()
                .find_map(|line| {
                    line.split_once(':').and_then(|(name, value)| {
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                })
                .unwrap_or(0);
            if buffer.len() >= header_end + 4 + length {
                break;
            }
        }
    }
    String::from_utf8_lossy(&buffer).into_owned()
}

fn find_header_end(buffer: &[u8]) -> Option<usize> {
    buffer.windows(4).position(|window| window == b"\r\n\r\n")
}

#[tokio::test]
async fn request_id_is_propagated_when_valid() {
    let server = TestServer::start(test_config()).await;
    let (_, _, headers) = send_request(
        server.addr,
        Method::GET,
        "/health",
        None,
        &[("x-request-id", "client-req-1".to_owned())],
    )
    .await;
    assert_eq!(
        headers
            .get("x-request-id")
            .and_then(|value| value.to_str().ok()),
        Some("client-req-1")
    );
    server.stop().await;
}
