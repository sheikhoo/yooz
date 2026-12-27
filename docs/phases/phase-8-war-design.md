# Phase 8 --- WAR and Servlet Container Design

## Objective

Complete research and architecture before implementing a Servlet
container.

## Tasks

-   Verify current Jakarta Servlet specification and official TCK.
-   Decide Java baseline and Servlet target.
-   Define support matrix.
-   Design WAR deployment lifecycle.
-   Design classloader isolation.
-   Decide shared JVM vs isolated JVM vs hybrid through ADR.
-   Design Rust-to-Java request bridge.
-   Define request threading and async semantics.
-   Define cleanup and classloader leak tests.
-   Create representative test WARs.

## Stop condition

Do not proceed to implementation until the process model, compatibility
scope, bridge design, and test strategy are reviewed and approved.
