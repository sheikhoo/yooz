# Phase 12 advertised capability evidence

Date: 2026-12-24

| Advertised capability | Evidence observed in this phase |
| --- | --- |
| Local CI-equivalent Rust checks | `cargo fmt --check`, clippy `-D warnings`, `cargo test --workspace` rerun, `cargo check --workspace` |
| Console checks | lint, typecheck, 11 tests, production static build |
| Java runtime checks | Maven fixture builds and `yooz-runtime` tests |
| Windows packaging | `scripts/package.ps1` wrote `dist/yooz-windows.zip` SHA-256 `6592280d4a7bb67ba23a3e664525a3bb79d846746fc00d620f8d4f87b45ac7f9` |
| Install, upgrade, rollback | `scripts/release-ops.ps1` |
| Backup and restore | CLI tests and `scripts/release-ops.ps1` |
| Management authentication | unauthenticated `/api/v1/system/info` rejected during release-ops |
| `/health` baseline | `docs/reports/phase-12-performance-baseline.md` |
| WAR subset | existing manager and CLI WAR tests still passed |
| Compatibility limits | `docs/compatibility-matrix.md` and `docs/war-compatibility-matrix.md` |

GitHub Actions were not observed in this workspace because the tree is
not a Git checkout here. The workflow file now also packages on both
operating systems.
