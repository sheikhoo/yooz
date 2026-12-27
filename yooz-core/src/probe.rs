//! Destination policy for health probes.
//!
//! Application process probes are loopback-only unless an operator
//! explicitly allows private addresses already listed in
//! `proxy.allowed_backend_cidrs`. Cloud metadata and link-local
//! addresses are never valid probe destinations.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

/// Return whether an IP must never be used as a probe or backend target.
pub fn is_blocked_probe_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(address) => {
            address.is_unspecified()
                || address.is_broadcast()
                || address.is_multicast()
                || address.is_link_local()
                || address.octets() == [169, 254, 169, 254]
                || address.octets() == [100, 100, 100, 200]
        }
        IpAddr::V6(address) => {
            address.is_unspecified()
                || address.is_multicast()
                || address.is_unicast_link_local()
                || address == Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)
        }
    }
}

/// Parse `localhost` or an IP literal. Hostnames are rejected.
pub fn parse_probe_host(host: &str) -> Option<IpAddr> {
    let trimmed = host.trim();
    if trimmed.eq_ignore_ascii_case("localhost") {
        return Some(IpAddr::V4(Ipv4Addr::LOCALHOST));
    }
    trimmed.parse().ok()
}

/// Reject malformed hosts and blocked addresses without applying CIDR policy.
pub fn validate_application_probe_host_format(host: &str) -> Result<(), String> {
    if host
        .bytes()
        .any(|byte| matches!(byte, b'\r' | b'\n' | b' ' | b'/'))
    {
        return Err("health.host contains invalid characters".to_owned());
    }
    let Some(ip) = parse_probe_host(host) else {
        return Err("health.host must be localhost or an IP address".to_owned());
    };
    if is_blocked_probe_ip(ip) {
        return Err("health.host is a blocked metadata or link-local address".to_owned());
    }
    Ok(())
}

/// Validate an application health-check host against the probe policy.
pub fn application_probe_host_allowed(
    host: &str,
    allow_private: bool,
    allowed_cidrs: &[String],
) -> Result<(), String> {
    validate_application_probe_host_format(host)?;
    let Some(ip) = parse_probe_host(host) else {
        return Err("health.host must be localhost or an IP address".to_owned());
    };
    if ip.is_loopback() {
        return Ok(());
    }
    if !allow_private {
        return Err("health.host must be a loopback address".to_owned());
    }
    if allowed_cidrs
        .iter()
        .any(|cidr| crate::routing::cidr_contains(cidr, ip).unwrap_or(false))
    {
        Ok(())
    } else {
        Err("health.host is not in proxy.allowed_backend_cidrs".to_owned())
    }
}

/// Validate an HTTP probe path so it cannot inject headers.
pub fn validate_probe_path(path: &str) -> Result<(), String> {
    if !path.starts_with('/')
        || path
            .bytes()
            .any(|byte| matches!(byte, b'\r' | b'\n' | b' ' | b'\t'))
    {
        return Err("health.path must be a single HTTP path starting with '/'".to_owned());
    }
    Ok(())
}

/// Return whether a Core backend probe may open this address.
pub fn backend_probe_allowed(address: SocketAddr, require_loopback: bool) -> bool {
    if address.port() == 0 || is_blocked_probe_ip(address.ip()) {
        return false;
    }
    !require_loopback || address.ip().is_loopback()
}

#[cfg(test)]
mod tests {
    use super::{
        application_probe_host_allowed, backend_probe_allowed, is_blocked_probe_ip,
        validate_probe_path,
    };
    use std::net::{IpAddr, Ipv4Addr, SocketAddr};

    #[test]
    fn loopback_hosts_are_allowed() {
        assert!(application_probe_host_allowed("127.0.0.1", false, &[]).is_ok());
        assert!(application_probe_host_allowed("localhost", false, &[]).is_ok());
        assert!(application_probe_host_allowed("::1", false, &[]).is_ok());
    }

    #[test]
    fn metadata_and_public_hosts_are_rejected() {
        assert!(application_probe_host_allowed(
            "169.254.169.254",
            true,
            &["169.254.0.0/16".into()]
        )
        .is_err());
        assert!(application_probe_host_allowed("8.8.8.8", false, &["0.0.0.0/0".into()]).is_err());
        assert!(application_probe_host_allowed("example.com", false, &[]).is_err());
        assert!(application_probe_host_allowed("10.0.0.8", false, &["10.0.0.0/8".into()]).is_err());
        assert!(is_blocked_probe_ip(IpAddr::V4(Ipv4Addr::new(
            169, 254, 169, 254
        ))));
    }

    #[test]
    fn private_hosts_require_explicit_policy() {
        assert!(application_probe_host_allowed("10.1.2.3", true, &["10.0.0.0/8".into()]).is_ok());
        assert!(validate_probe_path("/health").is_ok());
        assert!(validate_probe_path("/health\r\nX-Injected: 1").is_err());
        assert!(!backend_probe_allowed(
            SocketAddr::from(([169, 254, 169, 254], 80)),
            false
        ));
        assert!(backend_probe_allowed(
            SocketAddr::from(([127, 0, 0, 1], 19001)),
            true
        ));
        assert!(!backend_probe_allowed(
            SocketAddr::from(([10, 0, 0, 8], 8080)),
            true
        ));
    }
}
