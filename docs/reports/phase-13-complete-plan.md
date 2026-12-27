# Phase 13 complete remaining-work plan

Date: 2026-12-27  
Scope: inspection of the current tree after Phase 13 Tasks 1 and 2.
This plan does not claim Jakarta Servlet compatibility or production
readiness.

## 1. Inspection summary

Documents read: `AGENTS.md`, `README.md`, `YOOZ-TECHNICAL-AUDIT.md`,
architecture docs, ADRs 001–008, Task 1 and Task 2 reports, Phase 12
license audit, WAR compatibility matrix, security and operations docs.

Implementation inspected: Core router and health checker, WAR lifecycle
sync, Management API application create/start, SQLite `env_json`,
Java `WarArchives.extract`, management TLS accept loop, CLI management
client, process metrics, supervisor spawn path.

### Already fixed

| Finding | Status | Evidence |
| --- | --- | --- |
| C1 WAR activate leaves stale route | Fixed in Task 1 | `apply_war_cutover`, `war_lifecycle.rs` |
| H1 Delete does not remove WAR route | Fixed in Task 1 | `delete_application` calls `remove_war_runtime` |
| H2 Health not used to refuse a backend | Fixed in Task 2 for checked backends | `http.rs` returns 503 when ineligible |
| WAR reload drops dynamic routes | Fixed in Task 1 | `preserve_war_routes` |
| Duplicate WAR context paths | Fixed in Task 1 | `reject_ambiguous_routes` on upsert |

### Still open

| Finding | Status |
| --- | --- |
| H3 API-created JAR not published | Open. `backendAddress` is stored and returned. Router publication exists only for WAR. |
| H4 Child JVMs use the YOOZ OS account | Open. `spawn_jar` / `spawn_war` use the current process identity. |
| H5 No uncompressed extraction cap | Open. Java `Files.copy` has no byte, entry-count, or entry-size limits. |
| H6 Management TLS unbound | Open. `serve_tls` accepts without connection cap, handshake timeout, or drain. |
| H7 Env values plaintext in SQLite | Open. `env_json` stores the map as JSON text. |
| Application health-check host SSRF | Open. `HealthCheckConfig.host` is not restricted to loopback/CIDR. |
| CLI management client HTTP-only | Open. `https://` URLs are rejected. |
| JAR route publication from `yooz run` | Open. CLI republishes WAR runtimes only. |
| License / OSS files | Open. `CONTRIBUTING.md` says do not add a license until the owner chooses one. |
| Comparative benchmarks | Open. Existing baseline is sequential `/health`. |
| Servlet TCK / HTTP/2 | Open. Assessment only in Task 13. |

## 2. Dependency order

1. Task 3 JAR route publication — unblocks API/Console deploy without TOML.
2. Task 4 Archive extraction limits — independent of Task 3 except WAR start.
3. Task 8 Health probe security — reviews Task 2 and application probes; should follow Task 3 because JAR publication uses those probes.
4. Task 5 Process isolation — independent of routing, after archive safety.
5. Task 6 Management TLS hardening.
6. Task 7 Secrets at rest — after TLS, because backup and management transport are related.
7. Task 9 Runtime monitoring.
8. Task 10 Test coverage hardening — after implementation tasks.
9. Task 11 Documentation and OSS readiness.
10. Task 12 Benchmarks.
11. Task 13 Servlet assessment.
12. Task 14 Final audit.

## 3. Task plans

### Task 3 — JAR Management API route publication

- Problem: API-created JAR applications store `backendAddress` but the
  public listener never receives a route.
- Affected modules: `yooz-core` router, `yooz-manager` supervisor,
  `yooz-api` lifecycle/delete, `yooz-cli` run, docs.
- Proposed implementation: Publish a JAR route only when
  `backendAddress` is an allowed `IP:port` and the supervisor reports
  `RUNNING` after the configured health policy. Do not assume a JAR is
  an HTTP server. Stop, delete, failed start, and crash unpublish or
  republish. Preserve `jar-` routes across reload. Keep WAR behavior.
