//! Loopback Management API client for operator CLI commands.

use std::env;
use std::fs;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rustls::pki_types::{CertificateDer, ServerName};
use rustls::{ClientConfig, ClientConnection, RootCertStore, StreamOwned};

const DEFAULT_MANAGEMENT_URL: &str = "http://127.0.0.1:9090";

/// Resolve the management base URL from the environment.
pub fn management_url() -> String {
    env::var("YOOZ_MANAGEMENT_URL").unwrap_or_else(|_| DEFAULT_MANAGEMENT_URL.to_owned())
}

/// Read the bearer token required by management commands.
pub fn require_token() -> Result<String, String> {
    env::var("YOOZ_TOKEN").map_err(|_| {
        "YOOZ_TOKEN must be set. Run `yooz login --username <name>` and export the token."
            .to_owned()
    })
}

/// Authenticate and return a session token. The password is never printed.
pub fn login(username: &str) -> Result<String, String> {
    let password =
        env::var("YOOZ_PASSWORD").map_err(|_| "YOOZ_PASSWORD must be set to log in".to_owned())?;
    let body = serde_json::json!({ "username": username, "password": password }).to_string();
    let (status, response) = request(
        "POST",
        "/api/v1/auth/login",
        None,
        Some(("application/json", body.as_bytes())),
    )?;
    if status != 200 {
        return Err(format!("login failed ({status}): {response}"));
    }
    let value: serde_json::Value = serde_json::from_str(&response)
        .map_err(|error| format!("invalid login response: {error}"))?;
    value
        .get("token")
        .and_then(|token| token.as_str())
        .map(ToOwned::to_owned)
        .ok_or_else(|| "login response did not include a token".to_owned())
}

/// Call an authenticated JSON management endpoint.
pub fn api_json(method: &str, path: &str, body: Option<&str>) -> Result<String, String> {
    let token = require_token()?;
    let payload = body.map(|value| ("application/json", value.as_bytes()));
    let (status, response) = request(method, path, Some(&token), payload)?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "management API {method} {path} failed ({status}): {response}"
        ));
    }
    Ok(response)
}

/// Wait until a Management API operation reaches a terminal status.
pub fn wait_for_operation(accepted: &str) -> Result<String, String> {
    let value: serde_json::Value = serde_json::from_str(accepted)
        .map_err(|error| format!("invalid accepted operation: {error}"))?;
    let operation_id = value
        .get("operationId")
        .and_then(|id| id.as_str())
        .ok_or_else(|| "accepted response did not include an operationId".to_owned())?;
    let path = format!("/api/v1/operations/{operation_id}");
    let deadline = std::time::Instant::now() + Duration::from_secs(90);
    loop {
        let body = api_json("GET", &path, None)?;
        let status = serde_json::from_str::<serde_json::Value>(&body)
            .ok()
            .and_then(|value| {
                value
                    .get("status")
                    .and_then(|status| status.as_str())
                    .map(ToOwned::to_owned)
            })
            .ok_or_else(|| "operation response did not include a status".to_owned())?;
        match status.as_str() {
            "SUCCEEDED" => return Ok(body),
            "FAILED" | "CANCELLED" => {
                return Err(format!(
                    "operation {operation_id} ended as {status}: {body}"
                ));
            }
            _ => {
                if std::time::Instant::now() >= deadline {
                    return Err(format!(
                        "operation {operation_id} did not finish within 90 seconds"
                    ));
                }
                std::thread::sleep(Duration::from_millis(250));
            }
        }
    }
}

