# Phase 13 Task 2 — Health-Gated Proxying

Date: 2026-12-27  
Scope: Core backend health state, active probes, and request
eligibility. This task does not publish JAR routes from the Management
API and does not start Task 3.

## 1. What changed

The application listener now refuses new requests to an ineligible
backend. Health state lives beside the immutable routing snapshot.
Active probes update an atomic eligibility flag. Request handling does
not query SQLite or the filesystem.

When health checks are disabled or omitted, routing keeps the previous
always-eligible behavior.

## 2. Root cause

`handle_request` matched a route and forwarded immediately.
`Router::is_healthy` was consulted only in a failure log. Proxy success
or failure flipped a boolean, but that flag did not select or refuse a
backend. Static TOML backends had no Core health checker. A single proxy
failure could mark a backend unhealthy without thresholds, while traffic
continued to flow.

## 3. Health state transition model

States: `starting`, `healthy`, `unhealthy`, `recovering`, `unknown`.

- Checks disabled: `healthy`, always eligible.
- Checks enabled, new backend: `starting`, ineligible.
- Consecutive successes below `healthy_threshold`: `recovering`.
- Consecutive successes reaching `healthy_threshold`: `healthy`.
- Healthy backend below `unhealthy_threshold` failures: stays `healthy`.
- Failures reaching `unhealthy_threshold`: `unhealthy`.
- A failure while `recovering`: `unhealthy`.
- Missing record: `unknown`, ineligible.

`unknown` is only a fallback. Every configured or published backend
receives an initialized record, so a backend cannot stay permanently
unavailable because health was never created.

## 4. Backend eligibility rules

- Only `healthy` backends receive new requests.
- `starting`, `recovering`, `unhealthy`, and `unknown` receive HTTP 503
  with code `backend_unavailable`.
- YOOZ does not fall back to an ineligible backend.
- In-flight requests already forwarded are not cancelled solely because
  health later changes.
- Each route still maps to one backend. Independent backends on the
  same listener are gated separately.

Backend types:

- Static TOML backends: checks omitted means disabled and eligible.
  `[backends.health]` enables TCP or HTTP probes against the backend
  address.
- External HTTP backends: same TOML policy as other static backends.
- WAR runtime backends: published after Task 1 readiness, then probed
  at `/__yooz/health` with the runtime token unless
  `health.war_enabled = false`. Crash restart still unpublishes first.
- JAR applications: still routable only through operator-configured
  TOML backends and routes. Supervisor process health is separate.

## 5. Configuration changes

New optional `[health]` section for WAR defaults:

- `war_enabled` default `true`
- `interval_seconds` default `5`
- `connect_timeout_seconds` default `1`
- `timeout_seconds` default `2`
- `unhealthy_threshold` default `3`
- `healthy_threshold` default `1`

New optional `[backends.health]` table:

- `enabled`, `type` (`http` or `tcp`), `path`
- `interval_seconds`, `connect_timeout_seconds`, `timeout_seconds`
- `unhealthy_threshold`, `healthy_threshold`
- `expected_status_min`, `expected_status_max`

Unknown keys remain rejected. At most 256 backends may enable active
checks.

## 6. Files created or modified

- `yooz-core/src/health.rs`
- `yooz-core/src/routing.rs`
- `yooz-core/src/config.rs`
- `yooz-core/src/http.rs`
- `yooz-core/src/server.rs`
- `yooz-core/src/lib.rs`
- `yooz-core/tests/health_gate.rs`
- `yooz-core/tests/proxy.rs`
- `docs/02-rust-core.md`
- `docs/03-java-runtime-and-war.md`
- `docs/07-configuration-and-operations.md`
- `docs/11-war-container-design.md`
- `docs/INDEX.md`
- `README.md`
- `yooz.toml`
- `docs/reports/phase-13-task-2.md`

## 7. Commands executed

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

Maven used JDK 21 at `C:\Program Files\Java\jdk-21` and Maven 3.9.11
from `%USERPROFILE%\.m2\wrapper\dists`. Console commands ran in
`yooz-console`.

## 8. Test results

Observed results:

- `cargo fmt --check`: passed
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed
- `cargo test --workspace`: 112 passed, 0 failed
- `yooz-core` unit tests: 31 passed
- `yooz-core/tests/health_gate.rs`: 12 passed
- `yooz-api/tests/war_lifecycle.rs`: 8 passed
- Maven `yooz-runtime` tests: 8 passed
- Console lint, typecheck, and Vitest: 12 passed

HTTP evidence from `health_gate.rs`:

1. A recovered healthy backend returned 200 for `GET /hello`.
2. After the failure threshold, `GET /hello` returned 503
   `backend_unavailable` and the backend hit count did not increase.
3. A backend whose health path returned 500 never became eligible and
   `GET /hello` returned 503.
4. One failed probe below the threshold left the backend healthy and
   `GET /hello` still returned 200.
5. After recovery, `GET /back` returned 200.
6. A backend that was not yet listening returned 503, then 200 after it
   started and passed the recovery threshold.
7. `/one` returned 503 while `/two` stayed 200; after `/one` recovered
   it returned 200 again.
8. An in-flight `GET /hold` completed with 200 after the backend became
   unhealthy; the next request returned 503.
9. Reload kept an unhealthy backend unhealthy and `GET /hello` stayed
   503.
10. A backend with checks omitted stayed eligible even when `/health`
    returned 500.
11. HTTP 418 on the health path made the backend ineligible.
12. A health endpoint that accepted the connection and did not respond
    before `timeout_seconds` made the backend ineligible.

Task 1 WAR lifecycle tests continued to pass, including activation
without public 502, failed activation, rollback, delete, crash restart,
isolation, and reload.

## 9. Known limitations

- One route still selects one backend. Load-balanced backend pools are
  not part of the current schema.
- TOML backends remain eligible unless `[backends.health]` enables
  checks.
- Supervisor JAR health does not automatically change Core eligibility.
- `[health]` WAR defaults are applied at process start, matching other
  proxy client settings that are not hot-reloaded.
- A WAR registered at `/` still matches unmatched paths at WAR priority.
- Proxying of backends with checks disabled is still not gated on probe
  results.
- JAR API route publication remains a separate task.
- Health-check host restriction for application process checks remains
  an earlier audit item.

## 10. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Healthy backend receives traffic | Passed |
| Unhealthy backend receives no new traffic | Passed |
| No healthy backend returns HTTP 503 | Passed |
| Failure threshold works | Passed |
| Recovery threshold works | Passed |
| Temporary failures do not flap | Passed |
| Independent backends stay isolated | Passed |
| In-flight requests are not cancelled by health change | Passed |
| Reload preserves unhealthy state | Passed |
| Task 1 WAR lifecycle tests still pass | Passed |
| No SQLite or filesystem access on the request path | Passed |

## 11. Architectural decisions

These follow the existing Core snapshot model:

- Health state is stored beside the snapshot, not inside it.
- Eligibility is an atomic flag read on the request path.
- Active checks are opt-in for TOML backends so existing deployments
  keep current routing until an operator enables probes.
- WAR backends enable Core probes by default because Task 1 already
  publishes a loopback runtime with a known health path and token.

Approval is requested only if a later task should add multi-backend
load balancing for one route, or if TOML backends should enable health
checks by default.

## 12. Recommended next task

Phase 13 Task 2 is complete. Do not start Task 3 until explicitly
requested. The next reliability item, if requested separately, is JAR
API route publication.