- Security impact: Backend addresses must pass the existing CIDR
  allow-list. Publication happens after health, not at process spawn.
- Tests: HTTP integration for create/start without TOML, failed start,
  delete, restart, crash recovery, reload, WAR lifecycle still passes.
- Acceptance: API-created JAR reachable; failed activation publishes
  nothing; delete removes the route; restart/crash restore it.
- Dependencies: Tasks 1 and 2.

### Task 4 — Archive extraction security

- Problem: Upload size is capped; extraction is not.
- Affected modules: `yooz-runtime` `WarArchives`, `yooz-api` artifact
  validation, `yooz-core` storage config, Java tests.
- Proposed implementation: Configurable compressed, uncompressed,
  per-entry, and entry-count limits with safe defaults. Stream copies
  with actual byte counts. Reject traversal, absolute paths, drive
  prefixes, duplicate names, and symlink entries. Delete partial
  extracts on failure.
- Security impact: Prevents zip bombs and leftover attacker-controlled
  files.
- Tests: normal WAR, oversized compressed, uncompressed bomb, entry
  count, traversal, absolute path, duplicate, corrupt ZIP, cleanup.
- Acceptance: limits enforced from streamed bytes; invalid config
  rejected.
- Dependencies: none beyond current WAR runtime.

### Task 5 — Application process isolation

- Problem: child JVMs inherit the YOOZ account and have no Job Object
  or cgroup limits.
- Affected modules: `yooz-manager` spawn, config, docs.
- Proposed implementation: configurable isolation policy. Windows: Job
  Objects, process memory/CPU limits, kill-on-close. Linux: optional
  dedicated user, rlimits, cgroup v2 when available. Fail closed if a
  requested control cannot be applied. Never report isolation as
  enabled when the OS did not apply it.
- Security impact: reduces blast radius; Windows ACLs and Linux users
  differ and will be documented.
- Tests: Job Object assignment and memory-limit application where the
  host allows it. Privileged Linux user/cgroup tests documented if the
  environment cannot run them.
- Acceptance: requested isolation is applied or start fails; metrics
  still separate Core and JVM memory.
- Dependencies: Task 4 preferred so extract dirs exist before ACL work.

### Task 6 — Management TLS hardening

- Problem: TLS accept loop lacks the application-listener bounds; CLI
  cannot speak HTTPS; session cookie omits `Secure`.
- Affected modules: `yooz-api` server, auth cookies, `yooz-cli`
  management client, config validation.
- Proposed implementation: connection limit, handshake/header timeout,
  drain on shutdown, keep loopback default, require TLS for remote
  bind, CLI TLS client that never falls back to HTTP, set cookie
  `Secure` when management TLS is on. Review auth, RBAC, CSRF.
- Security impact: reduces remote management exposure.
- Tests: TLS handshake, CLI HTTPS, no HTTP downgrade, cookie flags,
  existing auth tests.
- Acceptance: remote management remains explicit, authenticated, and
  TLS-only; loopback default unchanged.
- Dependencies: none.

### Task 7 — Secrets at rest

- Problem: application env values are plaintext JSON in SQLite and
  backups.
- Affected modules: `yooz-api` store/backup, new secret module, docs.
- Proposed implementation: AES-GCM authenticated encryption. Key from
  `YOOZ_SECRETS_KEY` or a key file outside `data_dir`. Missing or
  invalid key fails closed. API still returns `envKeys` only. Backup
  stores ciphertext. Document migration: existing plaintext rows are
  encrypted on next successful open when a key is present; without a
  key, opening a database that already contains ciphertext fails.
- Security impact: protects env secrets at rest. Threat model excludes
  a compromised YOOZ process memory.
- Tests: round-trip, bad key, tamper, missing key, rotation, redaction.
- Acceptance: no silent plaintext fallback.
- Dependencies: Task 6 preferred for operational docs.

### Task 8 — Health probe security and reliability review

