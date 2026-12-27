# YOOZ Implementation Phases

## Rules

-   Execute phases sequentially.
-   One phase per Cursor task.
-   Do not start the next phase automatically.
-   Every phase ends with tests, docs, and an acceptance review.
-   Keep a working build on the main branch.

## Phase 0 --- Repository Foundation

**Goal:** Establish a reproducible development environment.

Tasks: - \[x\] Create Rust workspace and toolchain pin. - \[x\] Create
directories for Rust Core, Manager, CLI. - \[x\] Add formatting, lint,
test configuration. - \[x\] Add CI for Rust. - \[x\] Add README and
contribution instructions. - \[ \] Add license placeholder only after
owner chooses a license. - \[ \] Add issue templates only if repository
hosting is selected.

Acceptance: - `cargo check --workspace` passes. - `cargo fmt --check`
passes. - `cargo clippy --workspace --all-targets -- -D warnings`
passes. - CI runs on clean checkout. - No unnecessary empty modules or
speculative dependencies.

## Phase 1 --- Minimal HTTP Core

**Goal:** A Rust HTTP server that can accept requests and return a
health response.

Tasks: - \[x\] Implement Tokio runtime and graceful shutdown. - \[x\]
Implement HTTP/1.1 listener using Hyper. - \[x\] Add `/health` endpoint
on application listener. - \[x\] Add request ID and structured
tracing. - \[x\] Add connection, header, body and timeout limits. - \[x\]
Add integration tests for normal and malformed requests. - \[x\] Add
configuration loading and validation.

Acceptance: - Server starts from CLI. - Health endpoint responds
correctly. - Ctrl+C triggers graceful shutdown. - Limits are tested. -
No blocking I/O in async request handlers.

## Phase 2 --- Reverse Proxy and Routing

**Goal:** Route HTTP traffic to a configured backend.

Tasks: - \[x\] Define route/backend config schema. - \[x\] Implement
deterministic route matching. - \[x\] Build immutable routing
snapshots. - \[x\] Implement HTTP reverse proxy and streaming. - \[x\]
Add connection pooling and timeout policy. - \[x\] Add forwarded-header
trust configuration. - \[x\] Add backend failure handling. - \[x\] Add
integration tests with a mock backend.

Acceptance: - Requests reach the correct backend. - Response bodies
stream correctly. - Routing reload is atomic. - Invalid config is
rejected without replacing active routes. - Non-idempotent requests are
not retried automatically.

## Phase 3 --- Java Process Manager

**Goal:** Manage executable JARs as child JVM processes.

Tasks: - \[x\] Detect Java installations and versions. - \[x\] Define
application configuration model. - \[x\] Launch executable JAR as child
process. - \[x\] Capture stdout/stderr safely. - \[x\] Track process
lifecycle and exit code. - \[x\] Implement graceful stop and forced
timeout. - \[x\] Implement configurable health checks. - \[x\] Implement
bounded restart/backoff policy. - \[x\] Add sample Spring Boot app and
E2E test.

Acceptance: - Deploy/start/stop/restart sample JAR. - YOOZ remains alive
if app crashes. - Health state changes correctly. - Secrets are not
written to logs. - Process handles are cleaned up.

## Phase 4 --- Management API and Persistence

**Goal:** Manage server and applications through a versioned API.

Tasks: - \[x\] Add SQLite metadata and migrations. - \[x\] Implement
`/api/v1/system/*`. - \[x\] Implement application CRUD and lifecycle
endpoints. - \[x\] Implement async operations resource. - \[x\]
Implement pagination and validation errors. - \[x\] Implement SSE event
stream. - \[x\] Generate/maintain OpenAPI. - \[x\] Add API integration
and contract tests.

Acceptance: - API can manage applications end-to-end. - Long-running
actions return 202 and operation ID. - Operation state survives server
restart where required. - Management listener binds to loopback by
default. - OpenAPI matches tested behavior.

## Phase 5 --- Deployment and Configuration

**Goal:** Provide safe artifact deployment and version management.

Tasks: - \[x\] Implement upload staging. - \[x\] Validate JAR artifact
and size. - \[x\] Compute checksum. - \[x\] Store immutable deployment
versions. - \[x\] Implement activation and rollback. - \[x\] Add atomic
metadata transitions. - \[x\] Add cleanup policy. - \[x\] Add path
traversal and upload security tests.

Acceptance: - Upload, validate, activate, rollback. - Existing running
deployment is not overwritten in place. - Failed deployment does not
corrupt active version. - Artifact checksum is recorded. - Upload limits
and traversal defenses are tested.

## Phase 6 --- Console Foundation

**Goal:** Build the dark Modern Enterprise Console.

Tasks: - \[x\] Create Next.js TypeScript app. - \[x\] Configure static
export compatibility. - \[x\] Implement design tokens and typography. -
\[x\] Implement application shell, sidebar and topbar. - \[x\] Implement
API client and typed DTOs. - \[x\] Implement login/session UI after auth
API exists. - \[x\] Implement Overview, Servers and Applications
pages. - \[x\] Add loading/empty/error states. - \[x\] Add lint,
typecheck, tests and production build.

Acceptance: - Console uses only Management API. - Static build works for
Embedded mode. - No fake live metrics in production mode. - Responsive
navigation and accessible controls. - API errors and disconnected state
are visible.

