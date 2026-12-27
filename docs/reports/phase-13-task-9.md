# Phase 13 Task 9 — Runtime Monitoring and Observability

Date: 2026-12-27  
Scope: Management metrics honesty and JVM internals. This task does
not add JFR recording and does not put metric collection on the
application request path.

## 1. What was inspected

- `/api/v1/system/metrics/summary` and history retention
- Application metrics and JVM identity endpoints
- Process CPU/RSS sampling
- Console monitoring and application detail pages
- Existing request counters, P95 buckets, and bounded history

## 2. What changed

System metrics now report `null` latency and error rate until at least
one request is recorded. `jvmRssBytes` is `null` when child PIDs exist
but none could be sampled. Backend health is included when the
application router is attached.

Application metrics now include uptime, health, failure reason, and
backend health.

The JVM endpoint still reports Java identity. It also reports live
status, PID, uptime, CPU, and RSS. Heap and thread counts are collected
with `jcmd` on the management plane, with a two-second timeout. If
`jcmd` cannot attach, those fields stay `null`. GC collection counts
and JFR remain unavailable.

The Console application page shows uptime, restart count, backend
health, heap, and threads. Missing values stay `Unavailable`.

## 3. Files created or modified

- `yooz-api/src/jvm_metrics.rs`
- `yooz-api/src/lib.rs`
- `yooz-api/src/routes.rs`
- `yooz-api/tests/api.rs`
- `yooz-api/openapi/openapi.json`
- `yooz-console/src/lib/types.ts`
- `yooz-console/src/app/applications/view/page.tsx`
- `docs/04-management-api.md`
- `docs/INDEX.md`
- `docs/reports/phase-13-task-9.md`

## 4. Architectural decisions

- Metric collection stays off the application request path.
- History remains capped at 120 samples.
- JMX remote ports are not opened. Local `jcmd` is used only when the
  JDK tool is present.
- JFR is recorded as future diagnostic work.

## 5. Security implications

- Metric payloads do not include environment values or runtime tokens.
- `jcmd` runs against the supervised PID only.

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
- `cargo test --workspace`: 164 passed, 0 failed
- Maven `yooz-runtime`: 16 passed
- Console lint, typecheck, and Vitest: 12 passed
- WAR lifecycle integration tests: 8 passed
- JAR lifecycle integration tests: 7 passed

## 8. Known limitations

- GC collection counts are not reported.
- JFR is not enabled.
- Heap and thread counts require a JDK `jcmd` that can attach to the
  child process.
- Management API tests that do not attach an application router return
  `backendHealth: null` on the system summary.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Bounded metric history | Passed |
| Unavailable metrics are null, not invented zeros | Passed |
| Process status, uptime, CPU, RSS, restarts | Passed |
| Heap and threads only when measured | Passed |
| Request count and proxy errors exposed | Passed |
| Console updated only for new reliable fields | Passed |
| Task 1 and Task 2 tests still pass | Passed |

## 10. Remaining risks

- `jcmd` attach can fail under some Windows integrity or permission
  setups. The API then returns unavailable heap and thread fields.
- CPU percent from `sysinfo` is a sampled OS value, not a JVM MXBean.

## 11. Recommended next task

Phase 13 Task 10 — Test coverage and regression hardening.
