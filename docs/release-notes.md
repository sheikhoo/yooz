# YOOZ 0.1.0 release notes

Date: 2026-12-27

YOOZ 0.1.0 is an in-progress release candidate of the Rust Core,
Management API, Console, executable-JAR supervisor, and limited WAR
runtime. It is not production-ready.

## Included

- HTTP/1.1 ingress, routing, reverse proxy, optional TLS
- Executable JAR process supervision
- Authenticated Management API and Embedded Console
- Multi-server Console connections
- Limited WAR runtime owned by YOOZ
- Windows and Linux packaging scripts
- `yooz backup` and `yooz restore`
- Console registration and upload for JAR and WAR
- CLI `login`, `apps`, and `deploy` against the Management API
- API-created JAR route publication after backend readiness
- Bounded WAR extraction
- Optional process isolation
- Management connection and TLS bounds
- Encrypted application environment values
- Loopback-default application health probes
- Honest management metrics with unavailable fields left `null`

## Not included

- Project license selection
- Signed installers
- Outbound Agent
- HTTP/2
- Servlet TCK execution
- Jakarta Servlet compatibility claim
- Dedicated Windows application accounts

## Known limitations

- GitHub Actions were not observed in this workspace.
- Linux packaging and install scripts were not executed on the Windows
  verification host.
- `rustls-pemfile` 2.2.0 is unmaintained; no fixed upgrade is published.
- Force-killing YOOZ can leave child JVMs running when isolation is off.
- Windows and Linux process isolation are not identical. Windows Job
  Objects do not replace a dedicated application account.
- The `/health` baseline is one local sequential run.
- Isolation defaults to `off`. Windows does not launch children under a
  dedicated account.
- Comparative benchmarks are in `docs/benchmarks/`. Spring Boot behind
  YOOZ failed most requests at 32 connections on the measured host.
- `/api/v1/system/info` still reports `"phase": 12`.
- The final Phase 13 audit is `docs/reports/phase-13-final-audit.md`.
  YOOZ is not production-ready.

## Upgrade notes

Stop the server, back up, replace binaries with the packaging scripts,
and keep `data/` and `yooz.toml`. Schema migrations run on startup.
