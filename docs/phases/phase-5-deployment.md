# Phase 5 --- Deployment System

## Objective

Deploy immutable executable JAR versions safely.

## Tasks

-   Upload to staging.
-   Validate size and artifact structure.
-   Compute SHA-256 checksum.
-   Store immutable versioned artifact.
-   Activate a deployment.
-   Preserve previous deployment.
-   Roll back safely.
-   Add cleanup policy and audit metadata.

## Security tests

-   Zip-slip/path traversal fixtures where archives are inspected.
-   Oversized upload.
-   Invalid artifact.
-   Unauthorized deployment.
-   Failed activation leaves previous active version intact.

## Acceptance

A user can upload, validate, activate and roll back a JAR without
corrupting the running deployment.
