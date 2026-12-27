# ADR-002: Java for JVM Execution and Servlet Runtime

-   Status: Accepted
-   Decision: Java is responsible for JVM application execution and the
    future Servlet container.
-   Context: Servlet APIs, JVM classloading and Java application
    lifecycle are native to the Java ecosystem.
-   Consequences: Repository contains both Rust and Java build systems.
    Contracts between them must be explicit.
-   Alternatives: JNI embedding in Rust; deferred because it increases
    lifecycle and operational complexity for the MVP.
