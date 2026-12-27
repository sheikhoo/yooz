# Phase 13 final release-readiness audit

Date: 2026-12-27  
Host: Windows 10 Pro 10.0.19045, Intel Core i5-10400, Java 21, rustc
1.100.1  
Workspace: not a Git checkout; no commit hash is available.

This audit follows Phase 13 Tasks 1–13. YOOZ is not production-ready.

## 1. Executive summary

Phase 13 closed the original Critical WAR route defect and most High
findings from `YOOZ-TECHNICAL-AUDIT.md`. Automated tests on this
Windows host passed. Documentation no longer claims Servlet, TCK, or
Tomcat compatibility.

Release is still blocked by an unselected license, incomplete process
isolation by default, a limited WAR/Servlet subset, HTTP/2 absence,
and a measured Spring Boot proxy collapse at 32 connections.

## 2. Completed tasks

| Task | Result |
| --- | --- |
| 1 WAR lifecycle reliability | Previously complete; WAR lifecycle tests still pass |
| 2 Health-gated proxying | Previously complete; 12 health-gate tests still pass |
| 3 JAR route publication | Complete; 7 JAR lifecycle HTTP tests passed |
| 4 Archive extraction security | Complete |
| 5 Process isolation | Partial: optional and fail-closed; default `off` |
| 6 Management TLS hardening | Complete for implemented bounds and CLI HTTPS |
| 7 Secrets at rest | Complete for application environment values |
| 8 Health probe security | Complete for destination policy |
| 9 Runtime monitoring | Complete for honest available metrics |
| 10 Test coverage | Complete for the added HTTP/authz gaps |
| 11 Documentation and OSS files | Complete except `LICENSE` |
| 12 Benchmarks | Complete; results published, including proxy failure |
| 13 Servlet assessment | Complete; no compatibility claim |

## 3. Unresolved findings

Original audit findings:

| ID | Status |
| --- | --- |
| C1 stale WAR route after activate | Resolved |
| H1 delete leaves WAR route | Resolved |
| H2 health not used to refuse traffic | Resolved for checked backends |
| H3 API-created JAR unpublished | Resolved when `backendAddress` is set and ready |
| H4 child JVMs use YOOZ OS account | Residual. Isolation is optional. Windows required mode uses Job Objects and keeps the YOOZ account |
| H5 no uncompressed extraction cap | Resolved |
| H6 management TLS unbound | Resolved for the implemented connection, timeout, and drain bounds |
| H7 env plaintext in SQLite | Resolved for application `env` when a secrets key is configured |

Remaining operational gaps:

- Default `server.http_bind` is still `0.0.0.0:8080`. Sample `yooz.toml`
  uses loopback.
- Application TLS is optional on a public bind.
- Management session cookies gain `Secure` only when management TLS is
  configured.
- CSRF confirmation remains the static header `x-yooz-csrf: 1`.
- Deployment `created_by` is still the literal `system`.
- Proxy still sets `X-Forwarded-Proto: http`.
- Upload still buffers the artifact in memory up to `max_upload_bytes`.
- WAR BASIC realm passwords remain plaintext in
  `WEB-INF/yooz-realm.properties`.
- `/api/v1/system/info` still reports `"phase": 12`.
- Linux packaging and Linux isolation permission tests were not run.
- The workspace has no Git metadata, so CI was not observed here.

## 4. Security findings

No new Critical finding was reproduced in this audit.

High residual:

- Isolation defaults to `off`. Child JVMs can share the YOOZ account
  and survive a force-kill.
- Servlet container remains a subset. Unsupported calls fail, but
  `ServletContext` still reports version 6.1.

Medium residual:

- Public application bind default and optional application TLS.
- Static CSRF header.
- In-memory upload buffer.
- WAR realm file stores raw passwords.
- `rustls-pemfile` 2.2.0 unmaintained warning `RUSTSEC-2025-0134`.

Positive checks on this host:

