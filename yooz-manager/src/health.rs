//! Configurable process, TCP, and HTTP health checks.

use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;
use yooz_core::HealthCheckConfig;

/// Destination policy applied before an application health probe connects.
#[derive(Debug, Clone)]
pub struct ProbeAccess {
    /// Allow private hosts listed in `allowed_cidrs`.
    pub allow_private: bool,
    /// CIDRs that private application probes may target.
    pub allowed_cidrs: Vec<String>,
}

impl Default for ProbeAccess {
    fn default() -> Self {
        Self {
            allow_private: false,
            allowed_cidrs: vec![
                "127.0.0.0/8".to_owned(),
                "::1/128".to_owned(),
                "10.0.0.0/8".to_owned(),
                "172.16.0.0/12".to_owned(),
                "192.168.0.0/16".to_owned(),
            ],
        }
    }
}

/// Result of one health probe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeResult {
    /// The application satisfied the configured check.
    Healthy,
    /// The application failed the configured check.
    Unhealthy,
}

/// Run one health probe for an application.
///
/// When `runtime_token` is present, WAR runtime protocol headers are sent.
pub async fn probe(
    config: &HealthCheckConfig,
    process_alive: bool,
    runtime_token: Option<&str>,
) -> ProbeResult {
    probe_with_access(
        config,
        process_alive,
        runtime_token,
        &ProbeAccess::default(),
    )
    .await
}

/// Run one health probe using an explicit destination policy.
pub async fn probe_with_access(
    config: &HealthCheckConfig,
    process_alive: bool,
    runtime_token: Option<&str>,
    access: &ProbeAccess,
) -> ProbeResult {
    if !process_alive {
        return ProbeResult::Unhealthy;
    }
    if config.r#type != "process"
        && yooz_core::application_probe_host_allowed(
            &config.host,
            access.allow_private,
            &access.allowed_cidrs,
        )
        .is_err()
    {
        return ProbeResult::Unhealthy;
    }
    if yooz_core::validate_probe_path(&config.path).is_err() {
        return ProbeResult::Unhealthy;
    }
    match config.r#type.as_str() {
        "process" => ProbeResult::Healthy,
        "tcp" => {
            if tcp_check(config).await {
                ProbeResult::Healthy
            } else {
                ProbeResult::Unhealthy
            }
        }
        "http" => {
            if http_check(config, runtime_token).await {
                ProbeResult::Healthy
            } else {
                ProbeResult::Unhealthy
            }
        }
        _ => ProbeResult::Unhealthy,
    }
}

async fn tcp_check(config: &HealthCheckConfig) -> bool {
    let Some(port) = config.port else {
        return false;
    };
    let address = format!("{}:{port}", config.host);
    timeout(
        Duration::from_secs(config.timeout_seconds),
        TcpStream::connect(address),
    )
    .await
    .ok()
    .and_then(Result::ok)
    .is_some()
}

async fn http_check(config: &HealthCheckConfig, runtime_token: Option<&str>) -> bool {
    let Some(port) = config.port else {
        return false;
    };
    let address = format!("{}:{port}", config.host);
    let timeout_duration = Duration::from_secs(config.timeout_seconds);
    let Ok(Ok(mut stream)) = timeout(timeout_duration, TcpStream::connect(&address)).await else {
        return false;
    };
    let request = match runtime_token {
        Some(token) => format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nX-YOOZ-Runtime-Protocol: 1\r\nX-YOOZ-Runtime-Token: {token}\r\nConnection: close\r\n\r\n",
            config.path, config.host
        ),
        None => format!(
            "GET {} HTTP/1.1\r\nHost: {}\r\nConnection: close\r\n\r\n",
            config.path, config.host
        ),
    };
    if timeout(timeout_duration, stream.write_all(request.as_bytes()))
        .await
        .ok()
        .and_then(Result::ok)
        .is_none()
    {
        return false;
    }
    let mut buffer = vec![0_u8; 1024];
    let Ok(Ok(read)) = timeout(timeout_duration, stream.read(&mut buffer)).await else {
        return false;
    };
    parse_status(&buffer[..read])
        .map(|status| status >= config.expected_status_min && status <= config.expected_status_max)
        .unwrap_or(false)
}

fn parse_status(response: &[u8]) -> Option<u16> {
    let text = std::str::from_utf8(response).ok()?;
    let line = text.lines().next()?;
    let mut parts = line.split_whitespace();
    let _version = parts.next()?;
    parts.next()?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{parse_status, probe, ProbeResult};
    use yooz_core::HealthCheckConfig;

    #[test]
    fn parses_http_status_line() {
        assert_eq!(parse_status(b"HTTP/1.1 204 No Content\r\n"), Some(204));
    }

    #[tokio::test]
    async fn prohibited_hosts_are_not_probed() {
        let mut config = HealthCheckConfig {
            r#type: "tcp".to_owned(),
            host: "169.254.169.254".to_owned(),
            port: Some(80),
            timeout_seconds: 1,
            ..HealthCheckConfig::default()
        };
        assert_eq!(probe(&config, true, None).await, ProbeResult::Unhealthy);
        config.host = "8.8.8.8".to_owned();
        config.port = Some(53);
        assert_eq!(probe(&config, true, None).await, ProbeResult::Unhealthy);
        config.host = "example.com".to_owned();
        assert_eq!(probe(&config, true, None).await, ProbeResult::Unhealthy);
    }

    #[tokio::test]
    async fn loopback_timeout_is_enforced() {
        let config = HealthCheckConfig {
            r#type: "tcp".to_owned(),
            host: "127.0.0.1".to_owned(),
            port: Some(1),
            timeout_seconds: 1,
            ..HealthCheckConfig::default()
        };
        let started = std::time::Instant::now();
        assert_eq!(probe(&config, true, None).await, ProbeResult::Unhealthy);
        assert!(started.elapsed() < std::time::Duration::from_secs(3));
    }
}
