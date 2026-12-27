# ADR-003: Executable JARs Run as Child JVM Processes

-   Status: Accepted for MVP
-   Decision: Each executable JAR runs as a child JVM process.
-   Context: Process isolation improves crash containment and allows
    per-application JVM options.
-   Consequences: Memory overhead is higher than a shared JVM. YOOZ must
    supervise processes and collect metrics separately.
-   Important limitation: Spring Boot's embedded web server remains
    inside the JAR process.