## Phase 7 --- Observability and Production Hardening

**Goal:** Make the MVP operationally useful and safer.

Tasks: - \[x\] Add CPU/RSS and application process metrics. - \[x\] Add
request rate/latency/error metrics. - \[x\] Add bounded metrics
retention. - \[x\] Add log filtering and streaming. - \[x\] Add TLS
configuration. - \[x\] Add authentication and RBAC. - \[x\] Add audit
events. - \[x\] Add rate limits and security headers. - \[x\] Add Linux
and Windows packaging experiments. - \[x\] Run load and soak tests.

Acceptance: - Core and JVM memory are distinct. - Metrics do not create
unbounded memory growth. - Management API is authenticated when remotely
exposed. - Privileged actions are audited. - Load/soak reports are
reproducible.

## Phase 8 --- WAR / Servlet Container Research and Design

**Goal:** Freeze a realistic implementation plan before writing a
container.

Tasks: - \[x\] Verify current Jakarta Servlet specification and TCK
availability. - \[x\] Define supported Servlet version and Java
baseline. - \[x\] Produce feature compatibility matrix. - \[x\] Decide
WAR process model using ADR. - \[x\] Design request/response bridge
between Rust and Java. - \[x\] Design classloader delegation and
isolation. - \[x\] Design deployment, undeployment and resource
cleanup. - \[x\] Create test WAR fixtures.

Acceptance: - Architecture document:
`docs/11-war-container-design.md`. - ADR-004 and ADR-007 accepted
when Phase 9 was started. - Explicit compatibility scope:
Jakarta Servlet 6.1 target, Java 21, no compatibility claim. -
Test plan and TCK strategy: `docs/war-test-plan.md`. -
No unsupported full-compatibility claim.

## Phase 9 --- Servlet Container Increment 1

**Goal:** Run a minimal Servlet application in YOOZ.

Tasks: - \[x\] Implement container bootstrap. - \[x\] Implement WAR
validation/extraction. - \[x\] Implement ServletContext subset. - \[x\]
Implement Servlet lifecycle. - \[x\] Implement basic request/response
adapters. - \[x\] Implement mapping and dispatch. - \[x\] Add minimal
sample WAR tests.

Acceptance: - A deliberately limited sample Servlet WAR runs. -
Unsupported features fail clearly. - No Tomcat/Jetty production
dependency. - Lifecycle and cleanup tests pass.

## Phase 10 --- Servlet Container Compatibility

**Goal:** Expand compatibility incrementally.

Tasks: - \[x\] Filters and FilterChain. - \[x\] Listeners. - \[x\]
web.xml parsing. - \[x\] Annotation scanning. - \[x\] Sessions and
cookies. - \[x\] Error pages and welcome files. - \[x\] Multipart. - \[x\]
Async Servlet. - \[x\] Security constraints. - \[x\] Classloader leak
tests. - \[x\] Compatibility matrix and TCK work.

Acceptance: - Each feature has tests. - Undeploy releases resources. -
Compatibility status is published precisely. - TCK results are recorded
where applicable.

## Phase 11 --- Standalone Multi-Server Console

**Goal:** Manage multiple YOOZ instances.

Tasks: - \[x\] Define server registration and identity. - \[x\]
Implement secure remote connection model. - \[x\] Add server connection
health. - \[x\] Add multi-server navigation. - \[x\] Add permissions by
server. - \[x\] Design outbound Agent architecture for future scale.

Acceptance: - Multiple test servers can be monitored and managed. -
Remote management is encrypted and authenticated. - Disconnected servers
are clearly represented. - No public unauthenticated management
endpoint.

## Phase 12 --- Release Candidate

**Goal:** Prepare a defensible release.

Tasks: - \[x\] Security review and threat model update. - \[x\]
Dependency/license audit. - \[x\] Installer and upgrade testing. - \[x\]
Backup/restore testing. - \[x\] Documentation and operational
runbooks. - \[x\] Performance baseline publication. - \[x\]
Compatibility matrix publication. - \[x\] Release notes and known
limitations.

Acceptance: - Clean CI. - Reproducible packaging. - No unresolved
critical/high security issue. - Installation, upgrade, rollback, backup
and restore tested. - All advertised capabilities have evidence.

## Phase 13 --- Reliability, security, and release readiness

**Goal:** Close remaining lifecycle, security, and documentation gaps
without claiming production readiness or Servlet compatibility.

Tasks: - \[x\] WAR lifecycle reliability. - \[x\] Health-gated
proxying. - \[x\] JAR Management API route publication. - \[x\] Archive
extraction limits. - \[x\] Optional process isolation. - \[x\] Management
TLS hardening. - \[x\] Secrets at rest. - \[x\] Health probe
restrictions. - \[x\] Honest runtime metrics. - \[x\] Test coverage
hardening. - \[x\] Documentation and open-source readiness. License file remains
  blocked. - \[x\] Comparative benchmarks. - \[x\] Servlet compatibility
assessment. - \[x\] Final release-readiness audit.

The project license remains deferred until the owner confirms authority
to license the code. YOOZ is not production-ready while that decision
and remaining high-risk gaps stay open. See
`docs/reports/phase-13-complete-plan.md`.
