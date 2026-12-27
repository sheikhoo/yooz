# YOOZ Console UI Specification

## 1. Product direction

-   Modern Enterprise
-   Dark theme as default
-   Responsive desktop-first layout
-   English-first labels with future Persian localization support
-   Accessible contrast and keyboard navigation
-   Avoid decorative dashboards that hide operational information

## 2. Visual tokens

  Token        Value
  ------------ ---------
  Background   #070B14
  Sidebar      #0A101B
  Surface      #0E1624
  Border       #1C2A3D
  Primary      #22D3EE
  Success      #34D399
  Warning      #FBBF24
  Danger       #F87171
  Text         #E8EEF6
  Muted        #8FA0B5

Brand assets live in `yooz-console/public/brand/`. The Console uses the
lockup, mini logo, app icon, favicon, and poster. The product tagline is
`Built for Speed.`

Typography: Inter for English, Vazirmatn for Persian. Icons: Lucide.
Charts: ECharts.

## 3. Recommended frontend stack

-   Next.js with TypeScript
-   MUI and Tailwind CSS (define clear ownership; do not duplicate
    styling systems)
-   TanStack Query for server state
-   Zustand for small client-only state
-   React Hook Form and Zod
-   ECharts
-   Lucide icons

For Embedded mode, build static assets with Next.js static export and
serve them from Rust. Confirm that chosen Next.js features are
compatible with static export; do not require a Node.js server at
runtime.

## 4. Navigation

-   Overview
-   Servers
-   Applications
-   Deployments
-   Monitoring
-   Logs
-   Audit Logs
-   Configuration
-   Monitoring
    -   Performance
    -   JVM
    -   Network
-   Logs
-   Security
    -   Authentication
    -   Users & Roles
    -   API Tokens
-   Alerts
-   Audit Logs
-   Configuration
-   System Settings

## 5. Overview dashboard

Cards: - Server Health - CPU - Memory - Active Applications -
Requests/sec - P95 Latency - Error Rate - Active Connections

Charts: - Request throughput - Latency percentiles - CPU/memory
history - HTTP status distribution

Recent events table. Time ranges: 5m, 15m, 1h, 6h, 24h.

## 6. Applications

Table columns: - Name - Type - Version - Status - Java version - CPU -
Memory - Uptime - Context path/backend

Actions: - Start - Stop - Restart - Deploy - Undeploy - Logs - Metrics

Details tabs: - Overview - Configuration - Logs - Metrics - JVM -
Deployment History

Destructive actions require confirmation and clear consequences.

## 7. Deployments

Wizard: 1. Select/upload artifact 2. Validate file and artifact type 3.
Select Java runtime 4. Configure JVM/application args 5. Configure
environment variables (secret-aware) 6. Configure context path or
backend port 7. Configure health check 8. Review 9. Deploy 10. Show
operation progress and result

Never display secret values after save.

## 8. Monitoring

JVM: - Heap used/committed/max - Metaspace - Direct memory - Thread
count - GC count and pause - Class loading - Uptime

Performance: - RPS - P50/P95/P99 - Active connections - HTTP status -
Slow requests - Error rate

Always distinguish Core process metrics from JVM/application process
metrics.

## 9. Logs

-   Live streaming
-   Search
-   Level filter
-   Application filter
-   Time range
-   Stack trace expansion
-   Download
-   Pause/resume stream

Bound client-side rendering and use pagination/virtualization for large
log volumes.

## 10. Embedded and Standalone

Embedded mode uses the local server API and static assets. Standalone
mode supports server registration, selection, and multi-server
navigation. Each server has its own login and role. The Console must
not assume a server is always reachable; show connection state,
disconnected servers, and stale-data indicators.

## 11. UI quality

-   Loading, empty, error, and stale states for every data view.
-   Keyboard accessible controls.
-   Responsive layout.
-   Confirmation for destructive actions.
-   Toasts for operation results, not as the only source of status.
-   Avoid fake metrics and hard-coded production-looking sample data.
-   Use mock data only in explicitly labeled development/demo mode.
