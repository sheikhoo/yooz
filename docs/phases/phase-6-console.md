# Phase 6 --- YOOZ Console

## Objective

Deliver a usable dark Modern Enterprise management UI.

## Tasks

-   Create Next.js TypeScript app.
-   Confirm static export support for chosen features.
-   Implement dark tokens, Inter and Vazirmatn.
-   Implement sidebar/topbar shell.
-   Implement typed API client.
-   Implement Overview, Applications and Deployments pages.
-   Implement operation progress UI.
-   Implement loading, empty, error, stale and disconnected states.
-   Add responsive and accessibility checks.

## Required design tokens

Background `#0B1220`, sidebar `#0F1928`, surface `#111D2D`, border
`#243449`, primary `#38BDF8`, success `#34D399`, warning `#FBBF24`,
danger `#F87171`, text `#E5EDF6`, muted `#94A3B8`.

## Acceptance

Console uses the Management API only, static export builds, and it does
not display fabricated live metrics in production mode.
