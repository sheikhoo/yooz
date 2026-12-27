# Phase 9 --- Servlet Container MVP

## Objective

Run a deliberately limited Servlet application without Tomcat or Jetty.

## Scope

Implement only the subset explicitly defined by Phase 8: - Container
bootstrap - WAR validation and safe extraction - ServletContext subset -
Servlet registration and lifecycle - Basic request/response - Basic URL
mapping - Minimal web.xml support if selected in the compatibility plan

## Out of scope unless explicitly approved

-   Full Servlet 6.1 compatibility
-   Full async support
-   Complete security constraints
-   WebSocket
-   Full Jakarta EE platform

## Acceptance

A sample WAR runs, unsupported features fail clearly, tests prove
lifecycle and cleanup, and no Tomcat/Jetty runtime dependency is
present.
