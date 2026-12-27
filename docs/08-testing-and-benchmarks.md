# Testing and Benchmark Strategy

## 1. Test pyramid

-   Unit tests: route matching, configuration validation, state
    transitions, parsers.
-   Integration tests: HTTP proxy, management API, process lifecycle,
    SQLite.
-   End-to-end tests: deploy a sample app, health-check, route traffic,
    stop/restart.
-   Security tests: authz, path traversal, upload limits, malformed
    requests.
-   Compatibility tests: Java and later Servlet behavior.
-   Load tests: throughput, latency, memory, CPU, connection behavior.

## 2. Required CI checks

Rust: - `cargo fmt --check` -
`cargo clippy --workspace --all-targets --all-features -- -D warnings` -
`cargo test --workspace`

Console: - package manager frozen install - lint - typecheck - unit
tests - production build

Add platform matrix for Linux and Windows as project maturity allows.

## 3. Benchmark scenarios

A. Direct Spring Boot application.\
B. Same application behind YOOZ.\
C. Multiple applications behind YOOZ.\
D. Later: WAR hosted by YOOZ Servlet container.

## 4. Metrics

-   Requests/sec
-   P50, P95, P99 latency
-   Error rate
-   CPU utilization
-   RSS memory
-   Active connections
-   Startup time
-   GC metrics for JVM apps

Report Rust Core memory separately from child JVM memory.

Phase 7 load/soak procedure: start `yooz run`, then execute
`scripts/load-soak.ps1`. The script writes
`docs/reports/phase-7-load-soak.md` from measured `/health` requests
when that older report path is requested.

Phase 12 baseline procedure: start a packaged `yooz run`, then execute
`scripts/load-soak.ps1`. The default report is
`docs/reports/phase-12-performance-baseline.md`. That baseline is one
local `/health` run, not a Spring Boot reverse-proxy comparison.

Phase 13 comparative procedure: `powershell -File scripts/benchmark.ps1`.
Results are in `docs/benchmarks/`. Those measurements do not claim that
YOOZ is faster than direct Spring Boot.

Phase 8 process-model procedure: run
`scripts/phase-8-process-model.ps1` on Windows or
`scripts/phase-8-process-model.sh` on Linux. The probe writes
`docs/reports/phase-8-process-model.md`. It is not a Servlet or WAR
benchmark.

## 5. Tools

-   wrk
-   k6
-   oha
-   Linux perf
-   OS process metrics

## 6. Reproducibility

Every benchmark report includes: - commit hash - build profile - OS and
kernel - CPU/RAM - JVM version and flags - app version and endpoint -
load generator and configuration - warm-up duration - measurement
duration - concurrency - raw output - analysis

Do not compare runs from different hardware/configuration without
qualification.

## 7. Current automated coverage

Rust workspace tests cover HTTP parsing and limits, keep-alive, idle
timeouts, request timeouts, reverse-proxy errors, health gating, WAR and
JAR public routes, archive extraction limits, isolation, management TLS,
secret redaction, and Management API authz including CSRF, viewer
denial, and login rate limiting.

Maven tests cover WAR archive extraction and the WAR runtime fixture
suite. Console tests cover API helpers, permissions, query state, and
server registration.

Public HTTP behavior is tested on the application listener. Management
behavior is tested on the management listener.

## 8. Initial acceptance

-   Functional correctness before performance claims.
-   No unexplained errors under the defined test.
-   Stable resource usage during a sustained test.
-   No unbounded growth in queues, memory, or open handles.
-   Document baseline and regressions.
