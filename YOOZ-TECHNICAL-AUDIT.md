# YOOZ Technical Audit

Date: 2026-12-24  
Scope: read-only review of the current workspace at `e:\yooz`  
Auditor note: no production source was changed. The only new file from
this audit is this report.

The request referred to “the first 10 phases.” The repository roadmap in
`docs/PHASES.md` defines Phase 0 through Phase 12. This audit follows
the actual roadmap and the current tree, including later Console/CLI
operator work recorded in `docs/fa/gozaresh-karhaye-jadid.md`.

YOOZ is a Phase 12 release candidate for local JAR supervision, HTTP
ingress/proxy, authenticated management, an Embedded Console, and a
limited WAR runtime. It is not a Tomcat replacement and does not claim
Jakarta Servlet compatibility.

## 1. Project status summary

| Area | Status |
| --- | --- |
| Architecture planes | Mostly aligned with `docs/01-architecture.md` |
| Rust Core request path | In-memory routing; no SQLite on the hot path |
| Java execution | Child JVM for executable JARs; isolated JVM for WAR |
| WAR runtime | YOOZ-owned subset; no Tomcat/Jetty in `yooz-runtime` |
| Management API | `/api/v1`, auth, RBAC, operations, deployments |
| Console | Static Management API client; operational pages exist |
| License | Still deferred; no `LICENSE` file |
| Live run during audit | `127.0.0.1:8080/health` = `{"status":"ok"}`; `/hello` = `hello-from-war`; Console `/` = 200 |

Overall judgment: the MVP control and data planes work for the
documented subset. The largest correctness defect found in this audit
is WAR route publication after activation. That defect was reproduced
on the live server.

## 2. Architecture review

### 2.1 Match with YOOZ documentation

Aligned:

- Modular monolith: `yooz-core`, `yooz-manager`, `yooz-api`, `yooz-cli`,
  `yooz-runtime`, `yooz-console`.
- Application listener and management listener are separate.
- Console talks only to `/api/v1`.
- Application routing uses an immutable in-memory snapshot.
- WAR uses a loopback bridge with `X-YOOZ-Runtime-Protocol: 1` and
  `X-YOOZ-Runtime-Token`.
- Executable JAR means `java -jar` as a child process. Spring Boot may
  keep Embedded Tomcat.

Divergences:

- `docs/01-architecture.md` assigns deployment orchestration to the
  manager. In code, `yooz-api` owns SQLite, artifacts, activation, and
  rollback. The manager supervises processes.
- `docs/01-architecture.md` says traffic must not go to a backend until
  health policy passes. The proxy currently forwards without consulting
  `is_healthy`. Health flags are updated after success or failure.
- `docs/11-war-container-design.md` requires publishing the WAR backend
  after runtime health, and activating a new version by starting the new
  JVM before draining the old one. Current activation stops first, then
  starts, and does not resync the public route.
- `docs/05-console-ui.md` still lists MUI, ECharts, React Hook Form, and
  Zod. The Console uses Next.js, Tailwind, TanStack Query, Zustand, and
  Lucide. Charts are tables, not ECharts.
- OpenAPI description still says “Phase 7 Management API.”

### 2.2 Rust Core vs Java Runtime boundary

The boundary is implemented:

- Rust owns ingress, TLS, routing, reverse proxy, process supervision,
  Management API, and metrics.
- Java owns WAR execution inside `yooz-runtime`.
- Runtime listens on loopback and requires a per-process token.
- Client-supplied runtime headers are stripped before proxy injection.

Gaps on that boundary:

- WAR spawn does not pass application `env`, `args`, or
  `working_directory`.
- WAR publish happens after the ready file, not after a full health
  policy.
- Extract directory is per application id, not per deployment id.

### 2.3 Unnecessary dependencies or incorrect design

- No Tomcat/Jetty production dependency in `yooz-runtime`.
- Three outbound HTTP styles exist: pooled Hyper proxy, hand-rolled
  health probe, hand-rolled CLI management client.
- `metrics.retention_samples` is validated, but history capacity is
  hardcoded to 120.
- `storage.logs_dir` is validated and unused by the Rust crates.
- `yooz-api` `rcgen` is listed as a dev-dependency with no observed use.

## 3. Status of each phase

Phase numbering follows `docs/PHASES.md`. Checkboxes in that file are
marked complete except license and issue templates.

### Phase 0 — Repository foundation

Complete for workspace, toolchain pin `1.100.1`, fmt/clippy/test config,
README, CONTRIBUTING, and CI file.

Incomplete / deferred:

