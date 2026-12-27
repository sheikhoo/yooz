# Phase 13 Task 8 — Health Probe Security and Reliability Review

Date: 2026-12-27  
Scope: Review Task 2 probes and close application-probe SSRF. This
task does not change WAR routing publication or health-state names.

## 1. What was inspected

- Core checker scheduling, semaphore, timeouts, shutdown, and reload
- Failure and recovery thresholds
- Application `health.host` and `health.path`
- WAR runtime probe host rewrite and token headers
- Backend CIDR policy and metadata addresses
- Debug output for route matches and health targets

Task 2 scheduling was already bounded: one task per backend, a
32-permit semaphore, connect and response timeouts, abort on shutdown,
and reload that preserves health records. The remaining defect was
application process probes, which accepted an arbitrary `health.host`.

## 2. What changed

Application health hosts must be `localhost` or an IP literal.
Loopback is allowed by default. Private addresses require
`health.allow_private_application_probes = true` and membership in
`proxy.allowed_backend_cidrs`. Hostnames, public IPs without that
policy, metadata addresses, and link-local addresses are rejected.

The same destination check runs again immediately before a manager
probe connects, including for applications loaded from SQLite.

WAR probes still rewrite the host to `127.0.0.1` and the path to
`/__yooz/health`. WAR publication now rejects a non-loopback runtime
address. Core WAR probes refuse a non-loopback backend.

HTTP probe paths cannot contain CR, LF, spaces, or tabs.

Core probe tasks now observe shutdown while waiting for a semaphore
permit. Runtime tokens are redacted from `RouteMatch` and
`HealthTarget` Debug output.

## 3. Files created or modified

- `yooz-core/src/probe.rs`
- `yooz-core/src/lib.rs`
- `yooz-core/src/config.rs`
- `yooz-core/src/health.rs`
- `yooz-core/src/routing.rs`
- `yooz-manager/src/health.rs`
- `yooz-manager/src/supervisor.rs`
- `yooz-manager/src/lib.rs`
- `yooz-api/src/routes.rs`
- `yooz-api/src/server.rs`
- `yooz-api/tests/api.rs`
- `yooz-cli/src/main.rs`
- `yooz.toml`
- `docs/06-security.md`
- `docs/07-configuration-and-operations.md`
- `docs/INDEX.md`
- `docs/reports/phase-13-task-8.md`

## 4. Architectural decisions

- Application process probes are not a general network scanner.
- Core backend probes still follow configured backend addresses, but
  metadata and link-local backends are rejected even if a CIDR would
  otherwise allow them.
- Private application probes are opt-in. The default stays loopback.

## 5. Security implications

- Management API create can no longer point a health check at
  `169.254.169.254` or an arbitrary public host.
- A stored application with a prohibited host is marked unhealthy
  without connecting.
- WAR probes remain local and token-authenticated.

## 6. Commands executed

``` text
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
C:\Users\dev9.FARDUP\.m2\wrapper\dists\apache-maven-3.9.11-bin\6mqf5t809d9geo83kj4ttckcbc\apache-maven-3.9.11\bin\mvn.cmd -f yooz-runtime\pom.xml test
npm run lint
npm run typecheck
npm test
```

## 7. Actual test results

- `cargo fmt --check`: passed
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed
- `cargo test --workspace`: 160 passed, 0 failed
- Maven `yooz-runtime`: 16 passed
- Console lint, typecheck, and Vitest: 12 passed
- Health-gate integration tests: 12 passed
- WAR lifecycle integration tests: 8 passed
- JAR lifecycle integration tests: 7 passed

## 8. Known limitations

- Static Core backends may still target operator-configured private
  addresses. That is the existing reverse-proxy trust boundary.
- `allow_private_application_probes` expands application probes to the
  configured backend CIDRs. Metadata addresses stay blocked.
- Probe concurrency is bounded at 32 Core probes. Application probes
  remain one in-flight check per supervised process.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Prohibited destinations rejected | Passed |
| Local WAR probes still allowed | Passed |
| Timeout behavior preserved | Passed |
| Shutdown and reload still pass | Passed |
| Concurrent Core probe bound unchanged | Passed |
| Runtime tokens redacted from Debug | Passed |
| Task 1 and Task 2 tests still pass | Passed |

## 10. Remaining risks

- An operator who enables private application probes and widens
  `allowed_backend_cidrs` expands the probe destination set.
- DNS rebinding is reduced by rejecting hostnames other than
  `localhost`.

## 11. Recommended next task

Phase 13 Task 9 — Runtime monitoring and observability.
