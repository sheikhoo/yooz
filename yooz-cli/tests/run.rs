//! CLI integration tests for `yooz run`.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

fn yooz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_yooz"))
}

fn free_port() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind ephemeral port");
    listener.local_addr().expect("local addr").port()
}

fn write_config(port: u16) -> PathBuf {
    let path = std::env::temp_dir().join(format!("yooz-cli-run-{port}.toml"));
    let data_dir = std::env::temp_dir().join(format!("yooz-cli-run-{port}"));
    let _ = std::fs::create_dir_all(&data_dir);
    let database = data_dir.join("yooz.db");
    let contents = format!(
        r#"
[server]
name = "yooz-cli-test"
http_bind = "127.0.0.1:{port}"
management_bind = "127.0.0.1:0"
shutdown_timeout_seconds = 5

[storage]
data_dir = "{data_dir}"
database = "{database}"
logs_dir = "{data_dir}"

[limits]
max_connections = 16
max_concurrent_requests = 8
max_request_body_bytes = 1024
max_header_bytes = 4096
max_header_count = 32
request_timeout_seconds = 5
idle_timeout_seconds = 5
"#,
        data_dir = data_dir.display().to_string().replace('\\', "/"),
        database = database.display().to_string().replace('\\', "/"),
    );
    std::fs::write(&path, contents).expect("write temp config");
    path
}

struct ServerProcess {
    child: Child,
    config_path: PathBuf,
}

impl Drop for ServerProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_file(&self.config_path);
    }
}

fn wait_for_health(port: u16) -> String {
    let deadline = Instant::now() + Duration::from_secs(5);
    let mut last_error = String::from("server did not become ready");
    while Instant::now() < deadline {
        match health_request(port) {
            Ok(response) => return response,
            Err(error) => last_error = error,
        }
        thread::sleep(Duration::from_millis(50));
    }
    panic!("{last_error}");
}

fn health_request(port: u16) -> Result<String, String> {
    let mut stream = TcpStream::connect(("127.0.0.1", port))
        .map_err(|error| format!("connect failed: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(2)))
        .map_err(|error| format!("timeout setup failed: {error}"))?;
    stream
        .write_all(b"GET /health HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .map_err(|error| format!("write failed: {error}"))?;
    let mut response = String::new();
    stream
        .read_to_string(&mut response)
        .map_err(|error| format!("read failed: {error}"))?;
    Ok(response)
}

#[test]
fn run_serves_health_from_config() {
    let port = free_port();
    let config_path = write_config(port);
    let child = yooz()
        .args(["run", "--config"])
        .arg(&config_path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start yooz run");
    let _server = ServerProcess { child, config_path };

    let response = wait_for_health(port);
    assert!(
        response.starts_with("HTTP/1.1 200"),
        "unexpected health response: {response}"
    );
    assert!(
        response.contains("\"status\":\"ok\"") || response.contains("\"status\": \"ok\""),
        "health body missing status ok: {response}"
    );
}
