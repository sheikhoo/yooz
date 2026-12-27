# Phase 11 --- Standalone Multi-Server Console

## Objective

Manage multiple YOOZ instances from the Console without exposing an
unauthenticated management endpoint.

## Scope

- Persistent server identity on each YOOZ instance
- Console registration of management URLs
- Direct authenticated connections to each Management API
- HTTPS required for remote management URLs
- Per-server login, token, and role
- Connection health and disconnected representation
- Multi-server navigation
- Configurable CORS origins for a standalone Console host
- Outbound Agent architecture design for future scale

## Out of scope

- Implementing the outbound Agent
- A public unauthenticated management listener
- Sharing one login session across independent servers
- Phase 12 release packaging

## Acceptance

Multiple test servers can be monitored and managed. Remote management
stays encrypted and authenticated. Disconnected servers are clearly
represented. No public unauthenticated management endpoint is added.
