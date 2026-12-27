//! Embedded Console static serving and loopback CORS tests.

use std::path::{Path, PathBuf};

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use yooz_api::{bootstrap_store, BoundManagement};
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
    let dir = std::env::temp_dir().join(format!(
        "yooz-console-{}-{}",
        std::process::id(),
        uuid_like()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn write_console(dir: &Path) {
    let out = dir.join("out");
    std::fs::create_dir_all(out.join("servers")).expect("console dirs");
    std::fs::write(out.join("index.html"), "<html>YOOZ Console</html>").expect("index");
    std::fs::write(
        out.join("servers").join("index.html"),
        "<html>Servers</html>",
    )
    .expect("servers");
    std::fs::write(dir.join("secret.txt"), "do-not-serve").expect("secret");
}

fn config_for(dir: &Path) -> AppConfig {
    let database = dir.join("yooz.db");
    let console = dir.join("out");
    let contents = format!(
        r#"
[server]
name = "yooz-console-test"
http_bind = "127.0.0.1:0"
management_bind = "127.0.0.1:0"
shutdown_timeout_seconds = 5
console_dir = "{console}"

[storage]
data_dir = "{dir}"
database = "{database}"
logs_dir = "{dir}"
artifacts_dir = "{dir}/artifacts"
staging_dir = "{dir}/staging"
max_upload_bytes = 1048576
max_retained_deployments = 3
"#,
        dir = dir.display().to_string().replace('\\', "/"),
        database = database.display().to_string().replace('\\', "/"),
        console = console.display().to_string().replace('\\', "/"),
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

async fn start_server(config: AppConfig, dir: PathBuf) -> TestServer {
    let (store, applications) = bootstrap_store(&config).expect("store");
    let supervisor = Supervisor::new(&config.java, applications)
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
    TestServer {
        addr,
        shutdown: shutdown_tx,
        _dir: dir,
    }
}

async fn http(
    addr: std::net::SocketAddr,
    method: &str,
    path: &str,
    extra_headers: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(addr).await.expect("connect");
    let request = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\n{extra_headers}Content-Length: 0\r\nConnection: close\r\n\r\n"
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
    let (headers, body) = text.split_once("\r\n\r\n").unwrap_or((text.as_str(), ""));
    (status, headers.to_owned(), body.to_owned())
}

#[tokio::test]
async fn serves_static_console_and_rejects_traversal() {
    let dir = temp_dir();
    write_console(&dir);
    let server = start_server(config_for(&dir), dir).await;

    let (status, _, body) = http(server.addr, "GET", "/", "").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("YOOZ Console"), "{body}");

    let (status, _, body) = http(server.addr, "GET", "/servers/", "").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("Servers"), "{body}");

    let (status, _, body) = http(server.addr, "GET", "/applications/view/", "").await;
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("YOOZ Console"), "{body}");

    let (status, _, body) = http(server.addr, "GET", "/../secret.txt", "").await;
    assert!(status == 403 || status == 404, "{status} {body}");
    assert!(!body.contains("do-not-serve"), "{body}");

    let (status, _, body) = http(server.addr, "GET", "/%2e%2e/secret.txt", "").await;
    assert_eq!(status, 403, "{body}");
    assert!(!body.contains("do-not-serve"), "{body}");

    let (status, _, body) = http(server.addr, "GET", "/api/v1/missing", "").await;
    assert_eq!(status, 401, "{body}");
    assert!(body.contains("UNAUTHORIZED"), "{body}");
}

#[tokio::test]
async fn cors_allows_loopback_console_origin_only() {
    let dir = temp_dir();
    write_console(&dir);
    let server = start_server(config_for(&dir), dir).await;

    let (status, headers, _) = http(
        server.addr,
        "OPTIONS",
        "/api/v1/system/info",
        "Origin: http://127.0.0.1:3000\r\nAccess-Control-Request-Method: GET\r\n",
    )
    .await;
    assert_eq!(status, 204, "{headers}");
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("access-control-allow-origin: http://127.0.0.1:3000"),
        "{headers}"
    );

    let (status, headers, body) = http(
        server.addr,
        "GET",
        "/api/v1/system/info",
        "Origin: http://evil.example\r\n",
    )
    .await;
    assert_eq!(status, 401, "{body}");
    assert!(
        !headers
            .to_ascii_lowercase()
            .contains("access-control-allow-origin:"),
        "{headers}"
    );
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("x-content-type-options: nosniff"),
        "{headers}"
    );
}

#[tokio::test]
async fn cors_allows_configured_https_console_origin() {
    let dir = temp_dir();
    write_console(&dir);
    let database = dir.join("yooz.db");
    let console = dir.join("out");
    let contents = format!(
        r#"
[server]
name = "yooz-console-test"
http_bind = "127.0.0.1:0"
management_bind = "127.0.0.1:0"
shutdown_timeout_seconds = 5
console_dir = "{console}"
console_origins = ["https://console.example"]

[storage]
data_dir = "{dir}"
database = "{database}"
logs_dir = "{dir}"
artifacts_dir = "{dir}/artifacts"
staging_dir = "{dir}/staging"
max_upload_bytes = 1048576
max_retained_deployments = 3
"#,
        dir = dir.display().to_string().replace('\\', "/"),
        database = database.display().to_string().replace('\\', "/"),
        console = console.display().to_string().replace('\\', "/"),
    );
    let server = start_server(AppConfig::parse(&contents).expect("config"), dir).await;
    let (status, headers, _) = http(
        server.addr,
        "OPTIONS",
        "/api/v1/system/info",
        "Origin: https://console.example\r\nAccess-Control-Request-Method: GET\r\n",
    )
    .await;
    assert_eq!(status, 204, "{headers}");
    assert!(
        headers
            .to_ascii_lowercase()
            .contains("access-control-allow-origin: https://console.example"),
        "{headers}"
    );
}
