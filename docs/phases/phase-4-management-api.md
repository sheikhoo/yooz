# Phase 4 --- Management API and Persistence

## Objective

Expose application lifecycle through `/api/v1`.

## Tasks

-   Add SQLite migrations.
-   Define application, deployment, operation and event models.
-   Add system health/info endpoints.
-   Add application CRUD and lifecycle endpoints.
-   Implement asynchronous operations.
-   Implement pagination.
-   Implement consistent error envelope.
-   Implement SSE events.
-   Maintain OpenAPI and contract tests.

## Acceptance

API operations work end-to-end, long operations return 202, operation
status is queryable, and management listener is loopback-only by
default.
