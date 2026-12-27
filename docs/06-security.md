# YOOZ Security Specification

## 1. Security principles

-   Secure by default.
-   Least privilege.
-   Explicit trust boundaries.
-   No secrets in logs or source control.
-   Management plane isolated from application traffic.
-   Uploaded artifacts are untrusted.
-   Fail closed for authentication and authorization.

## 2. Management listener

Default bind: `127.0.0.1` / `::1` where supported. Remote access must be
explicitly configured and protected by TLS and authentication.

Do not expose an unauthenticated management API on `0.0.0.0`.
The management listener is separate from application routing. TLS
handshakes, connection counts, header reads, and request duration are
bounded. Session cookies include `Secure` when management TLS is on.

## 3. Authentication

Initial implementation: - Local user accounts. - Modern password hashing
using a maintained password-hashing algorithm/library. - Login rate
limiting. - Session expiration and secure cookie flags. - Password reset
policy documented. - No default shared admin password.

Future: - OIDC - MFA - Enterprise SSO - API tokens with scopes and
expiry

## 4. Authorization

Roles: - SUPER_ADMIN - ADMINISTRATOR - DEVELOPER - OPERATOR - VIEWER

Authorization must be enforced server-side for every operation. Hiding
UI buttons is not authorization.

## 5. Artifact security

-   Enforce upload size limits.
-   Validate extension and file structure; do not trust filename alone.
-   Prevent zip-slip/path traversal during extraction.
-   Reject absolute paths and traversal entries.
-   Use staging directories and atomic activation.
-   Store artifacts with restrictive permissions.
-   Do not execute uploaded files as the management service account
    where avoidable.
-   Record artifact checksum and deployment metadata.

## 6. Process security

-   Run child applications as restricted OS identities where supported.
-   Do not run applications as root/Administrator by default.
-   Restrict working directories and filesystem access.
-   Redact environment values.
-   Encrypt application environment values at rest with AES-256-GCM.
    The key comes from `YOOZ_SECRETS_KEY` or a key file outside
    `storage.data_dir`. Missing or invalid keys fail closed. YOOZ never
    falls back to plaintext.
-   Document that OS-level isolation is stronger on some platforms than
    others.
-   `[isolation] mode = "required"` applies the strongest practical
    control available on the host and fails closed if that control
    cannot be applied. Windows uses Job Objects for lifetime, committed
    memory, and CPU. Linux can use a dedicated user, core-dump limits,
    and cgroup v2. The platforms are not equivalent: Windows does not
    yet launch children under a separate account, so filesystem access
    follows the YOOZ account.
-   Never treat isolation as enabled unless the supervisor reports that
    the operating system applied it.

## 7. Network security

-   TLS 1.2+ baseline.
-   Validate certificates.
-   Restrict CORS.
-   CSRF protection for cookie-authenticated browser sessions.
-   Request/header/body limits.
-   Timeouts.
-   Rate limits for sensitive endpoints.
-   Safe forwarded-header handling; trust only configured proxies.
-   Application health probes cannot target arbitrary hosts. Loopback
    is the default. Metadata and link-local addresses are blocked.
    WAR runtime tokens are not written to Debug output.
-   Remote Console management URLs must use HTTPS.
-   CORS stays loopback-open unless `server.console_origins` lists an
    explicit origin. Wildcard origins are rejected.
-   Each YOOZ instance keeps independent accounts, roles, and sessions.

## 8. Audit

Audit: - Login success/failure - User/role changes - Configuration
changes - Deployment, activation, rollback, undeploy -
Start/stop/restart - Security setting changes - API token lifecycle

Audit entries should include actor, action, target, timestamp, request
ID, result, and safe metadata. Never include secret values.

## 9. Threat modeling

For each release, review: - Remote unauthenticated access - Privilege
escalation - Command injection - Path traversal - Zip-slip - SSRF via
backend configuration - Request smuggling/proxy parsing
inconsistencies - Denial of service via unbounded resources - Secret
leakage - Secrets-at-rest key loss or backup without the key -
Session fixation/CSRF - Dependency vulnerabilities

Phase 12 records an earlier review in
`docs/reports/phase-12-security-review.md`. Phase 13 task reports record
later archive, isolation, TLS, secrets, and probe-destination work. The
Phase 13 final audit is written in Task 14. Dependency licenses are in
`docs/third-party-licenses.md`. The YOOZ project license is still
deferred.
