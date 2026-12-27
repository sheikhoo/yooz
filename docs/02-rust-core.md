# Rust Core Specification

## 1. Stack

-   Stable Rust
-   Tokio
-   Hyper
-   Tower
-   Rustls
-   Axum for Management API
-   Serde
-   Tracing
-   Clap
-   TOML configuration
-   SQLx or another reviewed SQLite library (choose and record in ADR)

Do not add dependencies without checking maintenance status, license,
security posture, and platform support.

## 2. Initial modules

``` text
yooz-core/
  src/
    lib.rs
    server/
    connection/
    http/
    routing/
    proxy/
    tls/
    limits/
    shutdown/
    telemetry/
```

The exact crate split may evolve, but module ownership must remain
clear.

## 3. HTTP requirements

MVP: - HTTP/1.1 - Keep-Alive - Request/response streaming - Correct
handling of content length and chunked transfer - Connection and request
timeouts - Header count/size limits - Request body limit - Graceful
shutdown - Clear error mapping

Later: - HTTP/2 - WebSocket proxying - HTTP/3 investigation

## 4. Routing

A route includes: - route ID - host match (exact/wildcard policy
documented) - path prefix or exact match - backend/application ID -
strip-prefix behavior - allowed methods (optional) - timeout policy -
request body limit override (optional)

Define deterministic route precedence. Reject ambiguous conflicting
configuration unless precedence is explicit.

Routing updates: 1. Parse configuration. 2. Validate all routes and
backend references. 3. Build a new immutable snapshot. 4. Atomically
publish the snapshot. 5. Retain the old snapshot until in-flight readers
finish.

## 5. Reverse proxy

MVP: - HTTP backend - Preserve or explicitly rewrite Host header
according to config - Forwarded headers policy - Connection pooling -
Request/response streaming - Backend connect/read/write timeouts -
Health-aware backend selection. When active checks are enabled,
unhealthy backends receive no new requests and the listener returns
HTTP 503 if the matched backend is ineligible. In-flight requests are
not cancelled solely by a later health change. - No automatic retry for non-idempotent
requests unless explicitly safe

## 6. Resource limits

Configurable: - max concurrent connections - max concurrent requests -
max header bytes - max header count - max request body bytes - connect
timeout - request timeout - idle timeout - bounded internal channels

All limits must have safe defaults and validation.

## 7. TLS

-   Rustls
-   TLS 1.2+ baseline
-   Configurable certificate and private key paths
-   Certificate parsing and startup validation
-   Never log private key contents
-   Reload strategy documented
-   Management listener TLS policy separate from application listener

## 8. Errors

Use typed internal errors and a stable external error envelope. Avoid
exposing filesystem paths, stack traces, secrets, or internal
implementation details.

## 9. Observability

-   Structured tracing spans
-   Request ID propagation
-   Application/server labels
-   Bounded metric cardinality
-   No secrets in span fields
-   Sampling policy for high-volume request traces

## 10. Testing

-   Unit tests for route matching and config validation
-   Integration tests with local mock backends
-   Streaming tests
-   Timeout tests
-   Connection shutdown tests
-   Malformed request tests
-   Load tests after functional correctness
