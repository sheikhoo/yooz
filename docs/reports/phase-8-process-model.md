# Phase 8 WAR process-model probe

Generated: 2026-12-24T13:59:31.0440829Z

This probe is research evidence only. It is not a Servlet container and
does not run WAR applications.

## Workload

- Application slots: 4
- Payload per slot: 8 MiB
- Hold time: 8000 ms
- Isolated model: one JVM process per slot
- Shared model: one JVM with 4 child URLClassLoaders

## Results

- Isolated startup until all ready files existed: 380.2 ms
- Isolated combined Working Set: 200400896 bytes
- Shared startup until ready file existed: 194.2 ms
- Shared Working Set: 75497472 bytes

## Environment

- OS: Microsoft Windows 10 Pro 10.0.19045
- CPU: Intel(R) Core(TM) i5-10400 CPU @ 2.90GHz
- Logical processors: 12
- RAM bytes: 17009971200
- Java: 21 2023-09-19 LTS, Java HotSpot 64-Bit Server VM 21+35-LTS-2513

Re-run `scripts/phase-8-process-model.ps1` to reproduce the measurement
procedure. Numbers vary by machine load and JVM ergonomics. The Linux
script was not executed on this Windows host.
