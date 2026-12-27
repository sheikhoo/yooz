//! Management TLS handshake, cookie, and exposure tests.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use rcgen::generate_simple_self_signed;
use rustls::pki_types::{CertificateDer, ServerName};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio_rustls::TlsConnector;
use yooz_api::{bootstrap_store, BoundManagement};
use yooz_core::{install_crypto_provider, AppConfig};
use yooz_manager::Supervisor;

fn temp_dir() -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "yooz-mgmt-tls-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0)
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

fn write_self_signed(dir: &Path) -> (String, String, CertificateDer<'static>) {
    let certified = generate_simple_self_signed(vec!["localhost".to_owned()]).expect("cert");
    let cert_path = dir.join("mgmt.crt");
    let key_path = dir.join("mgmt.key");
    std::fs::write(&cert_path, certified.cert.pem()).expect("cert pem");
    std::fs::write(&key_path, certified.signing_key.serialize_pem()).expect("key pem");
    (
        cert_path.display().to_string().replace('\\', "/"),
        key_path.display().to_string().replace('\\', "/"),
        certified.cert.der().clone(),
    )
}

fn connector(cert: CertificateDer<'static>) -> TlsConnector {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert).expect("root");
    let client = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("protocol versions")
    .with_root_certificates(roots)
    .with_no_client_auth();
    TlsConnector::from(Arc::new(client))
}

async fn https_exchange(
    addr: std::net::SocketAddr,
    connector: &TlsConnector,
    request: &str,
) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut last = String::from("management tls server did not start");
    while tokio::time::Instant::now() < deadline {
        match TcpStream::connect(addr).await {
            Ok(stream) => {
                let name = ServerName::try_from("localhost").expect("name");
                match connector.connect(name, stream).await {
                    Ok(mut tls) => {
                        tls.write_all(request.as_bytes()).await.expect("write");
                        let mut body = String::new();
                        tls.read_to_string(&mut body).await.expect("read");
                        return body;
                    }
                    Err(error) => last = error.to_string(),
                }
            }
            Err(error) => last = error.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    panic!("{last}");
}

#[tokio::test]
async fn management_tls_serves_status_and_sets_secure_cookie() {
    install_crypto_provider();
    let dir = temp_dir();
    let (cert, key, cert_der) = write_self_signed(&dir);
    let database = dir.join("yooz.db");
    let config = AppConfig::parse(&format!(
        r#"
        [server]
        name = "yooz-mgmt-tls"
        http_bind = "127.0.0.1:0"
        management_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5
        management_tls_cert = "{cert}"
        management_tls_key = "{key}"

        [storage]
        data_dir = "{dir}"
        database = "{database}"
        logs_dir = "{dir}"
        artifacts_dir = "{dir}/artifacts"
        staging_dir = "{dir}/staging"
        "#,
        dir = dir.display().to_string().replace('\\', "/"),
        database = database.display().to_string().replace('\\', "/"),
    ))
    .expect("config");
    let (store, stored) = bootstrap_store(&config).expect("store");
    let supervisor = Supervisor::new(&config.java, stored)
        .await
        .expect("supervisor");
    let bound = BoundManagement::bind(config, supervisor, store)
        .await
        .expect("bind");
    let addr = bound.local_addr();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let task = tokio::spawn(async move { bound.run(shutdown_rx).await });
    let client = connector(cert_der);

    let status = https_exchange(
        addr,
        &client,
        "GET /api/v1/auth/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    )
    .await;
    assert!(status.starts_with("HTTP/1.1 200"), "{status}");

    let payload = r#"{"username":"admin","password":"correct-horse-battery"}"#;
    let bootstrap = format!(
        "POST /api/v1/auth/bootstrap HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let _ = https_exchange(addr, &client, &bootstrap).await;
    let login = format!(
        "POST /api/v1/auth/login HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    let login_response = https_exchange(addr, &client, &login).await;
    assert!(
        login_response.starts_with("HTTP/1.1 200"),
        "{login_response}"
    );
    assert!(
        login_response.to_ascii_lowercase().contains("secure"),
        "{login_response}"
    );

    let mut plain = TcpStream::connect(addr).await.expect("plain connect");
    plain
        .write_all(
            b"GET /api/v1/auth/status HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        )
        .await
        .expect("plain write");
    let mut plain_body = Vec::new();
    let _ = tokio::time::timeout(Duration::from_secs(2), plain.read_to_end(&mut plain_body)).await;
    let plain_text = String::from_utf8_lossy(&plain_body);
    assert!(
        !plain_text.contains("bootstrapRequired"),
        "plaintext HTTP must not succeed against the TLS management listener: {plain_text}"
    );

    let _ = shutdown_tx.send(true);
    let _ = task.await;
}

#[tokio::test]
async fn management_tls_rejects_untrusted_certificates() {
    install_crypto_provider();
    let dir = temp_dir();
    let (cert, key, _) = write_self_signed(&dir);
    let other = generate_simple_self_signed(vec!["localhost".to_owned()]).expect("other");
    let database = dir.join("yooz.db");
    let config = AppConfig::parse(&format!(
        r#"
        [server]
        name = "yooz-mgmt-tls-untrusted"
        http_bind = "127.0.0.1:0"
        management_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5
        management_tls_cert = "{cert}"
        management_tls_key = "{key}"

        [storage]
        data_dir = "{dir}"
        database = "{database}"
        logs_dir = "{dir}"
        artifacts_dir = "{dir}/artifacts"
        staging_dir = "{dir}/staging"
        "#,
        dir = dir.display().to_string().replace('\\', "/"),
        database = database.display().to_string().replace('\\', "/"),
    ))
    .expect("config");
    let (store, stored) = bootstrap_store(&config).expect("store");
    let supervisor = Supervisor::new(&config.java, stored)
        .await
        .expect("supervisor");
    let bound = BoundManagement::bind(config, supervisor, store)
        .await
        .expect("bind");
    let addr = bound.local_addr();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let task = tokio::spawn(async move { bound.run(shutdown_rx).await });
    tokio::time::sleep(Duration::from_millis(50)).await;

    let client = connector(other.cert.der().clone());
    let stream = TcpStream::connect(addr).await.expect("connect");
    let name = ServerName::try_from("localhost").expect("name");
    let error = client
        .connect(name, stream)
        .await
        .expect_err("untrusted cert");
    assert!(
        error.to_string().to_lowercase().contains("cert")
            || error.to_string().to_lowercase().contains("unknown")
            || error.to_string().to_lowercase().contains("invalid"),
        "{error}"
    );

    let _ = shutdown_tx.send(true);
    let _ = task.await;
}
