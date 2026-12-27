//! End-to-end test that a sample WAR is reachable through YOOZ.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn free_port() -> u16 {
    TcpListener::bind("127.0.0.1:0")
        .expect("bind")
        .local_addr()
        .expect("addr")
        .port()
}

struct ServerProcess {
    child: Child,
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn http_get(port: u16, path: &str) -> Result<(u16, String), String> {
    let mut stream =
        TcpStream::connect(("127.0.0.1", port)).map_err(|error| format!("connect: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|error| format!("timeout: {error}"))?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .map_err(|error| format!("write: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("read: {error}"))?;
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
    Ok((status, body))
}

#[test]
fn run_proxies_minimal_hello_war() {
    let runtime = repo_root()
        .join("yooz-runtime")
        .join("target")
        .join("yooz-runtime.jar");
    let war = repo_root()
        .join("examples")
        .join("war-fixtures")
        .join("minimal-hello")
        .join("target")
        .join("minimal-hello.war");
    if !runtime.is_file() || !war.is_file() {
        panic!(
            "build WAR fixtures and yooz-runtime before this test: mvn -f yooz-runtime/pom.xml package"
        );
    }

    let port = free_port();
    let data_dir = std::env::temp_dir().join(format!("yooz-cli-war-{port}"));
    std::fs::create_dir_all(&data_dir).expect("data dir");
    let config_path = data_dir.join("yooz.toml");
    let contents = format!(
        r#"
[server]
name = "yooz-war-test"
http_bind = "127.0.0.1:{port}"
management_bind = "127.0.0.1:0"
shutdown_timeout_seconds = 5

[storage]
data_dir = "{data}"
database = "{database}"
logs_dir = "{data}"

[[applications]]
id = "hello"
artifact_type = "WAR"
jar = "{war}"
auto_start = true
startup_timeout_seconds = 30
shutdown_timeout_seconds = 5

[applications.restart]
enabled = false
"#,
        data = data_dir.display().to_string().replace('\\', "/"),
        database = data_dir
            .join("yooz.db")
            .display()
            .to_string()
            .replace('\\', "/"),
        war = war.display().to_string().replace('\\', "/"),
    );
    std::fs::write(&config_path, contents).expect("config");

    let child = Command::new(env!("CARGO_BIN_EXE_yooz"))
        .args(["run", "--config"])
        .arg(&config_path)
        .env("YOOZ_RUNTIME_JAR", &runtime)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start yooz");
    let _server = ServerProcess { child };

    let deadline = Instant::now() + Duration::from_secs(40);
    let mut last = String::from("WAR route not ready");
    while Instant::now() < deadline {
        match http_get(port, "/hello") {
            Ok((200, body)) if body.contains("hello-from-war") => {
                let (status, _) = http_get(port, "/WEB-INF/web.xml").expect("webinf");
                assert_eq!(status, 404);
                return;
            }
            Ok((status, body)) => last = format!("status={status} body={body}"),
            Err(error) => last = error,
        }
        thread::sleep(Duration::from_millis(200));
    }
    panic!("{last}");
}
