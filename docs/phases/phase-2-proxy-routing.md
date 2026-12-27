# Phase 2 --- Reverse Proxy and Routing

## Objective

Proxy requests to one or more configured HTTP backends.

## Tasks

-   Define route and backend schemas.
-   Define route precedence and conflict validation.
-   Implement immutable routing snapshot.
-   Implement streaming reverse proxy.
-   Implement connect/read/write/overall timeouts.
-   Define Host and forwarded-header behavior.
-   Add backend health state.
-   Add integration tests.

## Security

-   Trust forwarded headers only from configured proxy peers.
-   Prevent SSRF by validating allowed backend addresses according to
    deployment policy.
-   Apply request limits before proxying.
-   Do not automatically retry unsafe methods.

## Acceptance

A sample backend receives requests through YOOZ, streaming works, and
invalid route reload leaves the last valid snapshot active.