- Project license not chosen.
- Issue templates not added.
- GitHub Actions were not observed in this workspace; the tree is not a
  Git checkout here.

### Phase 1 — Minimal HTTP core

Complete: Tokio listener, HTTP/1.1, `/health`, request IDs, limits,
config validation, graceful shutdown, integration tests.

Gap: no dedicated assertion that a slow request hits
`request_timeout_seconds`.

### Phase 2 — Reverse proxy and routing

Complete: route matching, snapshot reload, streaming proxy, pooling,
timeouts, forwarded-header trust, no automatic retry of failed POST.

Gap: documented health-gated backend selection is not enforced.

### Phase 3 — Java process manager

Complete: Java detection, JAR launch, log capture, health checks,
bounded restart policy, sample Spring Boot start when the JAR exists.

Gaps:

- Crash test disables restart; backoff restart is not asserted.
- Windows graceful stop uses `taskkill` without `/T`. Observed WAR stop
  waits about 30 seconds, matching `shutdown_timeout_seconds`.
- Force-kill can leave child JVMs. This audit observed a leftover
  runtime JVM after `yooz-cli/tests/war.rs`, whose `Drop` kills the
  YOOZ process.

### Phase 4 — Management API and persistence

Complete: SQLite migrations, system endpoints, application CRUD,
lifecycle 202 operations, pagination, OpenAPI path subset, auth.

Gaps:

- SSE `/api/v1/events/stream` is listed in OpenAPI tests but not
  consumed.
- Logs, audit, metrics history, JVM, login 429, and HTTP 403 by role
  lack API integration tests.
- No users/roles/password-reset API.

### Phase 5 — Deployment and configuration

Complete: staging, JAR/WAR validation, checksum, immutable artifacts,
activate/rollback, traversal tests.

Gaps:

- Activation of a running WAR does not update the public route.
- Delete removes DB rows and does not call `remove_war_runtime`.
- Artifact files are set readonly, not given restrictive ACLs.
- Upload reads the whole multipart field into memory, bounded by
  `max_upload_bytes`.

### Phase 6 — Console foundation

Complete: Next.js static export, shell, login, Overview, Servers,
Applications, Embedded serving, lint/typecheck/unit/build.

Gaps versus `docs/05-console-ui.md`:

- No Users, Tokens, Alerts, or System Settings pages.
- Application list lacks Java/CPU/memory/uptime columns.
- Deployments is upload/activate/rollback, not the 10-step wizard.
- Console tests are helper-unit tests, not page or browser E2E.

Later operator work added WAR registration, Monitoring, Logs, Audit,
and Configuration. Those pages were present in this audit’s Console
build.

### Phase 7 — Observability and hardening

Complete: Core/JVM RSS split, bounded metric history, TLS option, auth,
RBAC, audit, login limiter, packaging scripts, a `/health` load/soak
report.

Gaps:

- Published baseline is sequential `/health`, not scenarios B–D in
  `docs/08-testing-and-benchmarks.md`.
- Management TLS accept loop has no connection cap, header timeout, or
  graceful drain.
- Session cookie is `HttpOnly; SameSite=Strict` and omits `Secure`.

### Phase 8 — WAR research and design

Complete as a design phase: ADRs, container design, fixtures, matrix,
TCK plan. No compatibility claim.

### Phase 9 — Servlet container increment 1

Complete for a limited hello WAR: validation, extraction, mapping,
lifecycle, cleanup tests, no Tomcat/Jetty.

Unsupported programmatic features throw via `Unsupported.java`. Tests
do not assert those messages.

### Phase 10 — Servlet compatibility increment

Implemented subset: filters, listeners, `web.xml`, annotations,
sessions, welcome files, error pages, multipart, partial async, BASIC
realm.

Incomplete:

- HTTP/2 not implemented.
- TCK not executed (`docs/reports/phase-10-tck.md`).
- JSP, web fragments, FORM/DIGEST out of current scope.
- Classloader leak evidence is thread cleanup and process exit, not GC
  collectibility.
- Combined Java test covers Phase 10 features; CLI E2E covers
  `minimal-hello` only.

### Phase 11 — Multi-server Console

Implemented: server registry, per-server login, HTTPS requirement for
remote URLs, disconnected state, CORS for configured HTTPS origins.

Incomplete: no automated test starts two live YOOZ servers. Outbound
Agent is designed only.

### Phase 12 — Release candidate

Evidence exists for local fmt/clippy/test, Console checks, Windows
packaging reports, backup/restore, capability matrix, release notes.

