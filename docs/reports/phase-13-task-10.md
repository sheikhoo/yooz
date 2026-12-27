# Phase 13 Task 10 — Test Coverage and Regression Hardening

Date: 2026-12-27  
Scope: Close remaining HTTP and Management API regression gaps after
Tasks 3–9. Existing tests were preserved. No production behavior was
changed to make tests pass.

## 1. What was inspected

- Application listener tests for parsing, header limits, body limits,
  malformed requests, request IDs, and shutdown
- Reverse-proxy tests for streaming, forwarded headers, 502, 504,
  oversized bodies, prefix stripping, and reload
- Health-gate, WAR lifecycle, and JAR lifecycle HTTP tests
- Management API tests for authentication, CRUD, pagination, OpenAPI,
  deployments, rollback, TLS, secrets, and health-host policy
- Role checks, CSRF middleware, login limiter, and SSE route
- Maven WAR archive and runtime tests, Console unit tests

## 2. What changed

Added HTTP tests for:

- Keep-alive reuse of one application connection
- Idle timeout closing an unused connection
- Connection-limit drop of extra clients
- Request timeout returning HTTP 408
- Viewer start denial returning HTTP 403
- Login rate limiting returning HTTP 429
- Cookie mutations requiring `x-yooz-csrf: 1`
- Authenticated SSE stream opening as `text/event-stream`

Updated the testing document with the current automated coverage.

## 3. Files created or modified

- `yooz-core/tests/http_server.rs`
- `yooz-core/tests/proxy.rs`
- `yooz-api/tests/security.rs`
- `docs/08-testing-and-benchmarks.md`
- `docs/INDEX.md`
- `docs/reports/phase-13-task-10.md`

## 4. Architectural decisions

- New tests exercise the real application and management listeners.
- Existing WAR, JAR, health-gate, TLS, archive, isolation, and secret
  tests were kept unchanged.
- Viewer accounts are created through the store because the public API
  has no user-management endpoint.

## 5. Security implications

- CSRF, RBAC, and login limiting are now verified over HTTP.
- Unauthenticated SSE access is rejected.
- Tests do not log passwords or session tokens.

## 6. Commands executed

``` text
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
C:\Users\dev9.FARDUP\.m2\wrapper\dists\apache-maven-3.9.11-bin\6mqf5t809d9geo83kj4ttckcbc\apache-maven-3.9.11\bin\mvn.cmd -f yooz-runtime\pom.xml test
C:\Users\dev9.FARDUP\.m2\wrapper\dists\apache-maven-3.9.11-bin\6mqf5t809d9geo83kj4ttckcbc\apache-maven-3.9.11\bin\mvn.cmd -f examples\war-fixtures\pom.xml test
C:\Users\dev9.FARDUP\.m2\wrapper\dists\apache-maven-3.9.11-bin\6mqf5t809d9geo83kj4ttckcbc\apache-maven-3.9.11\bin\mvn.cmd -f examples\sample-spring-boot\pom.xml -DskipTests package
npm run lint
npm run typecheck
npm test
```

The Console package has no formatter script.

## 7. Actual test results

- `cargo fmt --check`: passed
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed
- `cargo test --workspace`: 172 passed, 0 failed
- Maven `yooz-runtime`: 16 passed
- Console lint: passed
- Console typecheck: passed
- Console Vitest: 12 passed
- WAR lifecycle integration tests: 8 passed
- JAR lifecycle integration tests: 7 passed
- Health-gate integration tests: 12 passed
- New security HTTP tests: 4 passed

## 8. Known limitations

- HTTP/2 is not implemented and is not tested.
- Duplicate context-path rejection is covered by router unit tests.
- Linux cgroup isolation tests still require `YOOZ_TEST_CGROUP`.
- This task did not run a soak or comparative benchmark.
- Console browser verification was not part of this task.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| New HTTP tests cover remaining authz and listener gaps | Passed |
| Existing tests were not weakened | Passed |
| Task 1 and Task 2 tests still pass | Passed |
| Formatting, lint, Maven, and Console checks passed | Passed |

## 10. Remaining risks

- Some Windows connection-limit races require retries inside the test.
  The assertion still requires the extra client to be refused while the
  limit is held.
- Platform-privileged isolation tests remain environment-dependent.

## 11. Recommended next task

Phase 13 Task 11 — Documentation, license, and open-source readiness.
The Apache-2.0 `LICENSE` file remains blocked until the project owner
confirms authority to license the code.
