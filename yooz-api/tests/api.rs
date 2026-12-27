//! Management API integration and OpenAPI contract tests.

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
use yooz_api::{bootstrap_store, BoundManagement, Store};
use yooz_core::AppConfig;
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
    let dir = std::env::temp_dir().join(format!("yooz-api-{}-{}", std::process::id(), uuid_like()));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn dummy_jar(dir: &Path) -> PathBuf {
    let path = dir.join("app.jar");
    std::fs::write(&path, b"not-a-real-jar").expect("dummy jar");
    path
}

fn config_for(dir: &Path) -> AppConfig {
    config_for_with_key(dir, None)
}

fn config_for_with_key(dir: &Path, secrets_key_file: Option<&Path>) -> AppConfig {
    let database = dir.join("yooz.db");
    let key_line = secrets_key_file
        .map(|path| {
            format!(
                "secrets_key_file = \"{}\"\n",
                path.display().to_string().replace('\\', "/")
            )
        })
        .unwrap_or_default();
    let contents = format!(
        r#"
[server]
name = "yooz-api-test"
http_bind = "127.0.0.1:0"
management_bind = "127.0.0.1:0"
shutdown_timeout_seconds = 5

[storage]
data_dir = "{dir}"
database = "{database}"
logs_dir = "{dir}"
artifacts_dir = "{dir}/artifacts"
staging_dir = "{dir}/staging"
max_upload_bytes = 1048576
max_retained_deployments = 3
{key_line}"#,
        dir = dir.display().to_string().replace('\\', "/"),
        database = database.display().to_string().replace('\\', "/"),
        key_line = key_line,
    );
    AppConfig::parse(&contents).expect("config")
}

struct TestServer {
    addr: std::net::SocketAddr,
    shutdown: watch::Sender<bool>,
    _dir: PathBuf,
}

impl Drop for TestServer {
    fn drop(&mut self) {
        let _ = self.shutdown.send(true);
    }
}

