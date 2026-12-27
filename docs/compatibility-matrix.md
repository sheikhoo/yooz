# YOOZ compatibility matrix

Status date: 2026-12-27

This matrix lists advertised capabilities and the evidence recorded for
them. It is not a Jakarta Servlet compatibility claim.

| Capability | Status | Evidence |
| --- | --- | --- |
| Java 21 executable JAR supervision | Implemented | manager lifecycle tests, sample Spring Boot start |
| HTTP ingress, routing, reverse proxy | Implemented | core HTTP, proxy, and TLS tests |
| Management API `/api/v1` | Implemented | API contract tests |
| Authentication, RBAC, CSRF, login rate limit | Implemented | unauthenticated rejection, viewer 403, CSRF, and 429 HTTP tests |
| Management TLS | Implemented | management TLS tests; loopback HTTP remains allowed |
| Encrypted application environment values | Implemented | secrets tests; missing key fails closed |
| Optional process isolation | Partial | Windows Job Objects; Linux uid/cgroup when requested; default off |
| Embedded Console | Implemented | Console tests and static export build |
| Multi-server Console | Implemented | Phase 11 Console and CORS tests |
| WAR subset on YOOZ runtime | Limited | `docs/war-compatibility-matrix.md` |
| Jakarta Servlet compatibility | Not claimed | TCK not executed |
| HTTP/2 | Not implemented | WAR matrix |
| Linux packaging archive | Scripts present | not executed in this Windows session |
| Windows packaging archive | Implemented | `docs/reports/phase-12-release-ops.md` |
| Backup and restore | Implemented | `yooz-cli/tests/backup.rs` and release-ops probe |

See also `docs/war-compatibility-matrix.md`.
