# YOOZ load and soak report

Generated: 2026-12-24T17:50:38.5802166Z
Target: http://127.0.0.1:18080/health
Load requests: 200
Load errors: 0
Load duration seconds: 16.334
Load average latency ms: 6.597
Load p50 latency ms: 6.256
Load p95 latency ms: 7.043
Load p99 latency ms: 8.922
Soak seconds: 15
Soak requests: 2438
Soak errors: 0
Core working set bytes: 10862592

## Environment

- OS: Microsoft Windows 10 Pro 10.0.19045
- CPU: Intel(R) Core(TM) i5-10400 CPU @ 2.90GHz
- Logical processors: 12
- RAM bytes: 17009971200
- Build profile: release
- Measured binary: dist/ops-prefix/yooz.exe packaged by scripts/package.ps1
- Load generator: scripts/load-soak.ps1 using Invoke-WebRequest
- Concurrency: 1
- Warm-up: none
- Commit hash: unavailable unless the operator records it separately

This report records one local run of the application /health endpoint.
It is not a Spring Boot reverse-proxy benchmark and does not invent JVM
metrics. Re-run `scripts/load-soak.ps1` against a live `yooz run`
process to reproduce the measurement procedure.
