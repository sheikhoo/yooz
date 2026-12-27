//! Deployment upload, activation, rollback, and security tests.

use std::collections::HashMap;
use std::io::Write;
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
use yooz_core::AppConfig;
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
        "yooz-deploy-{}-{}",
        std::process::id(),
        uuid_like()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn config_for(dir: &Path, max_upload_bytes: u64) -> AppConfig {
    let database = dir.join("yooz.db");
    let contents = format!(
        r#"
[server]
name = "yooz-deploy-test"
http_bind = "127.0.0.1:0"
management_bind = "127.0.0.1:0"
shutdown_timeout_seconds = 5

[storage]
data_dir = "{dir}"
database = "{database}"
logs_dir = "{dir}"
artifacts_dir = "{dir}/artifacts"
staging_dir = "{dir}/staging"
max_upload_bytes = {max_upload_bytes}
max_retained_deployments = 2
"#,
        dir = dir.display().to_string().replace('\\', "/"),
        database = database.display().to_string().replace('\\', "/"),
    );
    AppConfig::parse(&contents).expect("config")
}

struct TestServer {
    addr: std::net::SocketAddr,
    shutdown: watch::Sender<bool>,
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

fn write_jar(path: &Path, entries: &[(&str, &[u8])]) -> Vec<u8> {
    let file = std::fs::File::create(path).expect("create jar");
    let mut zip = ZipWriter::new(file);
    for (name, contents) in entries {
        zip.start_file(*name, SimpleFileOptions::default())
            .expect("start");
        zip.write_all(contents).expect("write");
    }
    zip.finish().expect("finish");
    std::fs::read(path).expect("read jar")
}

async fn wait_operation(addr: std::net::SocketAddr, resource: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(45);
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

fn build_test_jar(dir: &Path, label: &str) -> PathBuf {
    let source = dir.join("TestApp.java");
    std::fs::write(
        &source,
        format!(
            r#"
import com.sun.net.httpserver.HttpServer;
import java.net.InetSocketAddress;

public class TestApp {{
    public static void main(String[] args) throws Exception {{
        int port = Integer.parseInt(args[args.length - 1]);
        HttpServer server = HttpServer.create(new InetSocketAddress("127.0.0.1", port), 0);
        server.createContext("/health", exchange -> {{
            byte[] body = "{label}".getBytes();
            exchange.sendResponseHeaders(200, body.length);
            exchange.getResponseBody().write(body);
            exchange.close();
        }});
        server.start();
    }}
}}
"#
        ),
    )
    .expect("write source");
    let javac = javac();
    let status = Command::new(&javac)
        .arg(&source)
        .current_dir(dir)
        .status()
        .expect("javac");
    assert!(status.success(), "javac failed");
    let jar = dir.join(format!("{label}.jar"));
    let jar_tool = javac.with_file_name(if cfg!(windows) { "jar.exe" } else { "jar" });
    let status = Command::new(jar_tool)
        .args(["--create", "--file"])
        .arg(&jar)
        .arg("--main-class")
        .arg("TestApp")
        .arg("-C")
        .arg(dir)
        .arg("TestApp.class")
        .status()
        .expect("jar");
    assert!(status.success(), "jar failed");
    jar
}

fn free_port() -> u16 {
    StdListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port()
}

async fn create_app(addr: std::net::SocketAddr, id: &str, jar: &Path, port: u16) {
    let payload = format!(
        r#"{{"id":"{id}","name":"{id}","artifactType":"EXECUTABLE_JAR","jar":"{}","args":["{port}"],"restart":{{"enabled":false}},"health":{{"type":"http","port":{port},"path":"/health","interval_seconds":1,"startup_grace_seconds":1}}}}"#,
        jar.display().to_string().replace('\\', "/")
    );
    let (status, body) = http(addr, "POST", "/api/v1/applications", Some(&payload)).await;
    assert_eq!(status, 201, "{body}");
}

#[tokio::test]
async fn rejects_invalid_oversized_and_traversal_uploads() {
    let dir = temp_dir();
    let jar = dir.join("seed.jar");
    write_jar(
        &jar,
        &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n")],
    );
    let server = start_server(config_for(&dir, 2048)).await;
    create_app(server.addr, "secure", &jar, free_port()).await;

    let (status, body) = upload(server.addr, "secure", "../escape.jar", b"PK").await;
    assert_eq!(status, 400, "{body}");

    let (status, body) = upload(server.addr, "secure", "notes.txt", b"PK").await;
    assert_eq!(status, 400, "{body}");

    let (status, body) = upload(server.addr, "secure", "broken.jar", b"not-a-jar").await;
    assert_eq!(status, 400, "{body}");

    let slip = dir.join("slip.jar");
    let slip_bytes = write_jar(
        &slip,
        &[
            ("../evil.txt", b"nope"),
            ("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n"),
        ],
    );
    let (status, body) = upload(server.addr, "secure", "slip.jar", &slip_bytes).await;
    assert_eq!(status, 400, "{body}");

    let huge = vec![0_u8; 4096];
    let (status, body) = upload(server.addr, "secure", "huge.jar", &huge).await;
    assert!(status == 413 || status == 400, "{status} {body}");
}

#[tokio::test]
async fn upload_activate_and_rollback_preserve_previous_artifact() {
    let dir = temp_dir();
    let first_dir = dir.join("v1");
    let second_dir = dir.join("v2");
    std::fs::create_dir_all(&first_dir).expect("v1");
    std::fs::create_dir_all(&second_dir).expect("v2");
    let first = build_test_jar(&first_dir, "one");
    let second = build_test_jar(&second_dir, "two");
    let original = std::fs::read(&first).expect("original");
    let port = free_port();
    let server = start_server(config_for(&dir, 8 * 1024 * 1024)).await;
    create_app(server.addr, "roll", &first, port).await;

    let (status, body) = http(server.addr, "POST", "/api/v1/applications/roll/start", None).await;
    assert_eq!(status, 202, "{body}");
    let start = json(&body);
    let started = wait_operation(server.addr, start["resource"].as_str().unwrap()).await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");

    let uploaded = std::fs::read(&second).expect("second");
    let (status, body) = upload(server.addr, "roll", "two.jar", &uploaded).await;
    assert_eq!(status, 201, "{body}");
    let deployment = json(&body);
    assert_eq!(deployment["status"], "VALIDATED");
    assert_eq!(deployment["artifactChecksum"].as_str().unwrap().len(), 64);
    let deployment_id = deployment["id"].as_str().unwrap().to_owned();
    let stored_path = PathBuf::from(deployment["storagePath"].as_str().unwrap());
    assert!(stored_path.is_file());
    assert_ne!(stored_path, first);

    let (status, body) = http(
        server.addr,
        "POST",
        &format!("/api/v1/deployments/{deployment_id}/activate"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    let accepted = json(&body);
    let activated = wait_operation(server.addr, accepted["resource"].as_str().unwrap()).await;
    assert_eq!(activated["status"], "SUCCEEDED", "{activated}");

    let (status, body) = http(server.addr, "GET", "/api/v1/applications/roll", None).await;
    assert_eq!(status, 200, "{body}");
    let app = json(&body);
    assert_eq!(app["deploymentId"], deployment_id);
    assert_eq!(
        std::fs::read(&first).expect("original still present"),
        original
    );

    let (status, body) = http(
        server.addr,
        "POST",
        &format!("/api/v1/deployments/{deployment_id}/rollback"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    let rollback = json(&body);
    let rolled = wait_operation(server.addr, rollback["resource"].as_str().unwrap()).await;
    assert_eq!(rolled["status"], "SUCCEEDED", "{rolled}");

    let (status, body) = http(server.addr, "GET", "/api/v1/applications/roll", None).await;
    assert_eq!(status, 200, "{body}");
    assert_ne!(json(&body)["deploymentId"], deployment_id);

    let _ = http(server.addr, "DELETE", "/api/v1/applications/roll", None).await;
}

#[tokio::test]
async fn failed_activation_restores_previous_deployment() {
    let dir = temp_dir();
    let jar_dir = dir.join("good");
    std::fs::create_dir_all(&jar_dir).expect("good");
    let good = build_test_jar(&jar_dir, "good");
    let port = free_port();
    let server = start_server(config_for(&dir, 8 * 1024 * 1024)).await;
    create_app(server.addr, "keep", &good, port).await;

    let (status, body) = http(server.addr, "POST", "/api/v1/applications/keep/start", None).await;
    assert_eq!(status, 202, "{body}");
    let start = json(&body);
    let started = wait_operation(server.addr, start["resource"].as_str().unwrap()).await;
    assert_eq!(started["status"], "SUCCEEDED", "{started}");

    let (status, body) = http(server.addr, "GET", "/api/v1/applications/keep", None).await;
    assert_eq!(status, 200, "{body}");
    let previous_id = json(&body)["deploymentId"].as_str().unwrap().to_owned();
    let previous_jar = json(&body)["jar"].as_str().unwrap().to_owned();

    let bad = dir.join("bad.jar");
    let bad_bytes = write_jar(
        &bad,
        &[("META-INF/MANIFEST.MF", b"Manifest-Version: 1.0\n")],
    );
    let (status, body) = upload(server.addr, "keep", "bad.jar", &bad_bytes).await;
    assert_eq!(status, 201, "{body}");
    let bad_id = json(&body)["id"].as_str().unwrap().to_owned();

    let (status, body) = http(
        server.addr,
        "POST",
        &format!("/api/v1/deployments/{bad_id}/activate"),
        None,
    )
    .await;
    assert_eq!(status, 202, "{body}");
    let accepted = json(&body);
    let result = wait_operation(server.addr, accepted["resource"].as_str().unwrap()).await;
    assert_eq!(result["status"], "FAILED", "{result}");

    let (status, body) = http(server.addr, "GET", "/api/v1/applications/keep", None).await;
    assert_eq!(status, 200, "{body}");
    let app = json(&body);
    assert_eq!(app["deploymentId"], previous_id);
    assert_eq!(app["jar"], previous_jar);

    let _ = http(server.addr, "DELETE", "/api/v1/applications/keep", None).await;
}
