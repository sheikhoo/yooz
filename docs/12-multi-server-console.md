# Multi-server Console

Phase 11 adds a standalone Console workflow for more than one YOOZ
instance.

## Identity

Each YOOZ instance stores a stable `serverId` in SQLite and returns it
from `GET /api/v1/system/info`. The Console also keeps a local registry
id, label, and management URL.

## Connection model

The Console talks only to `/api/v1` on each registered server. It does
not read remote files, SQLite, or process memory.

- Loopback HTTP is allowed for local servers.
- Any non-loopback management URL must use HTTPS.
- Each server requires its own login. Tokens are stored per server.
- Roles are enforced by the target server. A Viewer on one server stays
  read-only even if another registered server grants a higher role.

## Health

The Servers page probes every registered management URL. Unreachable
servers stay listed as `DISCONNECTED`. Servers that need a login stay
listed as `SIGNED_OUT`.

## CORS

Loopback Console origins remain allowed for `next dev`. A separately
hosted Console origin must be listed in `server.console_origins`. Remote
origins must use HTTPS.

## Future Agent

Direct inbound management is the Phase 11 model. ADR-008 records the
outbound Agent design for later scale.
