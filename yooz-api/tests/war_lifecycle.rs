//! WAR lifecycle integration tests against public HTTP routes.

use std::collections::HashMap;
use std::io::Write;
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
use zip::write::SimpleFileOptions;
use zip::ZipWriter;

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
        "yooz-war-life-{}-{}",
        std::process::id(),
        uuid_like()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn runtime_jar() -> PathBuf {
    repo_root()
        .join("yooz-runtime")
        .join("target")
        .join("yooz-runtime.jar")
}

fn fixture(name: &str) -> PathBuf {
    repo_root()
        .join("examples")
        .join("war-fixtures")
        .join(name)
        .join("target")
        .join(format!("{name}.war"))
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
                let candidate = find_mvn_cmd(&entry.path());
                if let Some(path) = candidate {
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

fn ensure_runtime_and_fixtures() {
    std::env::set_var("YOOZ_RUNTIME_JAR", runtime_jar());
    let needed = [
        runtime_jar(),
        fixture("minimal-hello"),
        fixture("annotated-hello"),
        fixture("isolation-a"),
        fixture("isolation-b"),
    ];
    if needed.iter().all(|path| path.is_file()) {
        return;
    }
    let mvn = maven();
    let fixtures = Command::new(&mvn)
        .args([
            "-f",
            repo_root()
                .join("examples")
                .join("war-fixtures")
                .join("pom.xml")
                .to_str()
                .expect("pom"),
            "-DskipTests",
            "package",
        ])
        .status()
        .expect("build fixtures");
    assert!(fixtures.success(), "WAR fixture build failed");
    let runtime_build = Command::new(&mvn)
        .args([
            "-f",
            repo_root()
                .join("yooz-runtime")
                .join("pom.xml")
                .to_str()
                .expect("pom"),
            "-DskipTests",
            "package",
        ])
        .status()
        .expect("build runtime");
    assert!(runtime_build.success(), "runtime build failed");
}

fn slash(path: &Path) -> String {
    path.display().to_string().replace('\\', "/")
}

fn config_for(dir: &Path, applications: &str) -> AppConfig {
    let database = dir.join("yooz.db");
    let contents = format!(
        r#"
[server]
name = "yooz-war-lifecycle"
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

[[backends]]
id = "static"
address = "127.0.0.1:9"

[[routes]]
id = "static-healthish"
path_exact = "/static-probe"
backend = "static"

{applications}
"#,
        dir = slash(dir),
        database = slash(&database),
        applications = applications,
    );
    AppConfig::parse(&contents).expect("config")
}

fn war_app(id: &str, war: &Path, context: &str, restart: bool) -> String {
    format!(
        r#"
[[applications]]
id = "{id}"
artifact_type = "WAR"
jar = "{jar}"
context_path = "{context}"
auto_start = false
startup_timeout_seconds = 40
shutdown_timeout_seconds = 5

[applications.restart]
enabled = {restart}
max_restarts = 3
backoff_seconds = 1
max_backoff_seconds = 2
window_seconds = 60

[applications.health]
interval_seconds = 1
startup_grace_seconds = 1
"#,
        jar = slash(war),
    )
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
    ensure_runtime_and_fixtures();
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

async fn upload(
    addr: std::net::SocketAddr,
    application_id: &str,
    file_name: &str,
    bytes: &[u8],
) -> (u16, String) {
    let boundary = "----yoozboundary";
    let mut body = Vec::new();
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"applicationId\"\r\n\r\n{application_id}\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(
        format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/java-archive\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());

    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let token = tokens()
        .lock()
        .expect("tokens")
        .get(&addr.port())
        .cloned()
        .unwrap_or_default();
    let header = format!(
        "POST /api/v1/deployments HTTP/1.1\r\nHost: 127.0.0.1\r\nAuthorization: Bearer {token}\r\nContent-Type: multipart/form-data; boundary={boundary}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await.expect("header");
    stream.write_all(&body).await.expect("body");
    read_response(&mut stream).await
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

async fn start_application(server: &TestServer, id: &str) {
    let (status, body) = http(
        server.management,
        "POST",
        &format!("/api/v1/applications/{id}/start"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    let started =
        wait_operation(server.management, json(&body)["resource"].as_str().unwrap()).await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");
}

async fn wait_public_contains(addr: std::net::SocketAddr, path: &str, needle: &str) {
    let deadline = Instant::now() + Duration::from_secs(40);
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

async fn activate_bytes(server: &TestServer, app: &str, name: &str, bytes: &[u8]) -> Value {
    let (status, body) = upload(server.management, app, name, bytes).await;
    assert_eq!(status, 201, "{body}");
    let deployment_id = json(&body)["id"].as_str().unwrap().to_owned();
    let (status, body) = http(
        server.management,
        "POST",
        &format!("/api/v1/deployments/{deployment_id}/activate"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    wait_operation(server.management, json(&body)["resource"].as_str().unwrap()).await
}

fn invalid_runtime_war() -> Vec<u8> {
    let mut cursor = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        zip.start_file("WEB-INF/web.xml", SimpleFileOptions::default())
            .expect("web.xml");
        zip.write_all(
            br#"<?xml version="1.0" encoding="UTF-8"?>
<web-app xmlns="https://jakarta.ee/xml/ns/jakartaee" version="6.1">
  <servlet>
    <servlet-name>missing</servlet-name>
    <servlet-class>missing.DoesNotExist</servlet-class>
  </servlet>
  <servlet-mapping>
    <servlet-name>missing</servlet-name>
    <url-pattern>/hello</url-pattern>
  </servlet-mapping>
</web-app>
"#,
        )
        .expect("write xml");
        zip.finish().expect("finish");
    }
    cursor.into_inner()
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

#[tokio::test]
async fn start_war_serves_public_route() {
    let dir = temp_dir();
    let war = fixture("minimal-hello");
    let server = start_server(config_for(&dir, &war_app("hello", &war, "/", false))).await;
    start_application(&server, "hello").await;
    wait_public_contains(server.application, "/hello", "hello-from-war").await;
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn activate_new_war_while_running_keeps_public_route() {
    let dir = temp_dir();
    let war = fixture("minimal-hello");
    let server = start_server(config_for(&dir, &war_app("hello", &war, "/", false))).await;
    start_application(&server, "hello").await;
    wait_public_contains(server.application, "/hello", "hello-from-war").await;

    let annotated = std::fs::read(fixture("annotated-hello")).expect("annotated war");
    let activated = activate_bytes(&server, "hello", "annotated-hello.war", &annotated).await;
    assert_eq!(activated["status"], "SUCCEEDED", "{activated}");
    wait_public_contains(server.application, "/hello", "hello-from-annotated-war").await;
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn invalid_war_activation_keeps_previous_public_route() {
    let dir = temp_dir();
    let war = fixture("minimal-hello");
    let server = start_server(config_for(&dir, &war_app("hello", &war, "/", false))).await;
    start_application(&server, "hello").await;
    wait_public_contains(server.application, "/hello", "hello-from-war").await;

    let failed = activate_bytes(
        &server,
        "hello",
        "broken-runtime.war",
        &invalid_runtime_war(),
    )
    .await;
    assert_eq!(failed["status"], "FAILED", "{failed}");
    let (status, body) = public_get(server.application, "/hello").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("hello-from-war"), "{body}");
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn rollback_restores_previous_war_response() {
    let dir = temp_dir();
    let war = fixture("minimal-hello");
    let server = start_server(config_for(&dir, &war_app("hello", &war, "/", false))).await;
    start_application(&server, "hello").await;
    wait_public_contains(server.application, "/hello", "hello-from-war").await;

    let annotated = std::fs::read(fixture("annotated-hello")).expect("annotated war");
    let (status, body) = upload(
        server.management,
        "hello",
        "annotated-hello.war",
        &annotated,
    )
    .await;
    assert_eq!(status, 201, "{body}");
    let deployment_id = json(&body)["id"].as_str().unwrap().to_owned();
    let (status, body) = http(
        server.management,
        "POST",
        &format!("/api/v1/deployments/{deployment_id}/activate"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    let activated =
        wait_operation(server.management, json(&body)["resource"].as_str().unwrap()).await;
    assert_eq!(activated["status"], "SUCCEEDED", "{activated}");
    wait_public_contains(server.application, "/hello", "hello-from-annotated-war").await;

    let (status, body) = http(
        server.management,
        "POST",
        &format!("/api/v1/deployments/{deployment_id}/rollback"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    let rolled = wait_operation(server.management, json(&body)["resource"].as_str().unwrap()).await;
    assert_eq!(rolled["status"], "SUCCEEDED", "{rolled}");
    wait_public_contains(server.application, "/hello", "hello-from-war").await;
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn delete_war_removes_public_route() {
    let dir = temp_dir();
    let war = fixture("minimal-hello");
    let server = start_server(config_for(&dir, &war_app("hello", &war, "/", false))).await;
    start_application(&server, "hello").await;
    wait_public_contains(server.application, "/hello", "hello-from-war").await;

    let (status, body) = http(
        server.management,
        "DELETE",
        "/api/v1/applications/hello",
        None,
    )
    .await;
    assert_eq!(status, 204, "{body}");
    let (status, body) = public_get(server.application, "/hello").await;
    assert_eq!(status, 404, "{body}");
    assert!(!body.contains("hello-from-war"), "{body}");
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn supervisor_restart_republishes_public_route() {
    let dir = temp_dir();
    let war = fixture("minimal-hello");
    let server = start_server(config_for(&dir, &war_app("hello", &war, "/", true))).await;
    start_application(&server, "hello").await;
    wait_public_contains(server.application, "/hello", "hello-from-war").await;

    let (status, body) = http(
        server.management,
        "GET",
        "/api/v1/applications/hello/metrics",
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let pid = json(&body)["pid"].as_u64().expect("pid") as u32;
    kill_pid(pid);
    wait_public_contains(server.application, "/hello", "hello-from-war").await;
    let (status, body) = http(
        server.management,
        "GET",
        "/api/v1/applications/hello/metrics",
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let restarted = json(&body)["pid"].as_u64().expect("restarted pid") as u32;
    assert_ne!(restarted, pid);
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn multiple_war_routes_stay_isolated() {
    let dir = temp_dir();
    let apps = format!(
        "{}{}",
        war_app("iso-a", &fixture("isolation-a"), "/a", false),
        war_app("iso-b", &fixture("isolation-b"), "/b", false)
    );
    let server = start_server(config_for(&dir, &apps)).await;
    start_application(&server, "iso-a").await;
    start_application(&server, "iso-b").await;
    wait_public_contains(server.application, "/a/id", "isolation-a").await;
    wait_public_contains(server.application, "/b/id", "isolation-b").await;
    let (status, body) = public_get(server.application, "/a/id").await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("isolation-b"), "{body}");
    let (status, body) = public_get(server.application, "/b/id").await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("isolation-a"), "{body}");
    let _ = server.supervisor.shutdown().await;
}

#[tokio::test]
async fn reload_preserves_dynamic_war_routes() {
    let dir = temp_dir();
    let war = fixture("minimal-hello");
    let server = start_server(config_for(&dir, &war_app("hello", &war, "/", false))).await;
    start_application(&server, "hello").await;
    wait_public_contains(server.application, "/hello", "hello-from-war").await;
    server
        .router
        .try_reload(&server.config)
        .expect("reload configuration");
    let (status, body) = public_get(server.application, "/hello").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("hello-from-war"), "{body}");
    let _ = server.supervisor.shutdown().await;
}
