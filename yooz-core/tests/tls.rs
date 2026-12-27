//! TLS listener integration tests.

use std::sync::Arc;
use std::time::Duration;

use rcgen::generate_simple_self_signed;
use rustls::pki_types::{CertificateDer, ServerName};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::sync::watch;
use tokio_rustls::TlsConnector;
use yooz_core::{install_crypto_provider, AppConfig, BoundServer};

fn write_self_signed(dir: &std::path::Path) -> (String, String, CertificateDer<'static>) {
    let certified = generate_simple_self_signed(vec!["localhost".to_owned()]).expect("cert");
    let cert_path = dir.join("cert.pem");
    let key_path = dir.join("key.pem");
    std::fs::write(&cert_path, certified.cert.pem()).expect("cert pem");
    std::fs::write(&key_path, certified.signing_key.serialize_pem()).expect("key pem");
    (
        cert_path.display().to_string().replace('\\', "/"),
        key_path.display().to_string().replace('\\', "/"),
        certified.cert.der().clone(),
    )
}

#[tokio::test]
async fn application_listener_serves_health_over_tls() {
    install_crypto_provider();
    let dir = std::env::temp_dir().join(format!("yooz-tls-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("dir");
    let (cert, key, cert_der) = write_self_signed(&dir);
    let config = AppConfig::parse(&format!(
        r#"
        [server]
        name = "yooz-tls-test"
        http_bind = "127.0.0.1:0"
        shutdown_timeout_seconds = 5
        tls_cert = "{cert}"
        tls_key = "{key}"
        "#
    ))
    .expect("config");
    let server = BoundServer::bind(config).await.expect("bind");
    let addr = server.local_addr();
    let (shutdown_tx, shutdown_rx) = watch::channel(false);
    let task = tokio::spawn(async move { server.run(shutdown_rx).await });

    let mut roots = rustls::RootCertStore::empty();
    roots.add(cert_der).expect("root");
    let client = rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .expect("protocol versions")
    .with_root_certificates(roots)
    .with_no_client_auth();
    let connector = TlsConnector::from(Arc::new(client));
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    let mut last = String::from("tls server did not start");
    let mut body = String::new();
    while tokio::time::Instant::now() < deadline {
        match TcpStream::connect(addr).await {
            Ok(stream) => {
                let name = ServerName::try_from("localhost").expect("name");
                match connector.connect(name, stream).await {
                    Ok(mut tls) => {
                        tls.write_all(
                            b"GET /health HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
                        )
                        .await
                        .expect("write");
                        tls.read_to_string(&mut body).await.expect("read");
                        break;
                    }
                    Err(error) => last = error.to_string(),
                }
            }
            Err(error) => last = error.to_string(),
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(
        body.contains("\"status\":\"ok\"") || body.contains("\"status\": \"ok\""),
        "{last} {body}"
    );

    let _ = shutdown_tx.send(true);
    let _ = tokio::time::timeout(Duration::from_secs(5), task).await;
    let _ = std::fs::remove_dir_all(dir);
}
