# ADR-001: Rust for the Network and Management Core

-   Status: Accepted
-   Decision: Rust is used for networking, routing, proxying, TLS
    integration, process supervision, CLI and Management API.
-   Context: YOOZ needs a resource-conscious network core with strong
    memory safety and async I/O.
-   Consequences: Team must establish Rust coding standards, CI,
    dependency review and profiling practices.
-   Alternatives: Java-only server; rejected as it does not match the
    product's chosen Rust-core direction.
