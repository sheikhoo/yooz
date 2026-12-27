# Phase 13 Task 4 — Archive Extraction Security

Date: 2026-12-27  
Scope: WAR upload and extraction limits, zip-slip, symlink, duplicate,
and cleanup protections. This task does not start process isolation.

## 1. What was inspected

- Java `WarArchives` extraction and existing zip-slip checks
- Management API WAR upload validation
- `storage.max_upload_bytes`
- WAR runtime launch arguments and extract-directory cleanup

## 2. What changed

WAR handling now enforces configurable compressed, uncompressed,
per-entry, and entry-count limits. Extraction streams each entry and
counts actual bytes. ZIP metadata is used only as an early reject.

Rejected archives include path traversal, absolute paths, drive
prefixes, duplicate names, Unix symbolic links, and malformed ZIPs.
Failed extraction deletes the partial destination directory.

## 3. Files created or modified

- `yooz-runtime/src/main/java/local/yooz/runtime/ExtractLimits.java`
- `yooz-runtime/src/main/java/local/yooz/runtime/WarArchives.java`
- `yooz-runtime/src/main/java/local/yooz/runtime/YoozRuntime.java`
- `yooz-runtime/src/test/java/local/yooz/runtime/WarArchivesTest.java`
- `yooz-core/src/config.rs`
- `yooz-core/src/lib.rs`
- `yooz-api/src/artifact.rs`
- `yooz-api/src/routes.rs`
- `yooz-api/src/server.rs`
- `yooz-manager/src/supervisor.rs`
- `yooz-manager/src/war.rs`
- `yooz-cli/src/main.rs`
- `yooz.toml`
- `docs/03-java-runtime-and-war.md`
- `docs/07-configuration-and-operations.md`
- `docs/reports/phase-13-task-4.md`

## 4. Architectural decisions

- Defaults: compressed 64 MiB, uncompressed 256 MiB, entry 64 MiB,
  10,000 entries.
- Invalid or zero limits fail configuration validation.
- The Java runtime receives the same limits as CLI arguments.
- Upload validation streams uncompressed bytes instead of trusting
  declared sizes alone.
- Central-directory Unix mode is inspected for symlink entries because
  the Windows JDK zip filesystem does not create or always report them.

## 5. Security implications

- Zip bombs are bounded before extraction fills the disk.
- Traversal and absolute paths cannot write outside the extract root.
- Duplicate entries cannot silently overwrite earlier files.
- Symbolic-link entries are rejected.
- Partial extracts are removed after failure.

## 6. Commands executed

``` text
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
mvn -f yooz-runtime/pom.xml test
mvn -f yooz-runtime/pom.xml -DskipTests package
npm run lint
npm run typecheck
npm test
```

## 7. Actual test results

- `cargo fmt --check`: passed
- `cargo clippy --workspace --all-targets --all-features -- -D warnings`: passed
- `cargo test --workspace`: 125 passed, 0 failed
- Maven `yooz-runtime`: 16 passed
- Console lint, typecheck, and Vitest: 12 passed
- WAR lifecycle integration tests: 8 passed
- JAR lifecycle integration tests: 7 passed

## 8. Known limitations

- JAR uploads are not extracted by YOOZ; JAR validation still checks
  zip-slip names but does not apply WAR uncompressed caps.
- Nested ZIP bombs inside an otherwise valid entry are bounded by the
  entry and total uncompressed limits of the outer WAR.
- Central-directory parsing for Unix symlink mode reads only the EOCD
  tail and central directory, not the whole archive.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Normal WAR extraction | Passed |
| Oversized compressed archive rejected | Passed |
| Excessive uncompressed size rejected from streamed bytes | Passed |
| Excessive entry count rejected | Passed |
| Path traversal rejected | Passed |
| Absolute and drive paths rejected | Passed |
| Duplicate entries rejected | Passed |
| Corrupted ZIP rejected and partial extract cleaned | Passed |
| Invalid configuration rejected | Passed |

## 10. Remaining risks

- A WAR started from a local path still depends on runtime extraction
  limits even if it never passed through upload validation.
- Task 5 isolation is still open.

## 11. Recommended next task

Phase 13 Task 5 — Application process isolation.