/// Upload an artifact as a deployment.
pub fn upload_deployment(
    application_id: &str,
    file_path: &Path,
    version: Option<&str>,
) -> Result<String, String> {
    let token = require_token()?;
    let bytes = fs::read(file_path).map_err(|error| format!("failed to read artifact: {error}"))?;
    let file_name = file_path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| "artifact file name must be valid UTF-8".to_owned())?;
    if file_name.contains(['"', '\r', '\n']) {
        return Err("artifact file name contains unsupported characters".to_owned());
    }
    let boundary = "yooz-cli-boundary";
    let mut body = Vec::new();
    push_field(&mut body, boundary, "applicationId", application_id);
    if let Some(version) = version.filter(|value| !value.is_empty()) {
        push_field(&mut body, boundary, "version", version);
    }
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!(
            "Content-Disposition: form-data; name=\"file\"; filename=\"{file_name}\"\r\nContent-Type: application/octet-stream\r\n\r\n"
        )
        .as_bytes(),
    );
    body.extend_from_slice(&bytes);
    body.extend_from_slice(b"\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let content_type = format!("multipart/form-data; boundary={boundary}");
    let (status, response) = request(
        "POST",
        "/api/v1/deployments",
        Some(&token),
        Some((content_type.as_str(), body.as_slice())),
    )?;
    if status != 201 && status != 200 {
        return Err(format!("deployment upload failed ({status}): {response}"));
    }
    Ok(response)
}

fn push_field(body: &mut Vec<u8>, boundary: &str, name: &str, value: &str) {
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        format!("Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{value}\r\n").as_bytes(),
    );
}

fn request(
    method: &str,
    path: &str,
    token: Option<&str>,
    body: Option<(&str, &[u8])>,
) -> Result<(u16, String), String> {
    let url = management_url();
    let parsed = parse_management_url(&url)?;
    let mut stream = TcpStream::connect((parsed.host.as_str(), parsed.port))
        .map_err(|error| format!("cannot reach management API at {url}: {error}"))?;
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| format!("failed to set read timeout: {error}"))?;
    stream
        .set_write_timeout(Some(Duration::from_secs(30)))
        .map_err(|error| format!("failed to set write timeout: {error}"))?;

    let payload = body.map(|(_, bytes)| bytes).unwrap_or(&[]);
    let mut request = format!(
        "{method} {}{path} HTTP/1.1\r\nHost: {}:{}\r\nAccept: application/json\r\nConnection: close\r\n",
        parsed.prefix, parsed.host, parsed.port
    );
    if let Some(token) = token {
        request.push_str(&format!("Authorization: Bearer {token}\r\n"));
    }
    if let Some((content_type, _)) = body {
        request.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    request.push_str(&format!("Content-Length: {}\r\n\r\n", payload.len()));

    if parsed.tls {
        let mut tls = tls_connect(stream, &parsed.host).map_err(|error| {
            format!(
                "management HTTPS connection to {url} failed: {error}. HTTP fallback is disabled"
            )
        })?;
        tls.write_all(request.as_bytes())
            .and_then(|_| tls.write_all(payload))
            .map_err(|error| format!("failed to write management request: {error}"))?;
        let mut raw = Vec::new();
        tls.read_to_end(&mut raw)
            .map_err(|error| format!("failed to read management response: {error}"))?;
        parse_http_response(&raw)
    } else {
        stream
            .write_all(request.as_bytes())
            .and_then(|_| stream.write_all(payload))
            .map_err(|error| format!("failed to write management request: {error}"))?;
        let mut raw = Vec::new();
        stream
            .read_to_end(&mut raw)
            .map_err(|error| format!("failed to read management response: {error}"))?;
        parse_http_response(&raw)
    }
}

#[derive(Debug)]
struct ManagementUrl {
    host: String,
    port: u16,
    prefix: String,
    tls: bool,
}

fn parse_management_url(url: &str) -> Result<ManagementUrl, String> {
    let trimmed = url.trim().trim_end_matches('/');
    let (tls, rest, default_port) = if let Some(rest) = trimmed.strip_prefix("https://") {
        (true, rest, 443)
    } else if let Some(rest) = trimmed.strip_prefix("http://") {
        (false, rest, 80)
    } else {
        return Err("management URL must start with http:// or https://".to_owned());
    };
    let (authority, prefix) = match rest.split_once('/') {
        Some((authority, path)) => (authority, format!("/{path}")),
        None => (rest, String::new()),
    };
    let (host, port) = match authority.split_once(':') {
        Some((host, port)) => {
            let port = port
                .parse::<u16>()
                .map_err(|_| format!("invalid management port in {url}"))?;
            (host.to_owned(), port)
        }
        None => (authority.to_owned(), default_port),
    };
    if host.is_empty() {
        return Err("management URL host must not be empty".to_owned());
    }
    let loopback = host == "127.0.0.1" || host == "localhost" || host == "::1";
    if !tls && !loopback {
        return Err("remote management URLs must use https://".to_owned());
    }
    Ok(ManagementUrl {
        host,
        port,
        prefix,
        tls,
    })
}

