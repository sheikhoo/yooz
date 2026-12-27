# Phase 13 Task 12 — Performance Benchmarking

Date: 2026-12-27  
Scope: reproducible local comparison of direct Spring Boot, Spring Boot
behind YOOZ, and WAR through YOOZ. No performance claim is made beyond
the measured numbers.

## 1. What was inspected

- Sample Spring Boot `/hello` endpoint
- `minimal-hello.war` `/hello` mapping
- `yooz run` JAR and WAR publication
- Existing sequential `/health` baseline
- Availability of wrk, k6, and oha on this host

## 2. What changed

Added benchmark configs, a PowerShell runner, raw oha output, and a
readable summary. `oha` 1.17.0 was installed because wrk and k6 were
not present.

## 3. Files created or modified

- `scripts/benchmark.ps1`
- `docs/benchmarks/README.md`
- `docs/benchmarks/summary.md`
- `docs/benchmarks/yooz-proxy.toml`
- `docs/benchmarks/yooz-war.toml`
- `docs/benchmarks/raw/*.json`
- `docs/08-testing-and-benchmarks.md`
- `docs/known-limitations.md`
- `docs/INDEX.md`
- `docs/PHASES.md`
- `docs/reports/phase-13-task-12.md`

## 4. Architectural decisions

- Core RSS and JVM RSS are reported separately.
- Failed proxy responses are included, not dropped.
- Extra 1-connection and 8-connection proxy runs are labeled as
  additional observations.

## 5. Security implications

- Benchmark listeners stayed on loopback.
- Isolation remained off, matching the default.

## 6. Commands executed

``` text
cargo install oha --locked
cargo build -p yooz-cli --release
powershell -File scripts/benchmark.ps1
oha --no-tui -c 1 -z 10s ...
oha --no-tui -c 8 -z 10s ...
```

The first `scripts/benchmark.ps1` run timed out waiting for the proxied
JAR after the direct scenario. Ports and leftover processes were
cleaned, the script waited for ports to free, and the suite was rerun
successfully.

## 7. Actual test results

Measured primary 32-connection, 15-second results:

- Direct Spring Boot cold: 81713.58 req/s, P50 0.276 ms, P95 0.776 ms,
  P99 1.538 ms, all HTTP 200
- Direct Spring Boot warm: 92716.57 req/s, P50 0.269 ms, P95 0.545 ms,
  P99 1.057 ms, 1390930 HTTP 200 and 860 socket errors
- Spring Boot behind YOOZ cold: 3257.43 req/s, 27 HTTP 200, 8077 HTTP
  502, 40919 HTTP 503
- Spring Boot behind YOOZ warm: 1879.77 req/s, 25 HTTP 200, 9728 HTTP
  502, 18474 HTTP 503
- WAR through YOOZ cold: 7785.23 req/s, P50 4.025 ms, all HTTP 200
- WAR through YOOZ warm: 7804.75 req/s, P50 4.038 ms, all HTTP 200

Additional proxy observations: 1 connection and 8 connections returned
only HTTP 200.

## 8. Known limitations

- One host, one run of the primary suite.
- Shutdown timing used `Stop-Process`.
- This workspace has no Git commit hash.
- The 32-connection proxy failure was measured, not root-caused in this
  task.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Direct, proxied JAR, and WAR scenarios measured | Passed |
| Throughput, latency, errors, CPU, memory, startup, shutdown recorded | Passed |
| Cold and warm runs separated | Passed |
| Raw results and summary published | Passed |
| No unsupported faster-than claim | Passed |

## 10. Remaining risks

- Spring Boot behind YOOZ is not stable at 32 connections on this host.
- `oha` successRate is not an HTTP 200 rate.

## 11. Recommended next task

Phase 13 Task 13 — WAR / Servlet compatibility assessment.
