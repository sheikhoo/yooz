# YOOZ System Architecture

## 1. Architectural style

Use a modular monolith for the initial server distribution, with strict
internal module boundaries. Avoid premature microservices. The Console
may be built and deployed independently.

## 2. Logical planes

### Data plane

Handles application traffic: - TCP accept and connection lifecycle - TLS
termination - HTTP parsing and protocol handling - Request validation
and limits - Routing snapshot lookup - Backend selection - Reverse proxy
and response streaming

### Management plane

Handles control operations: - Configuration - Application registry -
Deployments - Process lifecycle - Health checks - Metrics and logs -
Authentication, authorization, audit - Operations and events

### Java execution plane

-   Child JVM process management for executable JARs.
-   Isolated Java WAR runtime: one JVM per WAR, loopback HTTP bridge,
    and a documented Phase 10 Servlet subset. This is not a Servlet
    compatibility claim.

## 3. Component responsibilities

  -----------------------------------------------------------------------
  Component               Language                Responsibility
  ----------------------- ----------------------- -----------------------
  yooz-core               Rust                    HTTP server, routing,
                                                  proxy, TLS

  yooz-manager            Rust                    Process lifecycle,
                                                  health, deployment
                                                  orchestration

  yooz-api                Rust                    Management API and DTOs

  yooz-cli                Rust                    Install, configure,
                                                  run, status, deploy

  yooz-runtime            Java                    Runtime bridge and
                                                  future Servlet
                                                  container

  yooz-console            TypeScript              Web management
                                                  interface
  -----------------------------------------------------------------------

## 4. Request path

1.  Accept connection.
2.  Perform TLS handshake if configured.
3.  Parse HTTP request.
4.  Enforce request/header/body/time limits.
5.  Resolve route using an in-memory immutable routing snapshot.
6.  Select a healthy backend.
7.  Proxy request and stream response.
8.  Record bounded metrics and tracing metadata.

Do not query SQLite or read configuration files per request.
Configuration changes should build a new validated routing snapshot and
atomically replace the old snapshot.

## 5. Control path

The Console calls the Management API. The API validates the request,
checks authorization, creates an operation when work is asynchronous,
and asks the manager to perform the operation. The manager updates
metadata and publishes events. The Console receives events through SSE
or polls operation status.

## 6. Initial process model

-   Each executable JAR runs as a child process.
-   YOOZ tracks PID/process handle, start time, exit code, configured
    JVM args, environment reference, health state, and deployment
    version.
-   Never persist application environment secrets in SQLite as
    plaintext. Encrypt them at rest. TOML configuration remains an
    operator-protected file.
-   Restart policy must include bounded retries and backoff.
-   Shutdown should attempt graceful termination, wait for a configured
    timeout, then force termination if necessary.

## 7. Internal runtime communication

For the initial version, use a local, versioned protocol between Rust
and Java only if a Java helper process is needed. Prefer standard
process arguments, environment variables, health endpoints, and OS
process APIs for executable JAR management. Do not introduce JNI in the
MVP.

If a runtime bridge is introduced, document: - Protocol version -
Message framing - Authentication/integrity assumptions - Timeouts -
Backpressure - Compatibility policy

## 8. Storage

-   TOML: server configuration.
-   SQLite: local metadata, application registry, deployment history,
    operations, audit metadata.
-   Structured rotating files: logs.
-   Bounded in-memory store: short-retention metrics for MVP.
-   Standalone Console: SQLite initially; PostgreSQL may be added when
    multi-user/multi-server scale requires it.

## 9. Reliability

-   Graceful server shutdown.
-   Graceful application shutdown.
-   Health-based routing.
-   Bounded retry and restart policies.
-   Bounded channels and queues.
-   Avoid cascading failures.
-   Do not route to a backend until its health policy passes.
-   Drain active requests before removing a backend when possible.

## 10. Embedded and Standalone

### Embedded

Rust serves static Console assets and Management API on a local
management listener. Default bind address is loopback.

### Standalone

A separate Console manages multiple servers. Phase 11 uses explicitly
configured secure management connections. Each server keeps its own
identity and accounts. A future outbound Agent architecture is preferred
over exposing management ports publicly; see ADR-008.

## 11. Architectural constraints

-   The Console never accesses server internals directly.
-   Data plane and management plane have separate listeners or strict
    route/network isolation.
-   Application traffic must not depend on Console availability.
-   Metrics collection must not become a hot-path bottleneck.
-   The Rust Core and JVM memory must be reported separately.
