//! Management security regression tests over HTTP.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use yooz_api::{bootstrap_store, hash_password, BoundManagement, Store};
use yooz_core::AppConfig;
use yooz_manager::Supervisor;

fn temp_dir() -> PathBuf {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = std::env::temp_dir().join(format!(
        "yooz-security-{}-{}-{}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn config_for(dir: &Path) -> AppConfig {
    let database = dir.join("yooz.db");
    AppConfig::parse(&format!(
        r#"
[server]
name = "yooz-security-test"
http_bind = "127.0.0.1:0"
management_bind = "127.0.0.1:0"
shutdown_timeout_seconds = 5

[auth]
login_max_attempts = 3
login_window_seconds = 60

[storage]
data_dir = "{dir}"
database = "{database}"
logs_dir = "{dir}"
artifacts_dir = "{dir}/artifacts"
staging_dir = "{dir}/staging"
"#,
        dir = dir.display().to_string().replace('\\', "/"),
        database = database.display().to_string().replace('\\', "/"),
    ))
    .expect("config")
}

struct TestServer {
    addr: std::net::SocketAddr,
    shutdown: watch::Sender<bool>,
    store: Store,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
    }
}

async fn start_server(config: AppConfig) -> TestServer {
    let (store, stored) = bootstrap_store(&config).expect("store");
    let supervisor = Supervisor::new(&config.java, stored)
        .await
        .expect("supervisor");
    let bound = BoundManagement::bind(config, supervisor, store.clone())
        .await
        .expect("bind");
    let addr = bound.local_addr();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        let _ = bound.run(shutdown_rx).await;
    });
    for _ in 0..50 {
        if TcpStream::connect(addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    TestServer {
        addr,
        shutdown: shutdown_tx,
        store,
    }
}

struct HttpResponse {
    status: u16,
    headers: String,
    body: String,
}

async fn request(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    extra_headers: &str,
) -> HttpResponse {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let payload = body.unwrap_or("");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{extra_headers}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(request.as_bytes()).await.expect("write");
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.expect("read");
    let text = String::from_utf8_lossy(&response).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let (headers, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    HttpResponse {
        status,
        headers: headers.to_owned(),
        body: body.to_owned(),
    }
}

async fn bootstrap_admin(addr: std::net::SocketAddr) {
    let payload = r#"{"username":"admin","password":"correct-horse-battery"}"#;
    let _ = request(addr, "POST", "/api/v1/auth/bootstrap", Some(payload), "").await;
}

fn cookie_from(headers: &str) -> String {
    headers
        .lines()
        .find_map(|line| {
            line.split_once(':').and_then(|(name, value)| {
                name.eq_ignore_ascii_case("set-cookie").then(|| {
                    value
                        .trim()
                        .split(';')
                        .next()
                        .unwrap_or_default()
                        .to_owned()
                })
            })
        })
        .expect("session cookie")
}

#[tokio::test]
async fn viewer_cannot_start_applications() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    bootstrap_admin(server.addr).await;
    server
        .store
        .create_user(
            "viewer",
            &hash_password("viewer-password-1").expect("hash"),
            "VIEWER",
        )
        .expect("viewer");
    let login = request(
        server.addr,
        "POST",
        "/api/v1/auth/login",
        Some(r#"{"username":"viewer","password":"viewer-password-1"}"#),
        "",
    )
    .await;
    assert_eq!(login.status, 200, "{}", login.body);
    let token = serde_json::from_str::<serde_json::Value>(&login.body).expect("json")["token"]
        .as_str()
        .expect("token")
        .to_owned();
    let denied = request(
        server.addr,
        "POST",
        "/api/v1/applications/missing/start",
        None,
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert_eq!(denied.status, 403, "{}", denied.body);
    let allowed = request(
        server.addr,
        "GET",
        "/api/v1/applications",
        None,
        &format!("Authorization: Bearer {token}\r\n"),
    )
    .await;
    assert_eq!(allowed.status, 200, "{}", allowed.body);
}

#[tokio::test]
async fn login_rate_limit_returns_429() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    bootstrap_admin(server.addr).await;
    let payload = r#"{"username":"admin","password":"wrong-password"}"#;
    for _ in 0..3 {
        let response = request(server.addr, "POST", "/api/v1/auth/login", Some(payload), "").await;
        assert_eq!(response.status, 401, "{}", response.body);
    }
    let limited = request(server.addr, "POST", "/api/v1/auth/login", Some(payload), "").await;
    assert_eq!(limited.status, 429, "{}", limited.body);
}

#[tokio::test]
async fn cookie_mutations_require_csrf_header() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    bootstrap_admin(server.addr).await;
    let login = request(
        server.addr,
        "POST",
        "/api/v1/auth/login",
        Some(r#"{"username":"admin","password":"correct-horse-battery"}"#),
        "",
    )
    .await;
    assert_eq!(login.status, 200, "{}", login.body);
    let cookie = cookie_from(&login.headers);
    let denied = request(
        server.addr,
        "POST",
        "/api/v1/auth/logout",
        None,
        &format!("Cookie: {cookie}\r\n"),
    )
    .await;
    assert_eq!(denied.status, 403, "{}", denied.body);
    let allowed = request(
        server.addr,
        "POST",
        "/api/v1/auth/logout",
        None,
        &format!("Cookie: {cookie}\r\nx-yooz-csrf: 1\r\n"),
    )
    .await;
    assert_eq!(allowed.status, 200, "{}", allowed.body);
}

#[tokio::test]
async fn event_stream_requires_auth_and_opens() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    bootstrap_admin(server.addr).await;
    let denied = request(server.addr, "GET", "/api/v1/events/stream", None, "").await;
    assert_eq!(denied.status, 401, "{}", denied.body);
    let login = request(
        server.addr,
        "POST",
        "/api/v1/auth/login",
        Some(r#"{"username":"admin","password":"correct-horse-battery"}"#),
        "",
    )
    .await;
    let token = serde_json::from_str::<serde_json::Value>(&login.body).expect("json")["token"]
        .as_str()
        .expect("token")
        .to_owned();
    let mut stream = TcpStream::connect(server.addr).await.expect("connect");
    let request = format!(
        "GET /api/v1/events/stream HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nAccept: text/event-stream\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.expect("write");
    let mut buffer = vec![0_u8; 256];
    let read = tokio::time::timeout(Duration::from_secs(2), stream.read(&mut buffer))
        .await
        .expect("sse timeout")
        .expect("read");
    let text = String::from_utf8_lossy(&buffer[..read]);
    assert!(text.contains("200"), "{text}");
    assert!(
        text.to_ascii_lowercase().contains("text/event-stream"),
        "{text}"
    );
}
