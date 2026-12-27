# YOOZ Console

Dark Modern Enterprise management UI for YOOZ. The Console is a Management API
client only. It does not read server files, SQLite, or process memory.

## Requirements

- Node.js 20 or later
- A running YOOZ management listener on loopback (`127.0.0.1:9090` by default)

The Console requires a local account. The first administrator is created
from the bootstrap form when no users exist.

Standalone mode can register additional management URLs on the Servers
page. Remote URLs must use HTTPS. Each server needs its own login.
Disconnected servers remain listed.

Applications can be registered as `EXECUTABLE_JAR` or `WAR` when the
artifact already exists on the YOOZ server. Deployments accepts `.jar`
and `.war`. Monitoring, Logs, Audit, and Configuration read the
Management API only. WAR support remains a documented subset.

## Development

```text
npm install
npm run dev
```

`next dev` defaults `NEXT_PUBLIC_API_BASE` to `http://127.0.0.1:9090/api/v1`.
The management API allows loopback browser origins so the Console can call it
during local development.

## Checks

```text
npm run lint
npm run typecheck
npm test
npm run build
```

`npm run build` writes a static export to `out/`. Embedded mode serves those
files from the YOOZ management listener. Node.js is not required at runtime.

Brand files are in `public/brand/`. Recrop them from the identity board with
`node scripts/prepare-brand.mjs` after the source images are present.

## Metrics

Core CPU/RSS and JVM RSS come from the Management API. Missing samples
still render as `Unavailable` instead of inventing live numbers.
