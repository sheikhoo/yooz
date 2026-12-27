# Phase 7 load and soak report

Generated: 2026-12-24T13:51:12.7764055Z
Target: http://127.0.0.1:8080/health
Load requests: 200
Load errors: 0
Load duration seconds: 16.386
Load average latency ms: 6.859
Load p95 latency ms: 7.637
Soak seconds: 15
Soak requests: 2474
Soak errors: 0

This report records one local run. Re-run `scripts/load-soak.ps1` against a
live `yooz run` process to reproduce the measurement procedure.

## Environment

- OS: Microsoft Windows 10 Pro 10.0.19045
- CPU: Intel(R) Core(TM) i5-10400 CPU @ 2.90GHz
- Logical processors: 12
- RAM bytes: 17009971200
- YOOZ binary: target/release/yooz.exe
- Build profile: release
- Load generator: scripts/load-soak.ps1 using Invoke-WebRequest
