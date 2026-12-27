//! JAR route publication tests against the public HTTP listener.

use std::collections::HashMap;
use std::net::TcpListener as StdListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::Value;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use yooz_api::{bootstrap_store, BoundManagement};
use yooz_core::{AppConfig, BoundServer};
use yooz_manager::Supervisor;

fn uuid_like() -> String {
    format!(
        "{}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0),
        std::thread::current().name().unwrap_or("test")
    )
}

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "yooz-jar-life-{}-{}",
        std::process::id(),
        uuid_like()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn sample_jar() -> PathBuf {
    repo_root()
        .join("examples")
        .join("sample-spring-boot")
        .join("target")
        .join("sample-spring-boot-0.1.0.jar")
}

fn maven() -> PathBuf {
    if let Ok(explicit) = std::env::var("MAVEN") {
        let path = PathBuf::from(explicit);
        if path.is_file() {
            return path;
        }
    }
    if cfg!(windows) {
        let wrapper = PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default())
            .join(".m2")
            .join("wrapper")
            .join("dists");
        if let Ok(entries) = std::fs::read_dir(&wrapper) {
            for entry in entries.flatten() {
                if let Some(path) = find_mvn_cmd(&entry.path()) {
                    return path;
                }
            }
        }
        PathBuf::from("mvn.cmd")
    } else {
        PathBuf::from("mvn")
    }
}

fn find_mvn_cmd(root: &Path) -> Option<PathBuf> {
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let entries = std::fs::read_dir(&dir).ok()?;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.file_name().and_then(|name| name.to_str()) == Some("mvn.cmd") {
                return Some(path);
            }
        }
    }
    None
}

fn ensure_sample_jar() {
    if sample_jar().is_file() {
        return;
    }
    let status = Command::new(maven())
        .args([
            "-f",
            repo_root()
                .join("examples")
                .join("sample-spring-boot")
                .join("pom.xml")
                .to_str()
                .expect("pom"),
            "-DskipTests",
            "package",
        ])
        .status()
        .expect("build sample jar");
    assert!(status.success(), "sample Spring Boot JAR build failed");
}

fn slash(path: &Path) -> String {
    path.canonicalize()
        .unwrap_or_else(|_| path.to_path_buf())
        .display()
        .to_string()
        .replace('\\', "/")
        .trim_start_matches("//?/")
        .to_owned()
}

fn free_port() -> u16 {
    StdListener::bind("127.0.0.1:0")
        .expect("bind free port")
        .local_addr()
        .expect("local addr")
        .port()
}

fn config_for(dir: &Path) -> AppConfig {
    let database = dir.join("yooz.db");
    let contents = format!(
        r#"
[server]
name = "yooz-jar-lifecycle"
http_bind = "127.0.0.1:0"
management_bind = "127.0.0.1:0"
shutdown_timeout_seconds = 5

[storage]
data_dir = "{dir}"
database = "{database}"
logs_dir = "{dir}"
artifacts_dir = "{dir}/artifacts"
staging_dir = "{dir}/staging"
max_upload_bytes = 16777216
max_retained_deployments = 3
"#,
        dir = slash(dir),
        database = slash(&database),
    );
    AppConfig::parse(&contents).expect("config")
}

struct TestServer {
    management: std::net::SocketAddr,
    application: std::net::SocketAddr,
    router: std::sync::Arc<yooz_core::Router>,
    config: AppConfig,
    supervisor: Supervisor,
    shutdown: watch::Sender<bool>,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
    }
}

async fn start_server(config: AppConfig) -> TestServer {
    ensure_sample_jar();
    let (store, stored) = bootstrap_store(&config).expect("store");
    let supervisor = Supervisor::new(&config.java, stored)
        .await
        .expect("supervisor");
    supervisor
        .set_runtime_root(PathBuf::from(&config.storage.data_dir).join("runtime"))
        .await;
    let bound = BoundServer::bind(config.clone())
        .await
        .expect("bind application");
    let application = bound.local_addr();
    let router = bound.router();
    let management_bound = BoundManagement::bind_with_router(
        config.clone(),
        supervisor.clone(),
        store,
        bound.metrics(),
        bound.router(),
        application,
    )
    .await
    .expect("bind management");
    let management = management_bound.local_addr();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let app_shutdown = shutdown_rx.clone();
    tokio::spawn(async move {
        let _ = bound.run(app_shutdown).await;
    });
    tokio::spawn(async move {
        let _ = management_bound.run(shutdown_rx).await;
    });
    let token = bootstrap_login(management).await;
    tokens()
        .lock()
        .expect("tokens")
        .insert(management.port(), token);
    TestServer {
        management,
        application,
        router,
        config,
        supervisor,
        shutdown: shutdown_tx,
    }
}