- Problem: Task 2 Core probes use backend addresses, but application
  process probes still accept an arbitrary `health.host`.
- Affected modules: `yooz-manager` health, application validation,
  Core checker review.
- Proposed implementation: restrict application probe hosts to
  loopback unless an explicit policy allows otherwise; reject metadata
  addresses; keep WAR probes on the published loopback runtime; never
  log runtime tokens. Re-check Task 2 scheduling, shutdown, reload.
- Security impact: closes SSRF via application health configuration.
- Tests: prohibited destinations, allowed local WAR probes, timeout,
  shutdown, reload.
- Acceptance: untrusted host overrides cannot reach arbitrary networks.
- Dependencies: Tasks 2 and 3.

### Task 9 — Runtime monitoring and observability

- Problem: JVM endpoint reports Java home/version only. Heap, GC, and
  threads are unavailable.
- Affected modules: manager/API metrics, Console if a field is newly
  reliable.
- Proposed implementation: expose uptime, CPU, RSS, restart count,
  health, backend health, request counts/latency/proxy errors where
  already measured. Add JMX heap/GC/thread metrics only if they can be
  collected without blocking the request path. Mark unavailable values
  as null, not zero. Keep histories bounded. JFR remains optional
  future work.
- Security impact: do not expose secrets in metric payloads.
- Tests: metrics response shape, unavailable vs zero, bounded history.
- Acceptance: no invented metrics.
- Dependencies: Tasks 3 and 8 for backend health fields.

### Task 10 — Test coverage and regression hardening

- Problem: remaining gaps include HTTP 403 by role, login 429, SSE,
  management TLS, JAR routes, extraction, isolation.
- Affected modules: crate tests.
- Proposed implementation: add HTTP-level tests for gaps left after
  Tasks 3–9. Do not weaken existing tests.
- Acceptance: new tests fail on the old defect and pass on the fix.
- Dependencies: Tasks 3–9.

### Task 11 — Documentation, license, and OSS readiness

- Problem: docs still mix Phase 12 status with later work; license is
  deferred.
- Constraint: `CONTRIBUTING.md` and the Phase 12 license audit forbid
  adding a `LICENSE` until the owner chooses one. Task 11 also says to
  add Apache-2.0 only after confirming the owner has authority. That
  confirmation is not present. License file, NOTICE, and a claim that
  the project is licensed remain blocked.
- Proposed implementation: update docs to match code; add contribution,
  security reporting, and templates that do not assert a project
  license; document the license blocker.
- Acceptance: no unsupported compatibility claims; license blocker
  recorded.
- Dependencies: Tasks 3–10.

### Task 12 — Performance benchmarking

- Problem: no comparative Spring Boot / YOOZ / WAR measurements.
- Proposed implementation: run available local tools, record machine
  specs, raw results, and a summary under `docs/benchmarks/`. If a
  required tool is missing, record the exact command and do not invent
  numbers.
- Acceptance: only measured results are reported.
- Dependencies: Tasks 3 and 4 so WAR and JAR paths are current.

### Task 13 — WAR / Servlet compatibility assessment

- Problem: need a current gap analysis, not a rewrite.
- Proposed implementation: inspect `yooz-runtime`, classify each
  Servlet 6.1 area, run existing fixture tests, write a roadmap.
- Acceptance: no compatibility claim.
- Dependencies: none.

### Task 14 — Final release readiness review

- Produce `docs/reports/phase-13-final-audit.md` from executed checks.
- Do not mark YOOZ production-ready while isolation, secrets, license,
  or Servlet gaps remain if those are still release blockers.

## 4. Known blockers that may stop a task

- Task 11 license file: owner confirmation missing.
- Task 5 Linux user/cgroup tests: this host is Windows.
- Task 12: benchmark tooling may be absent.
- Task 7: requires a maintained AEAD crate; license and maintenance
  will be checked before adding it.

## 5. Execution rule

Implement one task at a time. Write `docs/reports/phase-13-task-N.md`
after each task. Continue only when that task's acceptance criteria
pass or the blocker is documented.
