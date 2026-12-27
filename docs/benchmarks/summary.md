# Benchmark summary

Date: 2026-12-27  
Host: Windows 10 Pro 10.0.19045, Intel Core i5-10400, 6 cores / 12
threads, 17009971200 bytes RAM  
Java: 21+35  
YOOZ: `cargo build -p yooz-cli --release`  
Load generator: oha 1.17.0  
Commit hash: unavailable; this workspace is not a Git checkout

JVM settings: default JDK 21 flags. The sample JAR was started with
`--server.port=18081`. YOOZ isolation was `off`.

YOOZ settings: `docs/benchmarks/yooz-proxy.toml` and
`docs/benchmarks/yooz-war.toml`. Management listeners stayed on
loopback.

Primary scenario: 32 connections, 15 seconds, keep-alive, wait for
in-flight requests. Cold means the first load after readiness. Warm
means a second identical load on the same process.

`oha` `successRate` counts completed HTTP responses. HTTP 200 counts
below come from `statusCodeDistribution`.

## Primary 32-connection results

| Scenario | Run | Requests/sec | P50 ms | P95 ms | P99 ms | HTTP 200 | Other |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Direct Spring Boot `/hello` | cold | 81713.58 | 0.276 | 0.776 | 1.538 | 1226879 | none |
| Direct Spring Boot `/hello` | warm | 92716.57 | 0.269 | 0.545 | 1.057 | 1390930 | 860 socket errors (`10048`) |
| Spring Boot behind YOOZ | cold | 3257.43 | 4.123 | 45.211 | 62.853 | 27 | 8077×502, 40919×503 |
| Spring Boot behind YOOZ | warm | 1879.77 | 4.646 | 57.906 | 76.060 | 25 | 9728×502, 18474×503 |
| WAR through YOOZ `/hello` | cold | 7785.23 | 4.025 | 5.580 | 6.559 | 116871 | none |
| WAR through YOOZ `/hello` | warm | 7804.75 | 4.038 | 5.550 | 6.446 | 117131 | none |

The Spring Boot behind YOOZ 32-connection run did not stay healthy.
Almost every response was HTTP 502 or 503. YOOZ logs recorded backend
request failures followed by health-gate 503 responses. Those latency
numbers include failed responses and must not be read as successful
proxy throughput.

## Additional proxy observations

These runs used the same JAR-behind-YOOZ process model, 10 seconds,
after a successful `/hello` readiness check.

| Connections | Requests/sec | P50 ms | P95 ms | P99 ms | HTTP 200 |
| --- | --- | --- | --- | --- | --- |
| 1 | 3215.88 | 0.261 | 0.540 | 0.872 | 32181 |
| 8 | 3012.25 | 0.968 | 1.723 | 88.052 | 30169 |

At 1 and 8 connections the proxy returned only HTTP 200. Direct Spring
Boot remained much higher throughput on this host.

## Startup, shutdown, CPU, memory

| Scenario | Startup ms | Stop-Process shutdown ms | Sampled processes after load |
| --- | --- | --- | --- |
| Direct Spring Boot | 2390 | 32 | java CPU 218.547 s, RSS 343789568 |
| Spring Boot behind YOOZ | 6560 | 12 | yooz CPU 64.797 s, RSS 13934592; java CPU 7.688 s, RSS 167333888 |
| WAR through YOOZ | 551 | 39 | yooz CPU 20.219 s, RSS 15757312; java CPU 22.141 s, RSS 219959296 |

Startup is time from process launch to the first HTTP 200 on the
measured URL. Shutdown is `Stop-Process`, not a graceful Ctrl+C drain.
CPU seconds are the Windows process total at sample time, including
startup and both load runs. Core and JVM memory are listed separately.

The proxy Java CPU is low because the 32-connection run failed most
requests.

## Interpretation

- Direct Spring Boot was the highest throughput path on this host.
- WAR through YOOZ completed the 32-connection run with only HTTP 200.
- Spring Boot behind YOOZ succeeded at 1 and 8 connections and failed
  most requests at 32 connections.
- These numbers do not support a claim that YOOZ is faster than direct
  Spring Boot.

Raw files: `docs/benchmarks/raw/`.
