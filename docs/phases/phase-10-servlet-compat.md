# Phase 10 --- Servlet Container Compatibility

## Objective

Expand the YOOZ-owned Servlet runtime incrementally without claiming
Jakarta Servlet compatibility.

## Scope

- Filters and `FilterChain`
- Listeners
- Expanded `web.xml` parsing
- Annotation scanning
- Sessions and cookies
- Error pages and welcome files
- Multipart
- Async Servlet `startAsync` / `complete` / `dispatch`
- Limited BASIC security constraints
- Classloader leak tests for the isolated JVM
- Compatibility matrix and TCK status recording

## Out of scope

- Full Servlet 6.1 compatibility
- HTTP/2
- TCK execution
- FORM, DIGEST, and CLIENT-CERT authentication
- Non-blocking `ReadListener` / `WriteListener`
- WebSocket and HTTP upgrade
- Web fragments
- JSP and the full Jakarta EE platform
- Tomcat or Jetty as a production runtime

## Acceptance

Each implemented feature has tests. Undeploy releases runtime workers
and extracted files. Compatibility status is published precisely. TCK
results are recorded as not executed while HTTP/2 and remaining required
behavior are absent.
