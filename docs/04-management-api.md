# Management API Specification

## 1. API conventions

-   Base path: `/api/v1`
-   JSON request/response
-   UTC ISO-8601 timestamps
-   Stable resource IDs
-   Pagination for collection endpoints
-   Consistent validation errors
-   OpenAPI document generated/maintained with implementation
-   Authentication and authorization on every non-public endpoint
-   Management TLS is terminated on the management listener only.
    Session cookies add `Secure` when that TLS is configured.

## 2. Error envelope

``` json
{
  "error": {
    "code": "VALIDATION_ERROR",
    "message": "The supplied configuration is invalid.",
    "requestId": "req-123",
    "details": [
      {"field": "contextPath", "reason": "must start with /"}
    ]
  }
}
```

Never include stack traces or secrets in production error responses.

## 3. Resources

### System

-   `GET /system/info`
-   `GET /system/health`
-   `GET /system/metrics/summary`
-   `GET /system/configuration` (redacted; never return secrets)

### Applications

-   `GET /applications`
-   `POST /applications`
-   `GET /applications/{applicationId}`
-   `POST /applications/{applicationId}/start`
-   `POST /applications/{applicationId}/stop`
-   `POST /applications/{applicationId}/restart`
-   `DELETE /applications/{applicationId}`
-   `GET /applications/{applicationId}/logs`
-   `GET /applications/{applicationId}/metrics` reports JVM CPU/RSS,
    uptime, restart count, application health, backend health, and the
    isolation mode actually applied by the operating system.
-   `GET /applications/{applicationId}/jvm` reports the detected Java
    runtime. Heap and thread counts are included when `jcmd` can
    attach; otherwise those fields are `null`. GC totals and JFR stay
    unavailable.

### Deployments

-   `POST /deployments`
-   `GET /deployments`
-   `GET /deployments/{deploymentId}`
-   `POST /deployments/{deploymentId}/activate`
-   `POST /deployments/{deploymentId}/rollback`

### Operations

-   `GET /operations/{operationId}`
-   `GET /operations`
-   `POST` action endpoints return `202 Accepted` when asynchronous.

### Events

-   `GET /events/stream` using Server-Sent Events.

## 4. Async operation contract

Accepted response:

``` json
{
  "operationId": "op-01J...",
  "status": "ACCEPTED",
  "resource": "/api/v1/operations/op-01J..."
}
```

Operation statuses: - ACCEPTED - RUNNING - SUCCEEDED - FAILED -
CANCELLED

Operations need creation time, start time, completion time, progress
(optional), result summary, and safe error details.

## 5. Application model

Fields: - id - name - artifactType: EXECUTABLE_JAR \| WAR - version -
status - javaVersion - contextPath (WAR) - backendAddress (JAR) -
deploymentId - createdAt - updatedAt

Statuses: - REGISTERED - VALIDATING - DEPLOYING - STARTING - RUNNING -
STOPPING - STOPPED - FAILED - UNHEALTHY - UNKNOWN

## 6. Pagination

Use `page`, `size`, and deterministic sort fields initially. Set a
maximum page size. Return `items`, `page`, `size`, `totalItems`, and
`totalPages`.

## 7. Idempotency and concurrency

-   Start/stop/restart operations must define behavior when repeated.
-   Deployment activation and rollback must prevent conflicting
    concurrent changes.
-   Use optimistic versioning or operation locks where necessary.
-   Consider idempotency keys for artifact uploads and deployment
    creation.

## 8. Security

-   Bind management listener to loopback by default.
-   Enforce role permissions.
-   Apply CSRF protection when cookie-based browser sessions are used.
-   CORS must be restrictive.
-   Rate-limit authentication and sensitive operations.
-   Audit privileged actions.
-   Redact configuration secrets.

## 9. Event schema

Each event includes: - eventId - type - timestamp - serverId - optional
applicationId - data object with documented schema

Events are informational. The API must remain correct if a client
disconnects and misses events; clients can query resource state to
reconcile.

## 10. Phase 4 implementation notes

-   The OpenAPI document is served at `GET /api/v1/openapi.json` and
    stored in `yooz-api/openapi/openapi.json`.
-   Collection endpoints accept `page` and `size`. `size` is limited to
    100.
-   `POST /applications` registers an existing local `EXECUTABLE_JAR`.
    Environment values are encrypted at rest and omitted from responses;
    only `envKeys` are returned. Creating an application with a
    non-empty `env` requires a configured secrets key. When
    `backendAddress` is set, a
    successful start publishes a public route after the backend accepts
    connections. Stop and delete remove that route.
-   `POST .../start`, `.../stop`, and `.../restart` return `202` and an
    operation resource. Repeated start of a running application and
    repeated stop of a stopped application succeed immediately.
