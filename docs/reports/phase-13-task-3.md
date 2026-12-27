# Phase 13 Task 3 — JAR Management API Route Publication

Date: 2026-12-27  
Scope: publish and remove public routes for executable JAR applications
created or activated through the Management API. This task does not
claim that every JAR is an HTTP server, and it does not start Task 4.

## 1. What was inspected

- `yooz-api` create, start, stop, restart, delete, and deployment sync.
- `yooz-manager` supervisor spawn, health, crash restart, and WAR route
  publish path.
- `yooz-core` router, reload preservation, and CIDR allow-list.
- `yooz-cli` `run` WAR republish path.
- Sample Spring Boot JAR: embedded server, `/hello`, configurable port.
- Task 1 WAR lifecycle tests and Task 2 health-gate tests.

## 2. What changed

API-created JAR applications can now become reachable on the public
listener without manual TOML routes.

Publication happens only when all of these are true:

- `artifactType` is `EXECUTABLE_JAR`.
- `backendAddress` is an allowed `IP:port`.
- The supervisor reports `RUNNING`.
- The backend address accepts a TCP connection.

A JAR without `backendAddress` is still supervised as a process and is
not routed. Failed start, stop, delete, and crash remove any published
`jar-` route. Crash restart and configuration reload restore or keep
the route. WAR publication is unchanged.

## 3. Files created or modified

- `yooz-core/src/config.rs`
- `yooz-core/src/health.rs`
- `yooz-core/src/routing.rs`
- `yooz-manager/src/supervisor.rs`
- `yooz-manager/src/lib.rs`
- `yooz-api/src/models.rs`
- `yooz-api/src/store.rs`
- `yooz-api/src/routes.rs`
- `yooz-api/tests/jar_lifecycle.rs`
- `yooz-cli/src/main.rs`
- `docs/03-java-runtime-and-war.md`
- `docs/04-management-api.md`
- `docs/07-configuration-and-operations.md`
- `yooz.toml`
- `docs/reports/phase-13-task-3.md`

## 4. Architectural decisions

- Dynamic JAR routes use identifiers `jar-{applicationId}` and are
  preserved across reload the same way as `war-` routes.
- The public prefix is the application `context_path` (default `/`).
  The prefix is not stripped, so the JAR keeps its own URL space.
- JAR routes use priority `0`. WAR routes keep priority `10`. A more
  specific static route therefore still wins over a JAR catch-all.
- Two published applications cannot share the same context path.
- Core health checks are enabled for a published JAR backend. The
  supervisor still uses the application health policy to decide
  `RUNNING`.
- YOOZ does not inspect JAR contents to discover a listen port.
  Operators must supply `backendAddress` when the process embeds HTTP.

## 5. Security implications

- `backendAddress` must be an IP socket address with a non-zero port.
- The address must be inside `proxy.allowed_backend_cidrs`.
- Publication waits for process health and a TCP accept. A failed JVM
  start does not publish a route.
- Runtime WAR tokens are not used for JAR hops.

## 6. Commands executed

``` text
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
mvn -f yooz-runtime/pom.xml test
mvn -f examples/war-fixtures/pom.xml test
mvn -f examples/sample-spring-boot/pom.xml test
npm run lint
npm run typecheck
npm test
```

`JAVA_HOME` was set to `C:\Program Files\Java\jdk-21` for Maven and
Java process tests.

## 7. Actual test results

- `cargo fmt --check`: passed
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed
- `cargo test --workspace`: 124 passed, 0 failed
  - JAR lifecycle integration tests: 7 passed
  - WAR lifecycle integration tests: 8 passed
  - health-gate integration tests: 12 passed
- Maven `yooz-runtime`: 8 passed
- Console lint, typecheck, and Vitest: 12 passed

## 8. Known limitations

- YOOZ does not auto-detect a JAR listen port.
- A JAR that is not an HTTP server must omit `backendAddress`.
- JAR activation still stops the running process before starting the
  replacement artifact.
- A published JAR at `/` conflicts with a static TOML route that also
  uses prefix `/` and priority `0`.
- Application health-check host SSRF remains a Task 8 item.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| API-created JAR reachable without TOML routes | Passed |
| Failed activation publishes no route | Passed |
| Delete removes the route | Passed |
| Stop removes the route; start restores it | Passed |
| Crash restart restores the route | Passed |
| Reload preserves the JAR route | Passed |
| JAR without `backendAddress` is not routed | Passed |
| Existing WAR lifecycle tests continue passing | Passed |

## 10. Remaining risks

- If the JVM becomes `RUNNING` before the embedded server binds,
  publication waits for TCP readiness during lifecycle operations.
  A later supervisor health tick republishes if the first attempt was
  too early.
- Task 4 archive limits and later isolation work are still open.

## 11. Recommended next task

Phase 13 Task 4 — Archive extraction security and archive bomb
protection.
