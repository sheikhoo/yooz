# Phase 12 security review and threat model

Date: 2026-12-24

This review updates the Phase 8 design review for the current YOOZ
implementation. It is not a penetration test.

## Trust boundaries

- Application traffic is untrusted and stays on the application listener.
- Management traffic stays on a separate listener, loopback by default.
- Uploaded JAR and WAR files are untrusted.
- Console browsers are untrusted clients of `/api/v1`.
- WAR runtime ports stay on loopback and require a per-process token.

## Threats reviewed

| Threat | Current control | Evidence |
| --- | --- | --- |
| Remote unauthenticated management | Default loopback bind; auth required except login/bootstrap/status; non-loopback management bind requires TLS | `rejects_non_loopback_management_bind`, `unauthenticated_management_requests_are_rejected` |
| Privilege escalation | Server-side RBAC | `viewer_cannot_operate` |
| Command injection | JAR launch uses argument arrays, no shell | manager process launch path |
| Path traversal / zip-slip | Name sanitizing and entry checks | artifact unit tests, console traversal tests |
| SSRF via backend config | Backend CIDR allow-list | routing tests |
| Request smuggling | HTTP/1.1 parser limits; hop-by-hop upgrade stripped | core HTTP tests |
| Unbounded resource use | Connection, header, body, upload, metric, and log bounds | config and HTTP tests |
| Secret leakage | Password hashing, token hashing, redaction | auth tests, log redaction tests |
| Session fixation / CSRF | Bearer tokens; cookie mutations require CSRF confirmation | management guard |
| Dependency vulnerabilities | `cargo audit` and `npm audit` | this report |
| Multi-server Console | Remote URLs require HTTPS; per-server login | Phase 11 tests and Console URL checks |

## Dependency findings

- `cargo audit` reported no vulnerability after upgrading `zip` to 9.10.1.
- `rustls-pemfile` 2.2.0 is unmaintained (`RUSTSEC-2025-0134`). No fixed
  upgrade is published. This is a warning, not a critical or high
  vulnerability.
- Console `npm audit` reported 0 vulnerabilities after upgrading Next.js
  to 15.5.31, Vitest to 4.1.12, and overriding PostCSS to 8.5.35.

## Residual risks

- Windows and Linux process isolation are not identical. Job Objects and
  cgroups remain unimplemented.
- Force-killing YOOZ can leave child JVMs running.
- The outbound Agent is not implemented; remote management still needs a
  reachable TLS listener.
- WAR support is a documented subset. HTTP/2 is unimplemented. TCK was
  not executed.
- The project license is still deferred.

## Conclusion

No unresolved critical or high advisory remains in the audited Rust or
Console dependency set. Residual operational risks are documented and
are not treated as closed.