-   Incomplete `ACCEPTED` or `RUNNING` operations become `FAILED` with
    `SERVER_RESTARTED` after process restart.
-   CPU and RSS were `null` in Phase 4 and are sampled in Phase 7.
    Request latency and error rate are `null` until at least one
    request is recorded. Missing process samples stay `null`.
-   The management listener defaults to `127.0.0.1:9090`.

## 11. Phase 5 implementation notes

-   `POST /deployments` accepts multipart fields `applicationId`,
    optional `version`, and `file`.
-   Uploads are written to `storage.staging_dir`, validated, then copied
    to an immutable path under `storage.artifacts_dir`.
-   Validation checks `.jar` names, size, ZIP structure,
    `META-INF/MANIFEST.MF`, and zip-slip entries. SHA-256 is recorded.
-   `POST /deployments/{id}/activate` and `.../rollback` return `202`.
-   Activation never overwrites the running artifact in place. If the
    new process fails to start, the previous deployment is restored.
-   Rollback of the active deployment restores the previous deployment.
-   Inactive artifacts beyond `storage.max_retained_deployments` are
    removed. The active artifact is kept.
-   Phase 5 still rejects traversal names, oversized uploads, and invalid
    archives. Role-based authorization is enforced in Phase 7.

## 12. Phase 6 implementation notes

-   The Console is a Management API client only.
-   Embedded mode serves the static export from `server.console_dir` on
    the loopback management listener.
-   `/api/v1/system/info` reported `"phase": 6` during Console foundation.

## 13. Phase 7 implementation notes

-   `/api/v1` requires a bearer token except `/auth/login`,
    `/auth/bootstrap`, and `/auth/status`. Console static files stay
    public.
-   There is no default password. The first `SUPER_ADMIN` is created by
    bootstrap or `yooz user create`.
-   Roles are enforced server-side: Viewer read-only, Operator lifecycle,
    Developer deploy, Administrator audit and administration.
-   `/api/v1/system/info` reports `"phase": 7`.
-   Core RSS and JVM RSS are separate fields. Request rate, latency,
    error rate, and bounded history are available.
-   Application logs accept `q`, `level`, and `limit`. `/logs/stream`
    emits SSE snapshots.
-   Remote management binds require management TLS. Loopback may stay
    HTTP.
-   Privileged actions write bounded audit events. Login attempts are
    rate limited.

## 14. Phase 9 implementation notes

-   Applications may use `artifactType` `EXECUTABLE_JAR` or `WAR`.
-   Application resources include `contextPath`.
-   WAR uploads must be `.war` archives containing `WEB-INF` and must
    not contain zip-slip entries.
-   `/api/v1/system/info` reports `"phase": 9`.
-   Starting a WAR publishes an authenticated loopback runtime route.
    Stopping it removes that route.
-   This is a limited Servlet subset, not Jakarta Servlet compatibility.

## 17. Phase 13 Task 1 WAR lifecycle notes

-   Activating or rolling back a running WAR starts the candidate
    runtime first, waits for readiness and `/__yooz/health`, publishes
    the new loopback address and runtime token, verifies the public
    route, then drains the previous JVM.
-   Failed WAR activation restores the previous deployment and leaves
    the previous public route serving.
-   Deleting a WAR application removes the public route, stops the
    runtime, and deletes stored deployment artifacts for that
    application.
-   Supervisor auto-restart republishes the new loopback address and
    token after the replacement runtime is healthy. Repeated failures
    that exhaust the restart policy remove the public route.
-   Two WAR applications cannot share the same context path.

## 15. Phase 11 implementation notes

-   Each instance persists a `serverId` and returns it from
    `/api/v1/system/info`.
-   Loopback Console origins remain CORS-allowed. Additional origins
    must be listed in `server.console_origins`.
-   Remote Console origins must use HTTPS. Wildcard CORS is rejected.
-   Management endpoints stay authenticated.

## 16. Phase 12 implementation notes

-   `/api/v1/system/info` reports `"phase": 12`.
-   Backup and restore are CLI operations, not Management API
    endpoints.
-   Stop YOOZ before `yooz backup` or `yooz restore`.

## 18. Phase 13 implementation notes

-   An API-created JAR is published to the public router only after the
    process is `RUNNING` and `backendAddress` accepts TCP connections.
    Failed start publishes nothing. Stop and delete remove the route.
-   Application `env` values are redacted in API responses. Non-empty
    values require a secrets key.
-   Application health hosts default to loopback. Metadata, link-local,
    and public targets are rejected.
-   Metrics distinguish unavailable values from zero. Heap and thread
    counts are present only when `jcmd` can attach.
-   `/api/v1/system/info` still reports `"phase": 12`. That field was
    not changed in Phase 13.