Still open:

- License.
- Signed installers.
- Observed GitHub Actions.
- Linux package/install execution on this Windows host.
- Unresolved High findings in this audit, especially WAR route sync.

## 4. Mock, placeholder, and partial implementations

| Item | Reality |
| --- | --- |
| Console metrics | Live API values or `Unavailable`; not fake production numbers |
| JVM endpoint | Java home/version only; no heap/GC/thread JMX |
| Console logs | Poll snapshot; API stream unused |
| Console monitoring | Cards and history table; no ECharts |
| Dynamic Servlet registration | Throws unsupported |
| Outbound Agent | Documentation only |
| Console server tests | Stub HTML, not `yooz-console/out` |
| Dummy JAR in API CRUD test | Non-JAR bytes for registration only |
| Proxy tests | Intentional in-process mock backend |
| License | Deferred placeholder still open |

## 5. Code quality

Strengths:

- Production `src/` of the four Rust crates avoids `unwrap`/`expect`/
  `panic`. Remaining hits are tests.
- `unsafe_code` is forbidden at workspace level.
- Most SQLite and artifact work uses `spawn_blocking`.
- Restart policy is bounded.
- Metric history and audit/operation tables are pruned.

Issues:

- Blocking work remains on some Tokio paths: Argon2 on login/bootstrap,
  `sysinfo` sampling, WAR ready-file polling, CLI `TcpStream`.
- WAR ready loop uses blocking `std::fs` every 50 ms.
- `yooz-api/src/routes.rs` is a large mixed module: HTTP, orchestration,
  WAR route sync, and resource mapping.
- Health probe interpolates host/path into a raw HTTP request without
  CR/LF rejection.
- CLI management client is HTTP-only and loopback-only, including a
  custom chunked decoder.

### Async, threads, resources, leaks

- Application request handling is async Hyper/Tokio.
- Child processes use `kill_on_drop(true)`, which does not run if the
  parent is force-killed.
- WAR extract directories are removed after stop/exit; cleanup errors
  are ignored.
- Observed leak class: leftover `yooz-runtime` JVM after a killed CLI
  WAR test process.
- Management TLS connections are spawned and not tracked for drain.
- Delete application does not remove stored artifact files.

## 6. Security review

Implemented and useful:

- Management bind default `127.0.0.1:9090`.
- Non-loopback management bind requires management TLS.
- Auth required on `/api/v1` except login, bootstrap, and status.
- Argon2id passwords, hashed session tokens, server-side RBAC, audit.
- Zip-slip and artifact-name checks in Rust and Java.
- Runtime token compare and header stripping.
- Console tokens in `sessionStorage`; server list in `localStorage`.

Findings are listed by severity in sections 7–10.

Not a penetration test. No exploit was executed.

## 7. Critical issues

### C1. WAR activation while running leaves a stale public route

Evidence:

- `apply_deployment_change` in `yooz-api/src/routes.rs` stops and starts
  the application and never calls `sync_war_route`.
- `sync_war_route` runs only from lifecycle operations.

Live reproduction on 2026-12-24:

1. `hello` was `RUNNING` and `/hello` returned `hello-from-war`.
2. `yooz deploy --app hello --file ...\minimal-hello.war --activate`
   completed with operation `SUCCEEDED`. Application status stayed
   `RUNNING` on the new deployment id.
3. `GET http://127.0.0.1:8080/hello` returned **502 Bad Gateway**.
4. `yooz apps restart hello` restored `/hello` to `hello-from-war`.

Impact: the documented WAR activate path can leave public traffic
pointing at a dead runtime port or an old token.

The same class of defect exists in code for supervisor auto-restart
after crash, because a new port and token are created without router
update. That crash path was not live-reproduced in this audit.

## 8. High issues

### H1. Delete application does not remove the WAR route

`delete_application` unregisters the process and deletes DB rows. It
does not call `sync_war_route` / `remove_war_runtime`.

### H2. Health is not used to select or refuse a backend

`handle_request` proxies first. `is_healthy` is consulted only in a
failure log. This contradicts architecture reliability rules.

### H3. API-created JAR applications are not published to the router

`backendAddress` is stored and returned. Reachability still depends on
static TOML `[[backends]]` and `[[routes]]`. Creating a JAR through the
API does not make it routable.

### H4. Child JVMs run as the YOOZ OS account

No restricted user, Job Object, or cgroup. Documented as residual in
the Phase 12 security review, still a spec miss versus
`docs/06-security.md`.

### H5. WAR/JAR extraction has no uncompressed-size cap

