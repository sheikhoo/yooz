# Phase 13 Task 5 — Application Process Isolation

Date: 2026-12-27  
Scope: configurable child JVM isolation. This task does not start
Management TLS hardening.

## 1. What was inspected

- `spawn_jar` and `spawn_war` process launch
- Supervisor start, WAR replacement, and crash restart paths
- Workspace `unsafe_code = forbid`
- ADR-003 and the Phase 3 Job Object / cgroup limitation notes
- Application metrics reporting of JVM memory separately from Core RSS

## 2. What changed

`[isolation]` is now a validated configuration table. Default
`mode = "off"` keeps the previous same-account launch. `mode = "required"`
fails closed if a requested operating-system control cannot be applied.

Windows `required` assigns a Job Object with kill-on-close. Optional
`memory_bytes` sets committed job and process memory limits for the
whole JVM process, not only `-Xmx`. Optional `cpu_percent` sets a job
CPU hard cap. The Job Object handle stays with the child process.

Linux `required` can switch to `isolation.user` / `isolation.group`,
disable core dumps, restrict writable directories, and attach a cgroup
v2 directory. CPU and memory limits require that cgroup.

Application metrics report `isolationMode`, `isolationApplied`, and
`isolationSummary`. `isolationApplied` is true only when the OS applied
a process or identity control.

## 3. Files created or modified

- `Cargo.toml`
- `Cargo.lock`
- `yooz-isolate/Cargo.toml`
- `yooz-isolate/src/lib.rs`
- `yooz-core/src/config.rs`
- `yooz-core/src/lib.rs`
- `yooz-manager/Cargo.toml`
- `yooz-manager/src/lib.rs`
- `yooz-manager/src/process.rs`
- `yooz-manager/src/war.rs`
- `yooz-manager/src/supervisor.rs`
- `yooz-manager/tests/lifecycle.rs`
- `yooz-api/src/server.rs`
- `yooz-api/src/routes.rs`
- `yooz-api/openapi/openapi.json`
- `yooz-cli/src/main.rs`
- `yooz.toml`
- `docs/03-java-runtime-and-war.md`
- `docs/04-management-api.md`
- `docs/06-security.md`
- `docs/07-configuration-and-operations.md`
- `docs/release-notes.md`
- `docs/INDEX.md`
- `docs/reports/phase-13-task-5.md`

## 4. Architectural decisions

- Job Object and `pre_exec` FFI live in `yooz-isolate` so workspace
  crates keep `unsafe_code = forbid`.
- Isolation defaults to off for compatibility. Controls set while
  `mode = "off"` are rejected instead of ignored.
- Memory limits cover committed process memory. A configured `-Xmx`
  that is greater than or equal to `memory_bytes` fails start.
- Linux memory limits use cgroup `memory.max`. `RLIMIT_AS` is not used
  because a JVM reserves large virtual address space.
- Windows does not implement dedicated service accounts in this task.

## 5. Security implications

- Required isolation reduces blast radius for crash cleanup, committed
  memory, and CPU on Windows, and identity/cgroup controls on Linux.
- Required mode clears inherited environment variables except a small
  OS allow-list, then applies the application environment.
- Windows children still share the YOOZ account, so they can read files
  that account can read. This is documented and is not reported as
  dedicated-user isolation.
- Status never claims isolation is applied unless the OS applied it.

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
- `cargo test --workspace`: 134 passed, 0 failed
- Maven `yooz-runtime`: 16 passed
- Console lint, typecheck, and Vitest: 12 passed
- WAR lifecycle integration tests: 8 passed
- JAR lifecycle integration tests: 7 passed
- Windows Job Object memory-limit test: passed
- Required isolation JAR start on this Windows host: passed

## 8. Known limitations

- Default mode remains `off`. Isolation is applied only when configured.
- Windows does not launch children under a separate account or apply
  filesystem ACLs.
- Linux user, `chown`, and cgroup tests need privileges and a writable
  cgroup. This Windows host did not run those tests. The manager test
  skips Linux required isolation unless `YOOZ_TEST_CGROUP` is set.
- `memory_bytes` must leave room for metaspace, threads, and native
  memory above `-Xmx`.
- Isolation is a server-wide policy, not a per-application override.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Isolation is configurable | Passed |
| Requested isolation is applied or start fails | Passed on Windows |
| Isolation is not reported as enabled when off | Passed |
| Memory limit covers total JVM process memory | Passed; `-Xmx` must be smaller than `memory_bytes` |
| Platform limitations documented | Passed |
| Existing WAR and JAR lifecycle tests still pass | Passed |
| Privileged Linux tests documented | Documented; not executed on this host |

## 10. Remaining risks

- Operators who leave `mode = "off"` still run children as the YOOZ
  account.
- A Windows child can still read YOOZ data files readable by that
  account.
- Linux deployments must provision the application user, directory
  ownership, and cgroup before enabling `required`.

## 11. Recommended next task

Phase 13 Task 6 — Management TLS hardening.
