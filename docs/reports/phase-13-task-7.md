# Phase 13 Task 7 — Secrets at Rest

Date: 2026-12-27  
Scope: Encrypt application environment values stored in SQLite. This
task does not change WAR routing, health gating, or process isolation.

## 1. What was inspected

- SQLite `applications.env_json` and backup copy of `yooz.db`
- Management API create/get responses and `envKeys` redaction
- TOML `applications.env`, which remains operator-controlled plaintext
- Password hashes and session token hashes, which are already one-way
- Captured application logs and `ApplicationConfig` Debug output
- Key sources: environment variables, optional key file, and `data_dir`

Sensitive fields:

| Location | Field | At rest |
| --- | --- | --- |
| SQLite | `applications.env_json` | AES-256-GCM ciphertext |
| SQLite | `users.password_hash` | Argon2id hash |
| SQLite | `sessions.token_hash` | SHA-256 hash |
| TOML | `applications.env` | Operator file; encrypt after seed |
| Files | TLS private keys | Filesystem permissions |
| API | application `env` | Omitted; `envKeys` only |
| Logs | environment values | Already redacted from captured logs |

## 2. What changed

Application environment maps are sealed with AES-256-GCM. The stored
format is `yooz$v1$<kid>$<nonce>$<ciphertext>`. The current key is a
32-byte value supplied as 64 hex characters from `YOOZ_SECRETS_KEY`,
`YOOZ_SECRETS_KEY_FILE`, or `storage.secrets_key_file`. The key file
must not live inside `storage.data_dir`.

Empty environment maps may remain `{}` when no key is configured.
Non-empty values cannot be written or read without a key. Ciphertext
that cannot be authenticated fails closed. There is no plaintext
fallback.

On open, plaintext rows are encrypted when a key is present. During
rotation, `YOOZ_SECRETS_PREVIOUS_KEY` decrypts old ciphertext and the
current key rewrites it.

Backup copies the SQLite file as ciphertext. The key is not included.

`ApplicationConfig` and create-request Debug output print environment
keys only.

## 3. Files created or modified

- `Cargo.lock`
- `yooz-api/Cargo.toml`
- `yooz-api/src/lib.rs`
- `yooz-api/src/models.rs`
- `yooz-api/src/secrets.rs`
- `yooz-api/src/store.rs`
- `yooz-api/src/backup.rs`
- `yooz-api/tests/secrets.rs`
- `yooz-api/tests/api.rs`
- `yooz-core/src/config.rs`
- `yooz-cli/src/main.rs`
- `yooz.toml`
- `docs/04-management-api.md`
- `docs/06-security.md`
- `docs/07-configuration-and-operations.md`
- `docs/13-operations-runbook.md`
- `docs/INDEX.md`
- `docs/reports/phase-13-task-7.md`

## 4. Architectural decisions

- AES-GCM from the `aes-gcm` crate. No custom crypto.
- One data key, not a per-value envelope, because the current secret
  set is application environment maps.
- OS credential stores are not used in this task. The key is an
  operator-supplied secret outside the database directory.
- Threat model: a stolen `yooz.db` or backup without the key. A
  compromised YOOZ process that already holds the key can decrypt.

## 5. Security implications

- SQLite and backups no longer contain plaintext environment values
  once a key is configured and the database has been opened.
- A missing or wrong key cannot start a deployment that already stores
  secrets.
- API responses still return `envKeys` only.
- TOML remains plaintext until the operator protects the file.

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
- `cargo test --workspace`: 153 passed, 0 failed
- Maven `yooz-runtime`: 16 passed
- Console lint, typecheck, and Vitest: 12 passed
- WAR lifecycle integration tests: 8 passed
- JAR lifecycle integration tests: 7 passed
- Secrets unit tests: 5 passed
- Secrets store tests: 5 passed
- API env redaction and missing-key tests: 2 passed

## 8. Known limitations

- Windows DPAPI and Linux kernel keyrings are not used.
- Losing the key makes stored environment values unreadable.
- TOML `applications.env` stays plaintext.
- Key-file permissions are left to the operator.
- Existing deployments with non-empty plaintext `env_json` now require
  a key before YOOZ will start.

## 9. Acceptance criteria

| Requirement | Result |
| --- | --- |
| Encryption and decryption | Passed |
| Invalid keys rejected | Passed |
| Tampered ciphertext rejected | Passed |
| Missing key fails closed | Passed |
| Key rotation rewrites ciphertext | Passed |
| Redaction from API and Debug | Passed |
| Backup stores ciphertext | Passed |
| No silent plaintext fallback | Passed |
| Task 1 and Task 2 tests still pass | Passed |

## 10. Remaining risks

- Operators who store the key beside a copied `data_dir` undo the
  at-rest protection.
- Process memory still holds decrypted environment values while YOOZ
  is running.

## 11. Recommended next task

Phase 13 Task 8 — Health probe security and reliability review.
