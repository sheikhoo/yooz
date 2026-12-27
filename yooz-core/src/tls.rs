//! TLS acceptor loading for application and management listeners.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::sync::Arc;

use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::ServerConfig;
use tokio_rustls::TlsAcceptor;

use crate::error::ServerError;

/// Install the rustls crypto provider once.
pub fn install_crypto_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

/// Load a TLS acceptor from PEM certificate and key paths.
pub fn load_acceptor(cert_path: &str, key_path: &str) -> Result<TlsAcceptor, ServerError> {
    install_crypto_provider();
    let certs = load_certs(cert_path)?;
    let key = load_key(key_path)?;
    let mut config = ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|error| ServerError::Tls(error.to_string()))?
    .with_no_client_auth()
    .with_single_cert(certs, key)
    .map_err(|error| ServerError::Tls(error.to_string()))?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(TlsAcceptor::from(Arc::new(config)))
}

fn load_certs(path: &str) -> Result<Vec<CertificateDer<'static>>, ServerError> {
    let file =
        File::open(path).map_err(|error| ServerError::Tls(format!("read cert {path}: {error}")))?;
    let mut reader = BufReader::new(file);
    rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| ServerError::Tls(format!("parse cert {path}: {error}")))
        .and_then(|certs| {
            if certs.is_empty() {
                Err(ServerError::Tls(format!("no certificates found in {path}")))
            } else {
                Ok(certs)
            }
        })
}

fn load_key(path: &str) -> Result<PrivateKeyDer<'static>, ServerError> {
    let file =
        File::open(path).map_err(|error| ServerError::Tls(format!("read key {path}: {error}")))?;
    let mut reader = BufReader::new(file);
    rustls_pemfile::private_key(&mut reader)
        .map_err(|error| ServerError::Tls(format!("parse key {path}: {error}")))?
        .ok_or_else(|| ServerError::Tls(format!("no private key found in {path}")))
}

/// Return true when both certificate and key paths are present.
pub fn tls_configured(cert: &Option<String>, key: &Option<String>) -> bool {
    cert.as_ref().is_some_and(|value| !value.trim().is_empty())
        && key.as_ref().is_some_and(|value| !value.trim().is_empty())
}

/// Validate that a configured path exists when TLS is requested.
pub fn validate_pem_path(label: &str, path: &str) -> Result<(), crate::error::ConfigError> {
    if path.trim().is_empty() {
        return Err(crate::error::ConfigError::Validation(format!(
            "{label} must not be empty"
        )));
    }
    if !Path::new(path).exists() {
        return Err(crate::error::ConfigError::Validation(format!(
            "{label} '{path}' was not found"
        )));
    }
    Ok(())
}
