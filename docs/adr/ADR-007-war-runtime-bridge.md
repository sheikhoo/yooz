# ADR-007: WAR runtime bridge over loopback HTTP

- Status: Accepted
- Decision: The Rust Core reaches each WAR runtime through authenticated
  loopback HTTP/1.1 and the existing reverse proxy. JNI is not used.
- Context: ADR-002 assigns Servlet execution to Java. ADR-001 keeps
  public HTTP, TLS, routing, and limits in Rust. Architecture rules
  forbid JNI in the MVP and require any runtime bridge to document
  protocol version, framing, authentication, timeouts, backpressure,
  and compatibility.
- Protocol version: `1`
- Framing: HTTP/1.1 request and response on `127.0.0.1` with streaming
  bodies.
- Authentication: each runtime process receives a random token at
  start. Core sends `X-YOOZ-Runtime-Token`. The runtime rejects missing
  or wrong tokens. Tokens are never logged.
- Headers: `X-YOOZ-Runtime-Protocol: 1`. Forwarded client headers are
  accepted only from the local Core proxy.
- Timeouts: public request, header, and body timeouts apply before and
  during the proxy hop.
- Backpressure: bodies stream. The runtime uses a bounded worker pool
  and must not accept unbounded queued requests.
- Compatibility: protocol version is mandatory. An unknown version
  fails closed.
- Consequences: WAR traffic reuses Core proxy behavior, including no
  automatic retries of non-idempotent requests. The runtime listener is
  not a public or management port.
- Review: Accepted when Phase 9 implementation was explicitly started.
  The Phase 9 runtime implements protocol version 1 on loopback HTTP.
