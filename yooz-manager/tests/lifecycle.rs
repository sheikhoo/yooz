//! Process lifecycle tests for executable JAR supervision.

use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use yooz_core::{AppConfig, ApplicationConfig};
use yooz_manager::{detect_java, ApplicationState, Supervisor};

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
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

fn jar_tool() -> PathBuf {
    let javac = javac();
    javac.with_file_name(if cfg!(windows) { "jar.exe" } else { "jar" })
}

fn build_test_jar() -> PathBuf {
    let unique = format!(
        "yooz-test-jar-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    );
    let dir = std::env::temp_dir().join(unique);
    std::fs::create_dir_all(&dir).expect("temp dir");
    let source = dir.join("TestApp.java");
    std::fs::write(
        &source,
        r#"
import com.sun.net.httpserver.HttpServer;
import java.net.InetSocketAddress;

public class TestApp {
    public static void main(String[] args) throws Exception {
        if (args.length > 0 && "crash".equals(args[0])) {
            System.err.println("boom");
            System.exit(7);
        }
        if (args.length > 1 && "secret".equals(args[0])) {
            System.out.println("value=" + System.getenv(args[1]));
        }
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
    let status = Command::new(javac())
        .arg(&source)
        .current_dir(&dir)
        .status()
        .expect("javac");
    assert!(status.success(), "javac failed");
    let jar = dir.join("test-app.jar");
    let status = Command::new(jar_tool())
        .args([
            "cfe",
            jar.to_str().expect("jar path"),
            "TestApp",
            "TestApp.class",
        ])
        .current_dir(&dir)
        .status()
        .expect("jar");
    assert!(status.success(), "jar failed");
    jar
}

fn app_config(jar: &Path, port: u16, extra: &str) -> ApplicationConfig {
    AppConfig::parse(&format!(
        r#"
        [[applications]]
        id = "sample"
        jar = "{}"
        auto_start = false
        startup_timeout_seconds = 20
        shutdown_timeout_seconds = 5
        args = ["{port}"]
        {extra}

        [applications.health]
        type = "http"
        host = "127.0.0.1"
        port = {port}
        path = "/health"
        interval_seconds = 1
        timeout_seconds = 1
        startup_grace_seconds = 1
        unhealthy_threshold = 2
        healthy_threshold = 1

        [applications.restart]
        enabled = false
        max_restarts = 2
        window_seconds = 30
        backoff_seconds = 1
        max_backoff_seconds = 2
        "#,
        jar.display().to_string().replace('\\', "\\\\")
    ))
    .expect("config")
    .applications
    .into_iter()
    .next()
    .expect("application")
}

async fn wait_for_state(supervisor: &Supervisor, state: ApplicationState) {
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let status = supervisor.status("sample").await.expect("status");
        if status.state == state {
            return;
        }
        if Instant::now() > deadline {
            let logs = supervisor.logs("sample").await.unwrap_or_default();
            panic!("timed out waiting for {state:?}, last={status:?}, logs={logs:?}");
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

#[tokio::test]
async fn detects_java_runtime() {
    let runtime = detect_java(None, 21).await.expect("java 21");
    assert!(runtime.major_version >= 21);
}

#[tokio::test]
async fn start_health_stop_and_restart_test_jar() {
    let jar = build_test_jar();
    let port = free_port();
    let application = app_config(&jar, port, "");
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&config.java, vec![application])
        .await
        .expect("supervisor");

    supervisor.start("sample").await.expect("start");
    wait_for_state(&supervisor, ApplicationState::Running).await;
    let running = supervisor.status("sample").await.expect("status");
    assert!(running.pid.is_some());

    supervisor.stop("sample").await.expect("stop");
    wait_for_state(&supervisor, ApplicationState::Stopped).await;
    let stopped = supervisor.status("sample").await.expect("status");
    assert!(stopped.pid.is_none());

    supervisor.restart("sample").await.expect("restart");
    wait_for_state(&supervisor, ApplicationState::Running).await;
    supervisor.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn crash_marks_failed_and_keeps_supervisor_alive() {
    let jar = build_test_jar();
    let port = free_port();
    let mut application = app_config(&jar, port, "");
    application.args = vec!["crash".to_owned()];
    application.restart.enabled = false;
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&config.java, vec![application])
        .await
        .expect("supervisor");

    supervisor.start("sample").await.expect("start");
    wait_for_state(&supervisor, ApplicationState::Failed).await;
    let status = supervisor.status("sample").await.expect("status");
    assert_eq!(status.exit_code, Some(7));
    supervisor.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn redacts_environment_secrets_from_captured_logs() {
    let jar = build_test_jar();
    let port = free_port();
    let mut application = app_config(&jar, port, "");
    application.args = vec![
        "secret".to_owned(),
        "YOOZ_SECRET".to_owned(),
        port.to_string(),
    ];
    application
        .env
        .insert("YOOZ_SECRET".to_owned(), "super-secret-value".to_owned());
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&config.java, vec![application])
        .await
        .expect("supervisor");

    supervisor.start("sample").await.expect("start");
    wait_for_state(&supervisor, ApplicationState::Running).await;
    let logs = supervisor.logs("sample").await.expect("logs").join("\n");
    assert!(
        !logs.contains("super-secret-value"),
        "secret leaked into logs: {logs}"
    );
    supervisor.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn spring_boot_sample_starts_when_jar_is_present() {
    let jar = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../examples/sample-spring-boot/target/sample-spring-boot-0.1.0.jar");
    if !jar.is_file() {
        eprintln!("skipping Spring Boot E2E; sample JAR is not built");
        return;
    }
    let port = free_port();
    let application = AppConfig::parse(&format!(
        r#"
        [[applications]]
        id = "sample"
        jar = "{}"
        auto_start = false
        startup_timeout_seconds = 40
        shutdown_timeout_seconds = 10
        args = ["--server.port={port}"]

        [applications.health]
        type = "http"
        host = "127.0.0.1"
        port = {port}
        path = "/hello"
        interval_seconds = 1
        timeout_seconds = 2
        startup_grace_seconds = 20
        unhealthy_threshold = 3
        healthy_threshold = 1
        "#,
        jar.display().to_string().replace('\\', "\\\\")
    ))
    .expect("config")
    .applications
    .into_iter()
    .next()
    .expect("application");

    let defaults = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&defaults.java, vec![application])
        .await
        .expect("supervisor");
    supervisor.start("sample").await.expect("start");
    wait_for_state(&supervisor, ApplicationState::Running).await;
    supervisor.restart("sample").await.expect("restart");
    wait_for_state(&supervisor, ApplicationState::Running).await;
    supervisor.stop("sample").await.expect("stop");
    wait_for_state(&supervisor, ApplicationState::Stopped).await;
}

#[tokio::test]
async fn required_isolation_is_applied_or_start_fails() {
    let jar = build_test_jar();
    let port = free_port();
    let application = app_config(&jar, port, "jvm_args = [\"-Xmx64m\"]");
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&config.java, vec![application])
        .await
        .expect("supervisor");
    #[cfg(windows)]
    let isolation = yooz_core::IsolationConfig {
        mode: "required".to_owned(),
        memory_bytes: Some(512 * 1024 * 1024),
        cpu_percent: Some(90),
        user: None,
        group: None,
        cgroup: None,
    };
    #[cfg(unix)]
    let isolation = yooz_core::IsolationConfig {
        mode: "required".to_owned(),
        memory_bytes: None,
        cpu_percent: None,
        user: None,
        group: None,
        cgroup: std::env::var("YOOZ_TEST_CGROUP").ok(),
    };
    #[cfg(unix)]
    if isolation.cgroup.is_none() {
        eprintln!(
            "skipping Linux required-isolation start: set YOOZ_TEST_CGROUP to a writable cgroup v2 directory"
        );
        return;
    }
    supervisor.set_isolation(isolation).await;
    supervisor.start("sample").await.expect("start");
    wait_for_state(&supervisor, ApplicationState::Running).await;
    let running = supervisor.status("sample").await.expect("status");
    assert_eq!(running.isolation_mode, "required");
    assert!(running.isolation_applied, "{}", running.isolation_summary);
    assert!(
        !running.isolation_summary.contains("isolation is off"),
        "{}",
        running.isolation_summary
    );
    supervisor.shutdown().await.expect("shutdown");
}

#[tokio::test]
async fn isolation_off_does_not_claim_applied_controls() {
    let jar = build_test_jar();
    let port = free_port();
    let application = app_config(&jar, port, "");
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&config.java, vec![application])
        .await
        .expect("supervisor");
    supervisor.start("sample").await.expect("start");
    wait_for_state(&supervisor, ApplicationState::Running).await;
    let running = supervisor.status("sample").await.expect("status");
    assert_eq!(running.isolation_mode, "off");
    assert!(!running.isolation_applied);
    supervisor.shutdown().await.expect("shutdown");
}

#[cfg(windows)]
#[tokio::test]
async fn windows_required_isolation_rejects_heap_larger_than_job_memory() {
    let jar = build_test_jar();
    let port = free_port();
    let application = app_config(&jar, port, "jvm_args = [\"-Xmx512m\"]");
    let config = AppConfig::parse("").expect("defaults");
    let supervisor = Supervisor::new(&config.java, vec![application])
        .await
        .expect("supervisor");
    supervisor
        .set_isolation(yooz_core::IsolationConfig {
            mode: "required".to_owned(),
            memory_bytes: Some(256 * 1024 * 1024),
            cpu_percent: None,
            user: None,
            group: None,
            cgroup: None,
        })
        .await;
    supervisor.start("sample").await.expect("start accepted");
    wait_for_state(&supervisor, ApplicationState::Failed).await;
    let failed = supervisor.status("sample").await.expect("status");
    let reason = failed.failure_reason.unwrap_or_default();
    assert!(reason.contains("total JVM process memory"), "{reason}");
    assert!(!failed.isolation_applied);
}
