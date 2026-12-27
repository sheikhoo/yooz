# Phase 13 Task 6 — Management TLS Hardening

Date: 2026-12-27  
Scope: Management listener bounds, TLS client behavior, and session
cookie `Secure`. This task does not start secrets-at-rest work.

## 1. What was inspected

- Management TLS accept loop in `yooz-api/src/server.rs`
- Application listener connection limits, timeouts, and drain
- Loopback default and remote-bind TLS requirement
- Session cookie flags, CSRF header check, RBAC, and login limiter
- CLI management client URL handling
- Application listener routing, which serves `/health` locally and
  does not mount `/api/v1`

## 2. What changed

The management listener now uses the same class of bounds as the
application listener: connection semaphore, TLS handshake timeout,
header limits, header-read timeout, request timeout, and bounded
shutdown drain.

HTTP and TLS management connections share that loop. Certificates are
still loaded at bind time.

Session cookies add `Secure` when management TLS is configured.

The CLI accepts `https://` URLs, validates certificates, and never
retries HTTPS as HTTP. Remote `http://` URLs are rejected. Optional
`YOOZ_MANAGEMENT_CA` trusts a private management certificate.

Authentication, RBAC, CSRF confirmation, and login rate limiting were
left in place.

## 3. Files created or modified

- `Cargo.lock`
- `yooz-api/src/server.rs`
- `yooz-api/src/routes.rs`
- `yooz-api/tests/management_tls.rs`
- `yooz-cli/Cargo.toml`
- `yooz-cli/src/management.rs`
- `yooz-cli/tests/management_tls.rs`
- `docs/04-management-api.md`
- `docs/06-security.md`
- `docs/07-configuration-and-operations.md`
- `docs/INDEX.md`
- `docs/reports/phase-13-task-6.md`

## 4. Architectural decisions

- Management traffic stays on its own listener.
- Bounds reuse existing `[limits]` and `server.shutdown_timeout_seconds`
  instead of adding a second limit schema.
- Certificate reload remains a restart operation.
- CLI HTTPS uses rustls with webpki roots. A private CA is opt-in.

## 5. Security implications

- A remote management bind can no longer accept unbounded TLS
  connections or hang forever on a handshake.
- Plain HTTP against a TLS management listener does not serve API
  responses.
- Untrusted certificates fail closed.
- Cookie sessions on TLS management are marked `Secure`.
- Existing auth, CSRF, and RBAC checks remain required.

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
- `cargo test --workspace`: 139 passed, 0 failed
- Maven `yooz-runtime`: 16 passed
- Console lint, typecheck, and Vitest: 12 passed
- WAR lifecycle integration tests: 8 passed
- JAR lifecycle integration tests: 7 passed
- Management TLS integration tests: 2 passed
- CLI HTTPS management test: 1 passed

## 8. Known limitations

- Management certificates are not hot-reloaded.
- CLI HTTPS for a private certificate requires `YOOZ_MANAGEMENT_CA`.
- Loopback management can still use HTTP when TLS is not configured.
- Handshake timeout reuses `limits.idle_timeout_seconds`.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Loopback default unchanged | Passed |
| Remote management still requires TLS | Passed; existing config validation remains |
| Connection and resource limits added | Passed |
| Bounded shutdown and draining | Passed |
| CLI can connect when TLS is enabled | Passed |
| HTTPS never silently downgrades to HTTP | Passed |
| Certificate validation reports errors | Passed |
| Auth, RBAC, and CSRF not weakened | Passed; existing API tests still pass |

## 10. Remaining risks

- Operators who terminate TLS on a reverse proxy in front of loopback
  HTTP must still protect that hop.
- A stolen cookie on loopback HTTP is not marked `Secure` because TLS
  is off.

## 11. Recommended next task

Phase 13 Task 7 — Secrets at rest.