fn tls_connect(
    stream: TcpStream,
    host: &str,
) -> Result<StreamOwned<ClientConnection, TcpStream>, String> {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
    let mut roots = RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    if let Ok(path) = env::var("YOOZ_MANAGEMENT_CA") {
        for cert in load_ca_certs(&path)? {
            roots
                .add(cert)
                .map_err(|error| format!("invalid certificate in YOOZ_MANAGEMENT_CA: {error}"))?;
        }
    }
    let config = ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .map_err(|error| error.to_string())?
    .with_root_certificates(roots)
    .with_no_client_auth();
    let server_name = ServerName::try_from(host.to_owned())
        .map_err(|_| format!("invalid TLS server name '{host}'"))?;
    let connection = ClientConnection::new(Arc::new(config), server_name)
        .map_err(|error| format!("failed to start TLS: {error}"))?;
    let mut tls = StreamOwned::new(connection, stream);
    tls.conn
        .complete_io(&mut tls.sock)
        .map_err(|error| format!("TLS handshake or certificate validation failed: {error}"))?;
    Ok(tls)
}

fn load_ca_certs(path: &str) -> Result<Vec<CertificateDer<'static>>, String> {
    let file = fs::File::open(path)
        .map_err(|error| format!("cannot read YOOZ_MANAGEMENT_CA '{path}': {error}"))?;
    let mut reader = std::io::BufReader::new(file);
    rustls_pemfile::certs(&mut reader)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| format!("cannot parse YOOZ_MANAGEMENT_CA '{path}': {error}"))
        .and_then(|certs| {
            if certs.is_empty() {
                Err(format!(
                    "YOOZ_MANAGEMENT_CA '{path}' contains no certificates"
                ))
            } else {
                Ok(certs)
            }
        })
}

fn parse_http_response(raw: &[u8]) -> Result<(u16, String), String> {
    let text = String::from_utf8_lossy(raw);
    let (headers, body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| "management API returned a malformed HTTP response".to_owned())?;
    let status = headers
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| "management API returned a malformed status line".to_owned())?;
    let chunked = headers.lines().any(|line| {
        line.to_ascii_lowercase().starts_with("transfer-encoding:")
            && line.to_ascii_lowercase().contains("chunked")
    });
    let decoded = if chunked {
        decode_chunked(body)?
    } else {
        body.to_owned()
    };
    Ok((status, decoded))
}

fn decode_chunked(body: &str) -> Result<String, String> {
    let mut rest = body;
    let mut decoded = String::new();
    loop {
        let (size_line, after_size) = rest
            .split_once("\r\n")
            .ok_or_else(|| "chunked management response was truncated".to_owned())?;
        let size = usize::from_str_radix(size_line.trim(), 16)
            .map_err(|_| "chunked management response had an invalid size".to_owned())?;
        if size == 0 {
            return Ok(decoded);
        }
        if after_size.len() < size + 2 {
            return Err("chunked management response was truncated".to_owned());
        }
        decoded.push_str(&after_size[..size]);
        rest = &after_size[size + 2..];
    }
}

#[cfg(test)]
mod tests {
    use super::parse_management_url;

    #[test]
    fn accepts_https_and_rejects_remote_http() {
        let https = parse_management_url("https://mgmt.example:9090").expect("https");
        assert!(https.tls);
        assert_eq!(https.host, "mgmt.example");
        assert_eq!(https.port, 9090);
        let remote_http =
            parse_management_url("http://mgmt.example:9090").expect_err("remote http");
        assert!(remote_http.contains("https://"));
        let loopback = parse_management_url("http://127.0.0.1:9090").expect("loopback");
        assert!(!loopback.tls);
    }

    #[test]
    fn rejects_unknown_schemes() {
        let error = parse_management_url("ftp://127.0.0.1:9090").expect_err("scheme");
        assert!(error.contains("http:// or https://"));
    }
}
