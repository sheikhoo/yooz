# Phase 1 --- Minimal HTTP Core

## Objective

Build the first runnable YOOZ server.

## Implementation

-   Tokio runtime.
-   Hyper HTTP/1.1 server.
-   Configurable bind address.
-   `/health` endpoint.
-   Structured request logging and request IDs.
-   Graceful shutdown.
-   Safe limits and timeouts.

## Configuration

Support a minimal TOML configuration with server bind, shutdown timeout,
and request limits. Validate all values at startup.

## Tests

-   Health returns 200 and JSON.
-   Unknown path returns 404.
-   Invalid/malformed requests are handled safely.
-   Oversized headers/body are rejected.
-   Shutdown stops accepting new connections and exits within configured
    timeout.

## Acceptance

A developer can run `yooz run --config ./yooz.toml`, call `/health`, and
stop the process cleanly.