Compressed upload size is limited. Java extraction copies entries with
no total uncompressed quota.

### H6. Remote management TLS lacks application-listener bounds

If management is bound off loopback, the TLS accept loop has no
connection limit, header timeout, or drain. Default loopback reduces
exposure.

### H7. Application env values are stored in plaintext SQLite

API responses expose `envKeys` only. Backup copies `yooz.db`. This
contradicts “never persist secrets in plain text.”

## 9. Medium issues

- Activation is stop-then-start, with downtime; design asked for
  start-new then drain-old.
- WAR `context_path = "/"` is published at priority 10 and can capture
  the application listener, including `/health`.
- Two WARs with `/` are not passed through TOML ambiguous-route checks.
- `try_reload` would drop dynamically published WAR routes. CLI does
  not currently reload.
- Default application bind is `0.0.0.0:8080`. Sample `yooz.toml` uses
  loopback.
- Application TLS is optional even on a public bind.
- Session cookie omits `Secure`.
- CSRF confirmation is the static header `x-yooz-csrf: 1`.
- Login limiter is per username, in memory, and counts successful
  attempts.
- Bootstrap is unauthenticated on the management listener and is not
  one SQLite transaction.
- Health-check host is not restricted to loopback/CIDR.
- `POST /applications` can register any readable `.jar`/`.war` path
  without `..`.
- Deployment `created_by` is the literal `system`.
- Proxy always sends `X-Forwarded-Proto: http`.
- CLI cannot operate a TLS management listener.
- WAR BASIC realm stores passwords as raw property values.
- Operation failure resources can include `error.to_string()`.
- Viewer can read filesystem paths from configuration and deployment
  resources.
- Upload loads the artifact fully into memory.

## 10. Low issues

- SUPER_ADMIN and ADMINISTRATOR currently have the same `Role::allows`
  set.
- No password-reset, user-admin, MFA, OIDC, or scoped API token API.
- `GET /api/v1/auth/status` reveals whether bootstrap is open.
- Console login form defaults the username to `admin`. No default
  password is shipped.
- Redaction skips env values shorter than 4 characters.
- `rustls-pemfile` 2.2.0 is unmaintained (`RUSTSEC-2025-0134`);
  `cargo audit` reported no vulnerability, one allowed warning.
- OpenAPI still labeled Phase 7.
- Console spec drift: MUI/ECharts unused.
- `absolute-entry.war` fixture is not named in `WarArchivesTest`.
- Force-kill leftover JVMs remain a documented operational risk.

## 11. Tests executed and results

Executed on this Windows host during the audit.