fn tokens() -> &'static Mutex<HashMap<u16, String>> {
    static TOKENS: OnceLock<Mutex<HashMap<u16, String>>> = OnceLock::new();
    TOKENS.get_or_init(|| Mutex::new(HashMap::new()))
}

async fn bootstrap_login(addr: std::net::SocketAddr) -> String {
    let payload = r#"{"username":"admin","password":"correct-horse-battery"}"#;
    for _ in 0..50 {
        if TcpStream::connect(addr).await.is_ok() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let _ = http_raw(addr, "POST", "/api/v1/auth/bootstrap", Some(payload), None).await;
    let (status, body) = http_raw(addr, "POST", "/api/v1/auth/login", Some(payload), None).await;
    assert_eq!(status, 200, "{body}");
    serde_json::from_str::<Value>(&body).expect("login json")["token"]
        .as_str()
        .expect("token")
        .to_owned()
}

async fn http(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, String) {
    let token = tokens().lock().expect("tokens").get(&addr.port()).cloned();
    http_raw(addr, method, path, body, token.as_deref()).await
}

async fn http_raw(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    body: Option<&str>,
    token: Option<&str>,
) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let payload = body.unwrap_or("");
    let auth = token
        .map(|value| format!("Authorization: Bearer {value}\r\n"))
        .unwrap_or_default();
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(request.as_bytes()).await.expect("write");
    read_response(&mut stream).await
}

async fn public_get(addr: std::net::SocketAddr, path: &str) -> (u16, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect public");
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream.write_all(request.as_bytes()).await.expect("write");
    read_response(&mut stream).await
}

async fn read_response(stream: &mut TcpStream) -> (u16, String) {
    let mut response = Vec::new();
    stream.read_to_end(&mut response).await.expect("read");
    let text = String::from_utf8_lossy(&response).into_owned();
    let status = text
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let body = text.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
    (status, body)
}

fn json(body: &str) -> Value {
    serde_json::from_str(body).unwrap_or_else(|_| panic!("invalid json: {body}"))
}

async fn wait_operation(addr: std::net::SocketAddr, resource: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(90);
    loop {
        let (status, body) = http(addr, "GET", resource, None).await;
        assert_eq!(status, 200, "{body}");
        let value = json(&body);
        let state = value["status"].as_str().unwrap_or("");
        if state == "SUCCEEDED" || state == "FAILED" || Instant::now() >= deadline {
            return value;
        }
        tokio::time::sleep(Duration::from_millis(150)).await;
    }
}

