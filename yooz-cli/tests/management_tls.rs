//! CLI HTTPS management client tests.

use std::net::TcpListener;
use std::process::{Child, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use rcgen::generate_simple_self_signed;

fn yooz() -> Command {
    Command::new(env!("CARGO_BIN_EXE_yooz"))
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

#[test]
fn cli_https_login_requires_trusted_certificate_and_never_falls_back() {
    let dir = std::env::temp_dir().join(format!("yooz-cli-mgmt-tls-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let certified = generate_simple_self_signed(vec!["localhost".to_owned()]).expect("cert");
    let cert_path = dir.join("mgmt.crt");
    let key_path = dir.join("mgmt.key");
    std::fs::write(&cert_path, certified.cert.pem()).expect("cert");
    std::fs::write(&key_path, certified.signing_key.serialize_pem()).expect("key");
    let http_port = free_port();
    let management_port = free_port();
    let database = dir.join("yooz.db");
    let config_path = dir.join("yooz.toml");
    std::fs::write(
        &config_path,
        format!(
            r#"
[server]
name = "yooz-cli-mgmt-tls"
http_bind = "127.0.0.1:{http_port}"
management_bind = "127.0.0.1:{management_port}"
shutdown_timeout_seconds = 5
management_tls_cert = "{cert}"
management_tls_key = "{key}"

[storage]
data_dir = "{dir}"
database = "{database}"
logs_dir = "{dir}"
"#,
            cert = cert_path.display().to_string().replace('\\', "/"),
            key = key_path.display().to_string().replace('\\', "/"),
            dir = dir.display().to_string().replace('\\', "/"),
            database = database.display().to_string().replace('\\', "/"),
        ),
    )
    .expect("config");

    let create = yooz()
        .args([
            "user",
            "create",
            "--username",
            "admin",
            "--role",
            "SUPER_ADMIN",
        ])
        .args(["--config"])
        .arg(&config_path)
        .env("YOOZ_PASSWORD", "correct-horse-battery")
        .output()
        .expect("user create");
    assert!(
        create.status.success(),
        "{}",
        String::from_utf8_lossy(&create.stderr)
    );

    let child = yooz()
        .args(["run", "--config"])
        .arg(&config_path)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .expect("start");
    let _server = ServerProcess { child };

    let deadline = Instant::now() + Duration::from_secs(8);
    while Instant::now() < deadline {
        if std::net::TcpStream::connect(("127.0.0.1", management_port)).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }

    let untrusted = yooz()
        .args(["login", "--username", "admin"])
        .env("YOOZ_PASSWORD", "correct-horse-battery")
        .env(
            "YOOZ_MANAGEMENT_URL",
            format!("https://localhost:{management_port}"),
        )
        .env_remove("YOOZ_MANAGEMENT_CA")
        .output()
        .expect("untrusted login");
    assert!(!untrusted.status.success());
    let untrusted_err = String::from_utf8_lossy(&untrusted.stderr);
    assert!(
        untrusted_err.contains("HTTPS")
            || untrusted_err.contains("certificate")
            || untrusted_err.contains("TLS"),
        "{untrusted_err}"
    );

    let trusted = yooz()
        .args(["login", "--username", "admin"])
        .env("YOOZ_PASSWORD", "correct-horse-battery")
        .env(
            "YOOZ_MANAGEMENT_URL",
            format!("https://localhost:{management_port}"),
        )
        .env("YOOZ_MANAGEMENT_CA", &cert_path)
        .output()
        .expect("trusted login");
    assert!(
        trusted.status.success(),
        "{}",
        String::from_utf8_lossy(&trusted.stderr)
    );

    let http_fallback = yooz()
        .args(["login", "--username", "admin"])
        .env("YOOZ_PASSWORD", "correct-horse-battery")
        .env(
            "YOOZ_MANAGEMENT_URL",
            format!("http://127.0.0.1:{management_port}"),
        )
        .output()
        .expect("http login");
    assert!(
        !http_fallback.status.success(),
        "HTTP must not succeed against a TLS management listener"
    );
}
