# Phase 13 Task 1 — WAR Lifecycle Reliability

Date: 2026-12-24  
Scope: WAR lifecycle consistency among Application Manager, WAR
runtime, in-memory router, Deployment Manager, and Supervisor.

This task does not claim Jakarta Servlet compatibility and does not
start later Phase 13 tasks.

## 1. What changed

WAR activation, rollback, delete, crash restart, and configuration
reload now keep runtime state, application state, and public routing
state consistent.

A running WAR is no longer stopped before the replacement runtime is
ready. The candidate JVM starts in a unique extract directory, waits
for readiness and `/__yooz/health`, publishes its loopback address and
runtime token, and the public route is verified. Only then is the
previous JVM drained. Failed activation leaves the previous deployment
and route in place.

## 2. Root causes

1. `apply_deployment_change` stopped the running application, started
   the new artifact, and never republished the WAR route. After
   activation the public listener still pointed at the old loopback
   port and token, which produced HTTP 502 until a manual restart.
2. Extract directories were keyed only by application id. A second
   runtime for the same application would delete the active extract
   directory, so start-new-before-stop-old was impossible.
3. Delete unregistered the process and removed SQLite rows without
   calling `remove_war_runtime`.
4. Supervisor auto-restart spawned a new WAR process with a new port
   and token, but the API router was never notified.
5. `Router::try_reload` compiled only TOML backends and routes, which
   would drop dynamically published WAR routes.
6. Two WAR applications could publish the same context path because
   `upsert_war_runtime` did not run the ambiguous-route check.

## 3. Implementation

- Unique extract directory: `{runtime_root}/{application_id}/{instance}`.
- `spawn_war` waits for the ready file and then for authenticated
  runtime health before returning.
- Supervisor can prepare, abort, or commit a WAR replacement while the
  previous process remains alive.
- Running WAR activation and rollback use that cutover path.
- Start, stop, delete, cutover, and crash restart publish or remove
  the WAR route. Crash restart unpublishes the dead backend immediately
  and republishes only after the replacement runtime is healthy.
- `try_reload` preserves WAR routes. Duplicate WAR context paths are
  rejected.

JAR activation still uses stop-then-start. That path was not the
confirmed 502 defect.

## 4. Files created or modified

- `yooz-core/src/routing.rs`
- `yooz-manager/src/war.rs`
- `yooz-manager/src/supervisor.rs`
- `yooz-manager/src/lib.rs`
- `yooz-api/src/routes.rs`
- `yooz-api/src/server.rs`
- `yooz-cli/src/main.rs`
- `yooz-api/tests/war_lifecycle.rs`
- `docs/03-java-runtime-and-war.md`
- `docs/04-management-api.md`
- `docs/07-configuration-and-operations.md`
- `docs/11-war-container-design.md`
- `docs/INDEX.md`
- `README.md`
- `docs/reports/phase-13-task-1.md`

## 5. Commands executed

``` text
cargo fmt --all
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
mvn -f yooz-runtime/pom.xml test
npm run lint
npm run typecheck
npm test
```

Maven was invoked with the existing 3.9.11 wrapper under
`%USERPROFILE%\.m2\wrapper\dists`. Console commands ran in
`yooz-console`.

## 6. Test results

Observed results:

- `cargo fmt --check`: passed
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed
- `cargo test --workspace`: 93 passed, 0 failed
- `yooz-api/tests/war_lifecycle.rs`: 8 passed
- Maven `yooz-runtime` tests: 8 passed
- Console lint, typecheck, and Vitest: 12 passed

The eight lifecycle tests issued real public HTTP requests:

1. Start WAR, `GET /hello` returned 200 `hello-from-war`.
2. Activate `annotated-hello.war` while running, `GET /hello` returned
   200 `hello-from-annotated-war` without a manual restart.
3. Activate a structurally valid WAR whose servlet class is missing;
   the operation failed and `GET /hello` still returned `hello-from-war`.
4. Rollback restored `hello-from-war` on the public route.
5. Delete returned public `GET /hello` as 404.
6. Killing the WAR JVM caused supervisor restart; the public route
   returned 200 again with a new PID.
7. `/a/id` and `/b/id` stayed isolated for two WAR applications.
8. `Router::try_reload` kept the live WAR route serving `hello-from-war`.

## 7. Known limitations

- A WAR registered at context `/` still matches every unmatched path at
  WAR priority 10. Core continues to serve `/health` locally.
- Nested context paths such as `/apps` and `/apps/v1` remain allowed;
  matching prefers the longer prefix.
- Public route verification for a non-root context accepts any backend
  response other than 401/502/503/504, because the runtime health path
  is `/__yooz/health` and is not prefixed by the context path.
- JAR activation still stops the running process before starting the
  replacement artifact.
- Windows graceful WAR stop can wait up to `shutdown_timeout_seconds`
  after the new route is already live.
- Proxying is still not gated on the Core health flag for every
  backend. This task waits for WAR runtime health before publication.
- Other audit findings outside WAR lifecycle consistency remain open.

## 8. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Activate a running WAR without public 502 | Passed |
| Failed activation keeps the previous route | Passed |
| Rollback restores previous deployment, process, address, token, and route | Passed |
| Delete removes the public route and runtime | Passed |
| Crash restart republishes the new port and token | Passed |
| Multiple WAR routes stay isolated | Passed |
| Reload preserves dynamic WAR routes | Passed |
| Integration tests verify actual HTTP responses | Passed |

## 9. Architectural decisions

These follow the existing WAR design in `docs/11-war-container-design.md`
and ADR-004/ADR-007:

- Brief dual-JVM overlap during WAR cutover, still one active public
  route per application.
- Supervisor holds an optional application `Router` handle so crash
  restart can republish without polling SQLite.

Approval is requested only if the Supervisor-to-Router handle should be
replaced later by an API-owned reconciler. No technology choice, public
API path, or security default was changed.

## 10. Recommended next task

Phase 13 Task 1 is complete. Do not start another Phase 13 task until
explicitly requested. The next reliability item from the audit, if
requested separately, is health-gated proxying for backends generally.
