# ADR-005: Embedded and Standalone Console

-   Status: Accepted
-   Decision: Support both embedded static Console assets and standalone
    Console deployment.
-   Context: Local installation and multi-server management have
    different operational needs.
-   Consequences: Console must communicate only through a versioned API.
    Embedded build must not require Node.js at runtime. Phase 11
    standalone mode registers additional servers and connects to each
    Management API directly.
