# ADR-008: Outbound Agent for future multi-server scale

- Status: Accepted
- Decision: Phase 11 manages remote YOOZ instances by direct,
  authenticated Management API connections. A future outbound Agent is
  the preferred scale path and is not implemented in this phase.
- Context: Standalone Console needs to monitor more than one server.
  Architecture requires remote management to be encrypted and
  authenticated, and prefers not to expose management ports publicly.
- Phase 11 connection model:
  - Each server keeps its own users, roles, and sessions.
  - The Console stores registered management URLs in the browser.
  - Loopback HTTP remains allowed for local test servers.
  - Non-loopback management URLs must use HTTPS.
  - Remote management binds still require management TLS.
  - CORS remains loopback-only unless `server.console_origins` lists an
    explicit origin. Wildcard origins are rejected.
- Future Agent:
  - Each YOOZ instance would open an outbound TLS connection to a
    control plane.
  - The management listener could stay loopback-only.
  - The Agent would multiplex authenticated management operations and
    health without requiring inbound public management ports.
  - Agent identity, enrollment, and authorization need a later ADR
    before implementation.
- Consequences: Phase 11 can manage explicitly reachable servers now.
  Operators must keep remote management on TLS with authentication.
  Public unauthenticated management endpoints remain forbidden.
