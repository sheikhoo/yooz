# Instructions for AI Coding Agents

These instructions are mandatory for Cursor and any other coding agent
working in this repository.

## 1. Work discipline

-   Read the relevant project documents before editing.
-   Work on exactly one phase or explicitly requested task at a time.
-   Do not skip acceptance criteria.
-   Do not start a later phase automatically.
-   Before implementation, inspect the existing repository and summarize
    the plan.
-   Prefer small, reviewable commits and cohesive modules.
-   Never claim a test passed unless you actually ran it and observed
    success.
-   If a command cannot run in the current environment, state why and
    provide the exact command for the developer.
-   Do not fabricate benchmark results, compatibility claims, API
    behavior, or security guarantees.

## 2. Architecture boundaries

-   Rust owns network ingress, HTTP handling, routing, reverse proxy,
    TLS termination, process supervision, management API, configuration
    loading, and server-side observability.
-   Java owns JVM application execution. The future Servlet container is
    implemented in Java unless an approved ADR changes this.
-   The Console is a client of the Management API. It must not read
    server files, SQLite databases, process memory, or internal runtime
    state directly.
-   Application request traffic and management traffic must be logically
    separated.
-   Never put database or filesystem access in the hot request-routing
    path.
-   Keep the Rust Core memory usage separate from JVM and application
    memory in all metrics and benchmarks.

## 3. JAR and WAR truthfulness

-   Initial JAR support means launching executable JARs as child JVM
    processes.
-   Do not describe this as running Java bytecode natively in Rust.
-   A Spring Boot executable JAR may contain Embedded Tomcat. YOOZ does
    not remove that embedded container.
-   Standalone WAR support requires YOOZ's own Servlet container.
-   Do not use Tomcat or Jetty as a hidden production dependency for the
    final WAR runtime.
-   A temporary test adapter may be used only when explicitly documented
    and isolated from production code.
-   Do not claim Jakarta Servlet compatibility without a documented
    compatibility matrix and test evidence.

## 4. Code quality

-   Use stable Rust unless the phase says otherwise.
-   Use workspace dependency versions consistently.
-   Avoid `unwrap()` and `expect()` in production paths. Explain
    justified exceptions.
-   Use structured errors; do not leak internal stack traces or secrets
    to clients.
-   Use async APIs for network I/O. Do not block Tokio worker threads.
-   Bound queues, buffers, request bodies, log buffers, and metric
    retention.
-   Use cancellation-safe and graceful-shutdown patterns.
-   Add unit tests for business logic and integration tests for
    network/API behavior.
-   Keep public APIs documented.
-   Run `cargo fmt --check`,
    `cargo clippy --workspace --all-targets --all-features -- -D warnings`,
    and `cargo test --workspace` when applicable.
-   For Console, run the repository's formatter, linter, type checker,
    and tests.

## 5. Security requirements

-   Management API must bind to loopback by default.
-   Never default to an unauthenticated public management listener.
-   Do not log passwords, tokens, cookies, authorization headers,
    private keys, or sensitive environment values.
-   Validate and normalize paths; prevent path traversal and archive
    extraction traversal.
-   Apply request body, header, connection, timeout, and upload limits.
-   Run applications as non-root/non-administrator identities where
    supported.
-   Treat uploaded artifacts and application configuration as untrusted
    input.
-   Use secure password hashing; never store plaintext passwords.
-   Add authorization checks to every management operation.
-   Use constant-time comparison where appropriate for secrets.
-   Document platform-specific limitations instead of pretending Linux
    and Windows isolation are identical.

## 6. API rules

-   API base path is `/api/v1`.
-   Use consistent JSON error envelopes.
-   Use pagination for collections.
-   Long-running operations return `202 Accepted` and an operation
    resource.
-   Use stable IDs, UTC timestamps, explicit status enums, and
    documented validation.
-   Document APIs with OpenAPI.
-   Add API contract tests.

## 7. Documentation and decisions

-   Update docs when behavior or contracts change.
-   Record material architecture changes as ADRs in `docs/adr/`.
-   Never silently change technology choices, process model, public API
    semantics, or security defaults.
-   If requirements conflict, stop and explain the conflict instead of
    guessing.

## 8. Required response after each task

Report: 1. What changed. 2. Files created or modified. 3. Commands
executed. 4. Test/lint/type-check results. 5. Known limitations. 6.
Whether acceptance criteria passed. 7. Recommended next task within the
current phase.

Do not proceed to the next phase without explicit user instruction.