async fn wait_public_contains(addr: std::net::SocketAddr, path: &str, needle: &str) {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut last = String::from("no response");
    while Instant::now() < deadline {
        match TcpStream::connect(addr).await {
            Ok(_) => {
                let (status, body) = public_get(addr, path).await;
                if status == 200 && body.contains(needle) {
                    return;
                }
                last = format!("status={status} body={body}");
            }
            Err(error) => last = error.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    panic!("timed out waiting for {path} to contain {needle}: {last}");
}

fn kill_pid(pid: u32) {
    if cfg!(windows) {
        let status = Command::new("taskkill")
            .args(["/PID", &pid.to_string(), "/F"])
            .status()
            .expect("taskkill");
        assert!(status.success(), "taskkill failed");
    } else {
        let status = Command::new("kill")
            .args(["-9", &pid.to_string()])
            .status()
            .expect("kill");
        assert!(status.success(), "kill failed");
    }
}

fn jar_payload(id: &str, jar: &Path, port: u16, backend: bool, restart: bool) -> String {
    let backend_field = if backend {
        format!(r#","backendAddress":"127.0.0.1:{port}""#)
    } else {
        String::new()
    };
    format!(
        r#"{{"id":"{id}","name":"{id}","artifactType":"EXECUTABLE_JAR","jar":"{jar}","args":["--server.port={port}","--server.address=127.0.0.1"]{backend_field},"restart":{{"enabled":{restart},"max_restarts":3,"backoff_seconds":1,"max_backoff_seconds":2,"window_seconds":60}},"health":{{"type":"http","port":{port},"path":"/health","interval_seconds":1,"startup_grace_seconds":20}}}}"#,
        jar = slash(jar),
    )
}

async fn create_application(server: &TestServer, payload: &str) -> (u16, String) {
    http(
        server.management,
        "POST",
        "/api/v1/applications",
        Some(payload),
    )
    .await
}

async fn start_application(server: &TestServer, id: &str) -> Value {
    let (status, body) = http(
        server.management,
        "POST",
        &format!("/api/v1/applications/{id}/start"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    wait_operation(server.management, json(&body)["resource"].as_str().unwrap()).await
}

async fn stop_application(server: &TestServer, id: &str) {
    let (status, body) = http(
        server.management,
        "POST",
        &format!("/api/v1/applications/{id}/stop"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    let stopped =
        wait_operation(server.management, json(&body)["resource"].as_str().unwrap()).await;
    assert_eq!(stopped["status"], "SUCCEEDED", "{stopped}");
}

#[tokio::test]
async fn api_created_jar_is_reachable_without_toml_routes() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    let port = free_port();
    let payload = jar_payload("sample", &sample_jar(), port, true, false);
    let (status, body) = create_application(&server, &payload).await;
    assert_eq!(status, 201, "{body}");
    let started = start_application(&server, "sample").await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");
    wait_public_contains(server.application, "/hello", "hello-from-jar").await;
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn jar_without_backend_address_is_not_published() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    let port = free_port();
    let payload = jar_payload("plain", &sample_jar(), port, false, false);
    let (status, body) = create_application(&server, &payload).await;
    assert_eq!(status, 201, "{body}");
    let started = start_application(&server, "plain").await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");
    tokio::time::sleep(Duration::from_secs(2)).await;
    let (status, body) = public_get(server.application, "/hello").await;
    assert_eq!(status, 404, "{body}");
    assert!(!body.contains("hello-from-jar"), "{body}");
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn failed_jar_start_does_not_publish_route() {
    let dir = temp_dir();
    let broken = dir.join("broken.jar");
    std::fs::write(&broken, b"not-a-real-jar").expect("broken jar");
    let server = start_server(config_for(&dir)).await;
    let payload = jar_payload("broken", &broken, free_port(), true, false);
    let (status, body) = create_application(&server, &payload).await;
    assert_eq!(status, 201, "{body}");
    let started = start_application(&server, "broken").await;
    assert_eq!(started["status"], "FAILED", "{started}");
    let (status, body) = public_get(server.application, "/hello").await;
    assert_eq!(status, 404, "{body}");
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn stop_and_delete_remove_jar_route() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    let port = free_port();
    let payload = jar_payload("sample", &sample_jar(), port, true, false);
    let (status, body) = create_application(&server, &payload).await;
    assert_eq!(status, 201, "{body}");
    let started = start_application(&server, "sample").await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");
    wait_public_contains(server.application, "/hello", "hello-from-jar").await;

    stop_application(&server, "sample").await;
    let (status, body) = public_get(server.application, "/hello").await;
    assert_eq!(status, 404, "{body}");

    let started = start_application(&server, "sample").await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");
    wait_public_contains(server.application, "/hello", "hello-from-jar").await;

    let (status, body) = http(
        server.management,
        "DELETE",
        "/api/v1/applications/sample",
        None,
    )
    .await;
    assert_eq!(status, 204, "{body}");
    let (status, body) = public_get(server.application, "/hello").await;
    assert_eq!(status, 404, "{body}");
    assert!(!body.contains("hello-from-jar"), "{body}");
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn crash_restart_restores_jar_route() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    let port = free_port();
    let payload = jar_payload("sample", &sample_jar(), port, true, true);
    let (status, body) = create_application(&server, &payload).await;
    assert_eq!(status, 201, "{body}");
    let started = start_application(&server, "sample").await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");
    wait_public_contains(server.application, "/hello", "hello-from-jar").await;

    let (status, body) = http(
        server.management,
        "GET",
        "/api/v1/applications/sample/metrics",
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let pid = json(&body)["pid"].as_u64().expect("pid") as u32;
    kill_pid(pid);
    wait_public_contains(server.application, "/hello", "hello-from-jar").await;
    let (status, body) = http(
        server.management,
        "GET",
        "/api/v1/applications/sample/metrics",
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let restarted = json(&body)["pid"].as_u64().expect("restarted pid") as u32;
    assert_ne!(restarted, pid);
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn reload_preserves_published_jar_route() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    let port = free_port();
    let payload = jar_payload("sample", &sample_jar(), port, true, false);
    let (status, body) = create_application(&server, &payload).await;
    assert_eq!(status, 201, "{body}");
    let started = start_application(&server, "sample").await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");
    wait_public_contains(server.application, "/hello", "hello-from-jar").await;
    server
        .router
        .try_reload(&server.config)
        .expect("reload configuration");
    let (status, body) = public_get(server.application, "/hello").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("hello-from-jar"), "{body}");
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn rejects_backend_address_outside_allowed_cidrs() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir)).await;
    let payload = format!(
        r#"{{"id":"remote","name":"remote","artifactType":"EXECUTABLE_JAR","jar":"{}","backendAddress":"8.8.8.8:80"}}"#,
        slash(&sample_jar())
    );
    let (status, body) = create_application(&server, &payload).await;
    assert_eq!(status, 400, "{body}");
    assert!(
        body.contains("allowed_backend_cidrs") || body.contains("backendAddress"),
        "{body}"
    );
    let _ = server.supervisor.shutdown().await;
}