| Command | Result |
| --- | --- |
| `cargo fmt --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | Passed |
| `cargo check --workspace` | Passed |
| `cargo test --workspace` | Passed: 82 tests, 0 failed |
| `cargo build --workspace` | Passed |
| `cargo audit` | Passed with 1 allowed warning: `rustls-pemfile` unmaintained |
| `npm run lint` in `yooz-console` | Passed |
| `npm run typecheck` | Passed |
| `npm test` | Passed: 4 files, 12 tests |
| `npm run build` | Passed: static export, 15 pages |
| Live `GET /health` | `{"status":"ok"}` |
| Live `GET /hello` after restart | `hello-from-war` |
| Live Console `/` | HTTP 200 |
| Maven 3.9.11 `war-fixtures` package | Passed |
| Maven 3.9.11 `yooz-runtime` test package | Passed: 8 tests, 0 failed |
| Maven 3.9.11 sample Spring Boot package | Passed |

`cargo test --workspace` details:

- `yooz-api` lib 7, `api.rs` 5, `console.rs` 3, `deployments.rs` 3
- `yooz-cli` backup 2, management 3, run 1, version 5, war 1
- `yooz-core` lib 21, HTTP 7, proxy 11, TLS 1
- `yooz-manager` lib 4, lifecycle 5, war 3

Maven was not on `PATH`. A later search found Maven 3.9.11 under
`C:\Users\dev9.FARDUP\.m2\wrapper\dists\`. The runtime tests were then
executed with that binary:

- `RuntimeFeatureTest`: 4 passed
- `WarArchivesTest`: 2 passed
- `WebXmlTest`: 2 passed

Not re-run:

- GitHub Actions: not observed.
- `scripts/load-soak.ps1`: not re-run. Existing baseline remains
  `docs/reports/phase-12-performance-baseline.md`.
- Linux packaging scripts: not executed on this Windows host.
- Browser E2E against Console: not part of the automated suite.

## 12. Incomplete capabilities

Product gaps that remain after Phase 12 and later operator pages:

- Jakarta Servlet compatibility and TCK.
- HTTP/2 and ALPN.
- JSP, web fragments, FORM/DIGEST, non-blocking async I/O.
- Spring MVC WAR evidence.
- JMX heap/GC/thread metrics.
- Users/roles/password reset UI and API.
- Restricted process identity, Job Objects, cgroups.
- Outbound Agent.
- Comparative Tomcat or Spring Boot reverse-proxy benchmark.
- HTTP/2-ready TLS/ALPN.
- CLI TLS management client.
- Automatic JAR route publication from API-created applications.
- WAR env/args/working-directory forwarding.
- Configuration reload.
- Project license and OSS governance files.

## 13. Build and run

Observed:

- Existing tree builds with the pinned Rust toolchain.
- Console lint, typecheck, test, and static export succeed.
- A running `yooz` process served health, Console, and the hello WAR
  after route resync.

Limits of this build check:

- This was not a wipe-and-rebuild from an empty `target/` and
  `node_modules`.
- Maven was not on `PATH`; fixture and runtime rebuilds used a local
  Maven 3.9.11 wrapper distribution after the first audit pass.
- Sample `yooz.toml` currently comments out the sample JAR application.
  Live `/hello` was served by the registered WAR `hello`.

Implemented capabilities that actually worked during this audit:

- Management login and application listing.
- WAR start and public `/hello`.
- WAR activate operation success at the API layer.
- Console static serving.

Implemented capability that failed during this audit:

- Public WAR traffic immediately after activate-while-running.

## 14. Performance

Request path:

- Accept, optional TLS, HTTP/1.1 parse, limits, snapshot match, pooled
  proxy, bounded in-memory metrics.
- No SQLite on the application hot path.

Likely bottlenecks:

- Per-WAR isolated JVM: memory scales with application count. Phase 8
  recorded isolated vs shared process RSS; this audit did not remeasure
  it.
- Windows WAR stop waits for shutdown timeout, about 30 seconds on the
  current config.
- Upload buffering of whole artifacts.
- Blocking Argon2 and sysinfo on management workers.
- Sequential `/health` baseline does not represent proxy or WAR load.

Need benchmarks before any performance claim:

- Scenario B: Spring Boot behind YOOZ versus direct.
- Scenario C: multiple applications.
- Scenario D: WAR through YOOZ runtime.
- Concurrent connections, P99, Core RSS vs JVM RSS.
- Activate/restart latency including Windows stop timeout.

No new benchmark numbers are reported here.

## 15. Recommended architecture and next actions

Do not start a new numbered phase until the Critical route-sync defect
is fixed and covered by a test.

Priority order:

1. **P0 — WAR route lifecycle.** Call `sync_war_route` after activate,
   rollback, delete, and supervisor auto-restart. Add an integration
   test: start WAR, activate while running, assert public `/hello` still
   200 without a manual restart.
2. **P0 — Delete and crash recovery.** Remove WAR routes on undeploy.
   Re-publish after crash restart.
3. **P1 — Health-gated proxying.** Do not send new traffic to a backend
   marked unhealthy; recover when health returns.
4. **P1 — JAR route publication.** If the product goal is API/Console
   deploy without editing TOML, publish JAR backends/routes from the
   application record.
5. **P1 — Archive bomb limit.** Cap uncompressed extracted size.
6. **P1 — Process isolation plan.** Document and then implement Job
   Objects / cgroups or a restricted service account.
7. **P2 — Management TLS hardening.** Connection limits, timeouts,
   drain, cookie `Secure` when TLS is on, CLI HTTPS client.
8. **P2 — Secrets at rest.** Stop storing env values plaintext, or
   document encryption at rest.
9. **P2 — Test gaps.** HTTP 403 by role, login 429, SSE, logs, audit,
   management TLS, two-server Console, and putting Maven on `PATH` for
   ordinary local/CI runs.
10. **P3 — Console/docs alignment.** Either implement remaining spec
    pages or update `docs/05-console-ui.md`. Refresh OpenAPI phase
    label.
11. **P3 — Compatibility work.** HTTP/2, fuller Servlet subset, TCK
    only after the required container behavior exists. Do not claim
    compatibility before that evidence.

## 16. Audit constraints

- No production code was modified.
- Tests listed in section 11 were actually run and observed.
- Maven tests were run after Maven 3.9.11 was located outside `PATH`.
- GitHub Actions were not observed.
- Benchmarks were not re-run.
- This report waits for owner approval before any fix work.
