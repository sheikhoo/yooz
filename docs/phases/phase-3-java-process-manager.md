# Phase 3 --- Java Process Manager

## Objective

Launch and supervise executable Java JARs.

## Tasks

-   Detect Java executable and version.
-   Configure per-application JVM/application arguments.
-   Launch child process without shell interpolation.
-   Capture output without blocking process pipes.
-   Track PID, exit code and timestamps.
-   Implement graceful and forced stop.
-   Implement configurable health checks.
-   Implement bounded restart policy.
-   Add sample Spring Boot executable JAR.

## Critical safety

Do not concatenate untrusted input into a shell command. Use process
APIs with argument arrays. Redact secrets from logs and API responses.

## Acceptance

YOOZ can launch, monitor, stop and restart a sample executable JAR. A
child process crash does not crash YOOZ.