async fn start_server(
    config: AppConfig,
    applications: Vec<yooz_core::ApplicationConfig>,
) -> TestServer {
    let (store, stored) = bootstrap_store(&config).expect("store");
    let mut apps = stored;
    apps.extend(applications);
    let supervisor = Supervisor::new(&config.java, apps)
        .await
        .expect("supervisor");
    let bound = BoundManagement::bind(config, supervisor, store)
        .await
        .expect("bind management");
    let addr = bound.local_addr();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        let _ = bound.run(shutdown_rx).await;
    });
    let token = bootstrap_login(addr).await;
    tokens().lock().expect("tokens").insert(addr.port(), token);
    TestServer {
        addr,
        shutdown: shutdown_tx,
        _dir: PathBuf::new(),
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

#[tokio::test]
async fn unauthenticated_management_requests_are_rejected() {
    let dir = temp_dir();
    let config = config_for(&dir);
    let (store, stored) = bootstrap_store(&config).expect("store");
    let supervisor = Supervisor::new(&config.java, stored)
        .await
        .expect("supervisor");
    let bound = BoundManagement::bind(config, supervisor, store)
        .await
        .expect("bind management");
    let addr = bound.local_addr();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    tokio::spawn(async move {
        let _ = bound.run(shutdown_rx).await;
    });
    let _guard = TestServer {
        addr,
        shutdown: shutdown_tx,
        _dir: dir,
    };
    let (status, body) = http_raw(addr, "GET", "/api/v1/system/info", None, None).await;
    assert_eq!(status, 401, "{body}");
    let (status, body) = http_raw(
        addr,
        "POST",
        "/api/v1/auth/bootstrap",
        Some(r#"{"username":"admin","password":"correct-horse-battery"}"#),
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let token = json(&body)["token"].as_str().expect("token").to_owned();
    let (status, body) = http_raw(addr, "GET", "/api/v1/system/info", None, Some(&token)).await;
    assert_eq!(status, 200, "{body}");
}

#[tokio::test]
async fn system_endpoints_and_openapi_contract() {
    let dir = temp_dir();
    let config = config_for(&dir);
    let server = start_server(config, Vec::new()).await;

    let (status, body) = http(server.addr, "GET", "/api/v1/system/info", None).await;
    assert_eq!(status, 200, "{body}");
    let info = json(&body);
    assert_eq!(info["name"], "yooz-api-test");
    assert_eq!(info["phase"], 12);
    let server_id = info["serverId"].as_str().expect("serverId").to_owned();
    assert!(!server_id.is_empty());
    let (status, body) = http(server.addr, "GET", "/api/v1/system/info", None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(json(&body)["serverId"], server_id);

    let (status, body) = http(server.addr, "GET", "/api/v1/system/health", None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(json(&body)["status"], "UP");

    let (status, body) = http(server.addr, "GET", "/api/v1/system/metrics/summary", None).await;
    assert_eq!(status, 200, "{body}");
    let metrics = json(&body);
    assert!(metrics["coreRssBytes"].as_u64().is_some());
    assert_eq!(metrics["requestCount"], 0);
    assert!(metrics["averageLatencyMs"].is_null());
    assert!(metrics["p95LatencyMs"].is_null());
    assert!(metrics["errorRate"].is_null());
    assert_eq!(metrics["jvmRssBytes"], 0);

    let (status, body) = http(server.addr, "GET", "/api/v1/system/configuration", None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(json(&body)["server"]["managementBind"], "127.0.0.1:0");

    let (status, body) = http(server.addr, "GET", "/api/v1/openapi.json", None).await;
    assert_eq!(status, 200, "{body}");
    let openapi = json(&body);
    for path in [
        "/api/v1/system/info",
        "/api/v1/applications",
        "/api/v1/operations/{operationId}",
        "/api/v1/events/stream",
        "/api/v1/auth/login",
    ] {
        assert!(openapi["paths"].get(path).is_some(), "missing {path}");
    }
}

#[tokio::test]
async fn pagination_and_error_envelope() {
    let dir = temp_dir();
    let server = start_server(config_for(&dir), Vec::new()).await;

    let (status, body) = http(server.addr, "GET", "/api/v1/applications?page=0", None).await;
    assert_eq!(status, 400, "{body}");
    let error = json(&body);
    assert_eq!(error["error"]["code"], "VALIDATION_ERROR");
    assert!(error["error"]["requestId"].as_str().is_some());

    let (status, body) = http(server.addr, "GET", "/api/v1/applications?size=101", None).await;
    assert_eq!(status, 400, "{body}");

    let (status, body) = http(server.addr, "GET", "/api/v1/missing", None).await;
    assert_eq!(status, 404, "{body}");
    assert_eq!(json(&body)["error"]["code"], "NOT_FOUND");
}

#[tokio::test]
async fn application_crud_and_deployment_listing() {
    let dir = temp_dir();
    let jar = dummy_jar(&dir);
    let server = start_server(config_for(&dir), Vec::new()).await;
    let payload = format!(
        r#"{{"id":"sample","name":"Sample","artifactType":"EXECUTABLE_JAR","jar":"{}"}}"#,
        jar.display().to_string().replace('\\', "/")
    );

    let (status, body) = http(server.addr, "POST", "/api/v1/applications", Some(&payload)).await;
    assert_eq!(status, 201, "{body}");
    let created = json(&body);
    assert_eq!(created["id"], "sample");
    assert_eq!(created["status"], "REGISTERED");
    assert_eq!(created["contextPath"], "/");
    assert!(created.get("env").is_none());

    let (status, body) = http(server.addr, "GET", "/api/v1/applications", None).await;
    assert_eq!(status, 200, "{body}");
    let page = json(&body);
    assert_eq!(page["totalItems"], 1);
    assert_eq!(page["items"][0]["id"], "sample");
    assert!(page["totalPages"].as_u64().is_some());

    let (status, body) = http(server.addr, "GET", "/api/v1/applications/sample", None).await;
    assert_eq!(status, 200, "{body}");

    let (status, body) = http(server.addr, "GET", "/api/v1/deployments", None).await;
    assert_eq!(status, 200, "{body}");
    assert_eq!(json(&body)["totalItems"], 1);

    let (status, body) = http(server.addr, "POST", "/api/v1/deployments", Some("{}")).await;
    assert_eq!(status, 400, "{body}");
    assert_eq!(json(&body)["error"]["code"], "VALIDATION_ERROR");

    let war = format!(
        r#"{{"name":"War","artifactType":"WAR","jar":"{}"}}"#,
        jar.display().to_string().replace('\\', "/")
    );
    let (status, body) = http(server.addr, "POST", "/api/v1/applications", Some(&war)).await;
    assert_eq!(status, 400, "{body}");

    let (status, _) = http(server.addr, "DELETE", "/api/v1/applications/sample", None).await;
    assert_eq!(status, 204);

    let (status, body) = http(server.addr, "GET", "/api/v1/applications/sample", None).await;
    assert_eq!(status, 404, "{body}");
}

#[tokio::test]
async fn stopped_application_jvm_metrics_stay_unavailable() {
    let dir = temp_dir();
    let jar = dummy_jar(&dir);
    let server = start_server(config_for(&dir), Vec::new()).await;
    let payload = format!(
        r#"{{"id":"jvm-app","name":"Jvm","artifactType":"EXECUTABLE_JAR","jar":"{}"}}"#,
        jar.display().to_string().replace('\\', "/")
    );
    let (status, body) = http(server.addr, "POST", "/api/v1/applications", Some(&payload)).await;
    assert_eq!(status, 201, "{body}");
    let (status, body) = http(server.addr, "GET", "/api/v1/applications/jvm-app/jvm", None).await;
    assert_eq!(status, 200, "{body}");
    let jvm = json(&body);
    assert!(jvm["heapUsedBytes"].is_null(), "{body}");
    assert!(jvm["threadCount"].is_null(), "{body}");
    assert!(jvm["gcCollectionCount"].is_null(), "{body}");
    assert_eq!(jvm["jmxAvailable"], false);
    assert_eq!(jvm["jfrAvailable"], false);
    let (status, body) = http(
        server.addr,
        "GET",
        "/api/v1/applications/jvm-app/metrics",
        None,
    )
    .await;
    assert_eq!(status, 200, "{body}");
    let metrics = json(&body);
    assert!(metrics["pid"].is_null(), "{body}");
    assert!(metrics["cpuPercent"].is_null(), "{body}");
    assert!(metrics["rssBytes"].is_null(), "{body}");
    assert!(metrics["uptimeSeconds"].is_null(), "{body}");
}

#[tokio::test]
async fn application_env_values_are_redacted_from_api() {
    let dir = temp_dir();
    let jar = dummy_jar(&dir);
    let key_path = std::env::temp_dir().join(format!("yooz-api-secrets-{}.key", uuid_like()));
    std::fs::write(&key_path, "77".repeat(32)).expect("key");
    let server = start_server(config_for_with_key(&dir, Some(&key_path)), Vec::new()).await;
    let payload = format!(
        r#"{{"id":"secret-app","name":"Secret","artifactType":"EXECUTABLE_JAR","jar":"{}","env":{{"TOKEN":"super-secret-value"}}}}"#,
        jar.display().to_string().replace('\\', "/")
    );
    let (status, body) = http(server.addr, "POST", "/api/v1/applications", Some(&payload)).await;
    assert_eq!(status, 201, "{body}");
    assert!(!body.contains("super-secret-value"), "{body}");
    let created = json(&body);
    assert_eq!(created["envKeys"][0], "TOKEN");
    let (status, body) = http(server.addr, "GET", "/api/v1/applications/secret-app", None).await;
    assert_eq!(status, 200, "{body}");
    assert!(!body.contains("super-secret-value"), "{body}");
    let raw = rusqlite::Connection::open(dir.join("yooz.db")).expect("sqlite");
    let stored: String = raw
        .query_row(
            "SELECT env_json FROM applications WHERE id = 'secret-app'",
            [],
            |row| row.get(0),
        )
        .expect("env");
    assert!(stored.starts_with("yooz$v1$"), "{stored}");
    assert!(!stored.contains("super-secret-value"), "{stored}");
    let _ = std::fs::remove_file(&key_path);
}

#[tokio::test]
async fn application_health_host_rejects_metadata_and_public_targets() {
    let dir = temp_dir();
    let jar = dummy_jar(&dir);
    let server = start_server(config_for(&dir), Vec::new()).await;
    for host in ["169.254.169.254", "8.8.8.8", "example.com"] {
        let payload = format!(
            r#"{{"id":"probe-app","name":"Probe","artifactType":"EXECUTABLE_JAR","jar":"{}","health":{{"type":"http","host":"{host}","port":80,"path":"/health"}}}}"#,
            jar.display().to_string().replace('\\', "/")
        );
        let (status, body) =
            http(server.addr, "POST", "/api/v1/applications", Some(&payload)).await;
        assert_eq!(status, 400, "{host} {body}");
    }
}

#[tokio::test]
async fn application_env_requires_secrets_key() {
    if std::env::var("YOOZ_SECRETS_KEY")
        .ok()
        .is_some_and(|value| !value.trim().is_empty())
        || std::env::var("YOOZ_SECRETS_KEY_FILE")
            .ok()
            .is_some_and(|value| !value.trim().is_empty())
    {
        return;
    }
    let dir = temp_dir();
    let jar = dummy_jar(&dir);
    let server = start_server(config_for(&dir), Vec::new()).await;
    let payload = format!(
        r#"{{"id":"secret-app","name":"Secret","artifactType":"EXECUTABLE_JAR","jar":"{}","env":{{"TOKEN":"super-secret-value"}}}}"#,
        jar.display().to_string().replace('\\', "/")
    );
    let (status, body) = http(server.addr, "POST", "/api/v1/applications", Some(&payload)).await;
    assert_eq!(status, 400, "{body}");
    assert!(!body.contains("super-secret-value"), "{body}");
    assert!(
        body.contains("YOOZ_SECRETS_KEY") || body.contains("secrets_key_file"),
        "{body}"
    );
}

#[tokio::test]
async fn lifecycle_returns_202_and_operation_survives_reopen() {
    let dir = temp_dir();
    let jar = build_test_jar();
    let port = free_port();
    let server = start_server(config_for(&dir), Vec::new()).await;
    let payload = format!(
        r#"{{"id":"life","name":"Life","artifactType":"EXECUTABLE_JAR","jar":"{}","args":["{port}"],"health":{{"type":"http","port":{port},"path":"/health","interval_seconds":1,"startup_grace_seconds":1}}}}"#,
        jar.display().to_string().replace('\\', "/")
    );
    let (status, body) = http(server.addr, "POST", "/api/v1/applications", Some(&payload)).await;
    assert_eq!(status, 201, "{body}");

    let (status, body) = http(server.addr, "POST", "/api/v1/applications/life/start", None).await;
    assert_eq!(status, 202, "{body}");
    let accepted = json(&body);
    assert_eq!(accepted["status"], "ACCEPTED");
    let operation_id = accepted["operationId"].as_str().expect("operation id");
    let resource = accepted["resource"].as_str().expect("resource");

    let deadline = Instant::now() + Duration::from_secs(20);
    let mut final_status = String::new();
    while Instant::now() < deadline {
        let (status, body) = http(server.addr, "GET", resource, None).await;
        assert_eq!(status, 200, "{body}");
        final_status = json(&body)["status"].as_str().unwrap_or("").to_owned();
        if final_status == "SUCCEEDED" || final_status == "FAILED" {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(final_status, "SUCCEEDED");

    let (status, body) = http(server.addr, "GET", "/api/v1/applications/life", None).await;
    assert_eq!(status, 200, "{body}");
    let app_status = json(&body)["status"].as_str().unwrap_or("").to_owned();
    assert!(
        app_status == "RUNNING" || app_status == "STARTING" || app_status == "UNHEALTHY",
        "{app_status}"
    );

    let (status, body) = http(server.addr, "POST", "/api/v1/applications/life/stop", None).await;
    assert_eq!(status, 202, "{body}");

    let store = Store::open(dir.join("yooz.db")).expect("reopen");
    let operation = store
        .get_operation(operation_id)
        .expect("load")
        .expect("present");
    assert!(!operation.status.is_empty());

    store
        .create_operation("START", "APPLICATION", "life")
        .expect("accepted");
    store.fail_incomplete_operations().expect("fail incomplete");
    let operations = store.list_operations(1, 20).expect("list").0;
    assert!(operations
        .iter()
        .any(|item| item.safe_error_code.as_deref() == Some("SERVER_RESTARTED")));

    let _ = http(server.addr, "DELETE", "/api/v1/applications/life", None).await;
}

fn free_port() -> u16 {
    StdListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port()
}

fn javac() -> PathBuf {
    let home = std::env::var("JAVA_HOME").unwrap_or_default();
    let candidate =
        PathBuf::from(home)
            .join("bin")
            .join(if cfg!(windows) { "javac.exe" } else { "javac" });
    if candidate.is_file() {
        candidate
    } else {
        PathBuf::from(if cfg!(windows) { "javac.exe" } else { "javac" })
    }
}

fn build_test_jar() -> PathBuf {
    let dir = temp_dir();
    let source = dir.join("TestApp.java");
    std::fs::write(
        &source,
        r#"
import com.sun.net.httpserver.HttpServer;
import java.net.InetSocketAddress;

public class TestApp {
    public static void main(String[] args) throws Exception {
        int port = Integer.parseInt(args[args.length - 1]);
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", port), 0);
        server.createContext("/health", exchange -> {
            byte[] body = "ok".getBytes();
            exchange.sendResponseHeaders(200, body.length);
            exchange.getResponseBody().write(body);
            exchange.close();
        });
        server.start();
    }
}
"#,
    )
    .expect("write source");
    let javac = javac();
    let status = Command::new(&javac)
        .arg(&source)
        .current_dir(&dir)
        .status()
        .expect("javac");
    assert!(status.success(), "javac failed");
    let jar = dir.join("test-app.jar");
    let jar_tool = javac.with_file_name(if cfg!(windows) { "jar.exe" } else { "jar" });
    let status = Command::new(jar_tool)
        .args(["--create", "--file"])
        .arg(&jar)
        .arg("--main-class")
        .arg("TestApp")
        .arg("-C")
        .arg(&dir)
        .arg("TestApp.class")
        .status()
        .expect("jar");
    assert!(status.success(), "jar failed");
    jar
}
