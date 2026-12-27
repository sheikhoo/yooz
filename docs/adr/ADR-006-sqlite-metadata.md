# ADR-006: SQLite Metadata via rusqlite

- Status: Accepted
- Decision: YOOZ stores management metadata in SQLite using `rusqlite`
  with the bundled SQLite library. Database calls run on
  `tokio::task::spawn_blocking` so Tokio worker threads are not blocked.
- Context: The Management API needs durable applications, deployments,
  operations, and events. The request-routing path must not query
  SQLite. Windows builds should not depend on a system SQLite install.
- Consequences: Metadata is local to one YOOZ process. Schema changes
  use numbered migrations. Secrets in environment maps are stored for
  process launch but redacted in API responses.
- Alternatives: SQLx was considered. `rusqlite` keeps the Phase 4
  surface smaller and is sufficient for a single-node metadata store.
