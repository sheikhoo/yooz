//! Isolated WAR runtime lifecycle tests.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use yooz_core::{AppConfig, ApplicationConfig};
use yooz_manager::{ApplicationState, Supervisor};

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

fn ensure_runtime_and_fixture() {
    let runtime = runtime_jar();
    let war = fixture("minimal-hello");
    if runtime.is_file() && war.is_file() {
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

fn maven() -> PathBuf {
    if cfg!(windows) {
        let temp = std::env::var("TEMP").unwrap_or_else(|_| ".".to_owned());
        let candidate = PathBuf::from(temp)
            .join("apache-maven")
            .join("apache-maven-3.9.9")
            .join("bin")
            .join("mvn.cmd");
        if candidate.is_file() {
            return candidate;
        }
        PathBuf::from("mvn.cmd")
    } else {
        PathBuf::from("mvn")
    }
}

fn war_config(war: &Path, id: &str) -> ApplicationConfig {
    AppConfig::parse(&format!(
        r#"
        [[applications]]
        id = "{id}"
        artifact_type = "WAR"
        jar = "{}"
        context_path = "/"
        auto_start = false
        startup_timeout_seconds = 30
        shutdown_timeout_seconds = 5

        [applications.restart]
        enabled = false
        "#,
        war.display().to_string().replace('\\', "\\\\")
    ))
    .expect("config")
    .applications
    .into_iter()
    .next()
    .expect("application")
}

async fn wait_for_state(supervisor: &Supervisor, id: &str, state: ApplicationState) {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let status = supervisor.status(id).await.expect("status");
        if status.state == state {
            return;
        }
        if Instant::now() > deadline {
            let logs = supervisor.logs(id).await.unwrap_or_default();
            panic!("timed out waiting for {state:?}, last={status:?}, logs={logs:?}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

fn http_get(address: std::net::SocketAddr, path: &str, token: Option<&str>) -> (u16, String) {
    let mut stream = TcpStream::connect(address).expect("connect runtime");
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .expect("timeout");
    let request = match token {
        Some(token) => format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nX-YOOZ-Runtime-Protocol: 1\r\nX-YOOZ-Runtime-Token: {token}\r\nConnection: close\r\n\r\n"
        ),
        None => format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n"),
    };
    stream.write_all(request.as_bytes()).expect("write");
    let mut response = String::new();
    stream.read_to_string(&mut response).expect("read");
    let status = response
        .split_whitespace()
        .nth(1)
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    let body = response
        .split("\r\n\r\n")
        .nth(1)
        .unwrap_or_default()
        .to_owned();
    (status, body)
}

#[tokio::test]
async fn start_hello_war_and_cleanup_extract_dir() {
    ensure_runtime_and_fixture();
    std::env::set_var("YOOZ_RUNTIME_JAR", runtime_jar());
    let war = fixture("minimal-hello");
    let application = war_config(&war, "hello");
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&config.java, vec![application])
        .await
        .expect("supervisor");
    let runtime_root = std::env::temp_dir().join(format!("yooz-war-test-{}", std::process::id()));
    supervisor.set_runtime_root(runtime_root.clone()).await;

    supervisor.start("hello").await.expect("start");
    wait_for_state(&supervisor, "hello", ApplicationState::Running).await;
    let runtime = supervisor.war_runtime("hello").await.expect("runtime");
    let (status, body) = http_get(runtime.address, "/hello", Some(&runtime.token));
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("hello-from-war"), "{body}");
    let (status, _) = http_get(runtime.address, "/WEB-INF/web.xml", Some(&runtime.token));
    assert_eq!(status, 404);
    let (status, _) = http_get(runtime.address, "/hello", None);
    assert_eq!(status, 401);

    let extract_dir = runtime.extract_dir.clone();
    supervisor.stop("hello").await.expect("stop");
    wait_for_state(&supervisor, "hello", ApplicationState::Stopped).await;
    assert!(
        !extract_dir.exists(),
        "extract dir should be removed after stop"
    );
    assert!(supervisor.war_runtime("hello").await.is_none());
}

#[tokio::test]
async fn annotated_war_runs() {
    ensure_runtime_and_fixture();
    std::env::set_var("YOOZ_RUNTIME_JAR", runtime_jar());
    let war = fixture("annotated-hello");
    let application = war_config(&war, "annotated");
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&config.java, vec![application])
        .await
        .expect("supervisor");
    let runtime_root =
        std::env::temp_dir().join(format!("yooz-war-annotated-{}", std::process::id()));
    supervisor.set_runtime_root(runtime_root).await;
    supervisor.start("annotated").await.expect("start");
    wait_for_state(&supervisor, "annotated", ApplicationState::Running).await;
    let runtime = supervisor.war_runtime("annotated").await.expect("runtime");
    let (status, body) = http_get(runtime.address, "/hello", Some(&runtime.token));
    assert_eq!(status, 200, "{body}");
    assert!(body.contains("hello-from-annotated-war"), "{body}");
    supervisor.stop("annotated").await.expect("stop");
}

#[tokio::test]
async fn isolation_wars_keep_same_class_name_apart() {
    ensure_runtime_and_fixture();
    std::env::set_var("YOOZ_RUNTIME_JAR", runtime_jar());
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(
        &config.java,
        vec![
            war_config(&fixture("isolation-a"), "iso-a"),
            war_config(&fixture("isolation-b"), "iso-b"),
        ],
    )
    .await
    .expect("supervisor");
    supervisor.start("iso-a").await.expect("start a");
    supervisor.start("iso-b").await.expect("start b");
    wait_for_state(&supervisor, "iso-a", ApplicationState::Running).await;
    wait_for_state(&supervisor, "iso-b", ApplicationState::Running).await;
    let a = supervisor.war_runtime("iso-a").await.expect("runtime a");
    let b = supervisor.war_runtime("iso-b").await.expect("runtime b");
    let (status_a, body_a) = http_get(a.address, "/id", Some(&a.token));
    let (status_b, body_b) = http_get(b.address, "/id", Some(&b.token));
    assert_eq!(status_a, 200, "{body_a}");
    assert_eq!(status_b, 200, "{body_b}");
    assert!(body_a.contains("isolation-a"), "{body_a}");
    assert!(body_b.contains("isolation-b"), "{body_b}");
    supervisor.stop("iso-a").await.expect("stop a");
    supervisor.stop("iso-b").await.expect("stop b");
}