- Unauthenticated `/api/v1/system/info` returned 401.
- Management listener in the packaged probe stayed on loopback.
- Application environment values are encrypted at rest when a key is
  present.
- No `LICENSE`-adjacent private key files were found in the source
  tree.
- `cargo audit` reported no vulnerability, one allowed warning.
- `npm audit` reported 0 vulnerabilities.

## 5. Test results

Executed on 2026-12-27:

| Command | Result |
| --- | --- |
| `cargo fmt --check` | Passed |
| `cargo clippy --workspace --all-targets --all-features -- -D warnings` | Passed |
| `cargo test --workspace` | 172 passed, 0 failed |
| `mvn -f examples/war-fixtures/pom.xml -DskipTests package` | Passed |
| `mvn -f examples/sample-spring-boot/pom.xml -DskipTests package` | Passed |
| `mvn -f yooz-runtime/pom.xml test package` | 16 passed, package succeeded |
| Console `npm run lint` | Passed |
| Console `npm run typecheck` | Passed |
| Console `npm test` | 12 passed |
| Console `npm run build` | Passed |
| `powershell -File scripts/release-ops.ps1` | `release operations probe passed` |

Task 1 and Task 2 regression suites:

- WAR lifecycle: 8 passed
- Health gate: 12 passed
- JAR lifecycle: 7 passed

Packaged archive SHA-256:
`3e21e3e48fd27263dff3e97ce55baef368112b91b8308971f0fe5f5e9ecc5783`

Live Console check against the packaged management listener:

- Login page loaded
- Administrator sign-in succeeded
- Overview, Monitoring, Applications, Deployments, Configuration, and
  Servers pages rendered
- Empty application and deployment states were shown
- Configuration page states that secret values are not returned

## 6. Platform compatibility

Verified on Windows x86_64 only.

- Linux packaging scripts were not executed.
- Linux uid/cgroup isolation was not executed.
- macOS is not a documented target.

Windows required isolation applies Job Objects. It does not create a
dedicated application account.

## 7. Performance results

See `docs/benchmarks/summary.md`.

On this host, direct Spring Boot had the highest throughput. WAR
through YOOZ completed the 32-connection run with HTTP 200 responses.
Spring Boot behind YOOZ returned almost only HTTP 502/503 at 32
connections, while 1-connection and 8-connection diagnostic runs
returned only HTTP 200.

These measurements do not support a claim that YOOZ is faster than
direct Spring Boot.

## 8. Servlet compatibility status

YOOZ runs a documented WAR subset over HTTP/1.1. The Task 13
assessment is in `docs/reports/phase-13-servlet-assessment.md`.

- Jakarta Servlet 6.1 compatibility is not claimed
- Servlet TCK 6.1.1 was not executed
- HTTP/2 is not implemented
- JSP, web fragments, FORM, and DIGEST are not implemented

## 9. Release blockers

1. Project license is unselected and `LICENSE` is absent. Owner and
   intellectual-property review are still required.
2. YOOZ is not a production isolation boundary while
   `[isolation] mode` defaults to `off` and Windows children share the
   YOOZ account.
3. WAR support is not Servlet-compatible and HTTP/2 is missing.
4. Spring Boot behind YOOZ failed most requests at 32 connections on
   the measured host.
5. Linux packaging and isolation were not verified in this session.

## 10. Recommended next steps

1. Obtain owner authority and select a license before publication.
2. Make isolation defaults and Windows account limits explicit in any
   operator hardening guide, and add a dedicated Windows identity
   design if stronger isolation is required.
3. Root-cause the 32-connection JAR proxy collapse before advertising
   concurrent reverse-proxy capacity.
4. Keep WAR work on the Task 13 roadmap. Do not start a TCK claim.
5. Execute Linux packaging and isolation tests on a Linux host.
6. Replace or retire `rustls-pemfile` when a maintained crate is
   available.
7. Do not mark YOOZ production-ready until the blockers above are
   closed or explicitly accepted by the owner.
