# Phase 12 --- Release Candidate

## Objective

Prepare a defensible YOOZ release with operational evidence.

## Scope

- Security review and threat-model update
- Dependency and license audit
- Packaging, installation, upgrade, and rollback testing
- Backup and restore
- Operational runbooks
- Performance baseline publication
- Compatibility matrix publication
- Release notes and known limitations

## Out of scope

- Choosing a project license
- Signed installers
- Jakarta Servlet compatibility claims
- Implementing the outbound Agent
- HTTP/2 and Servlet TCK execution

## Acceptance

Local CI-equivalent checks pass. Packaging is reproducible. No unresolved
critical or high advisory remains in the audited dependency set.
Installation, upgrade, rollback, backup, and restore are tested.
Advertised capabilities have recorded evidence.
