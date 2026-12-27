# WAR / Jakarta Servlet 6.1 assessment

Date: 2026-12-27  
Runtime inspected: `yooz-runtime`  
This document is a gap analysis. It is not evidence of Jakarta Servlet
6.1 compatibility, TCK compliance, or Tomcat replacement.

Sources:

- Jakarta Servlet 6.1 intended behavior as previously recorded in
  `docs/11-war-container-design.md`
- Implementation in `yooz-runtime/src/main/java/local/yooz/runtime`
- Fixture tests in `yooz-runtime/src/test/java`
- Public WAR path tests in the Rust lifecycle suite

Servlet TCK 6.1.1 was not executed.

## Classification key

- Implemented and tested
- Partially implemented
- Not implemented
- Not applicable
- Requires external dependency

## Capability matrix

| Capability | Classification | Evidence | Gap |
| --- | --- | --- | --- |
| Servlet lifecycle | Partially implemented | `WarContainer` calls `init`/`destroy`; load-on-startup and lazy start exist; `minimal-hello` and shutdown tests pass | No dedicated lifecycle-order or unavailable-servlet tests |
| ServletContext | Partially implemented | Context path, classloader, init parameters, attributes, resource streams, and real paths exist | `getResourcePaths` returns empty; `getNamedDispatcher` returns null; dynamic registration throws; version methods report 6.1 despite an incomplete container |
| ServletConfig | Partially implemented | `SimpleServletConfig` supplies name, context, and init parameters | No dedicated config tests |
| Filters | Implemented and tested | `/filter` returns `filter-yes` in `phase10FeaturesWork` | Annotation filters always map `REQUEST`; no ERROR/FORWARD/INCLUDE/ASYNC annotation dispatcher test |
| Listeners | Partially implemented | Context, request, and session listeners; `/listener` returns `phase10-listener` | Attribute, binding, and activation listeners are not fired; programmatic `addListener` throws |
| Request and response APIs | Partially implemented | Method, headers, parameters, body, status, cookies, redirect, and error helpers work on the fixture apps | Bodies are fully buffered to 16 MiB; `getDateHeader` always returns `-1`; locales ignore `Accept-Language`; wrapping APIs are absent; `HttpServletMapping` and `ServletConnection` are null; upgrade throws |
| Sessions | Implemented and tested | Cookie `JSESSIONID`, counter `session-1` then `session-2`, bounded 10000 sessions | `setMaxInactiveInterval` is a no-op; URL rewriting is absent; clustering is rejected via `distributable` |
| Cookies | Partially implemented | Request cookie parse and session cookie issuance are tested | `Set-Cookie` omits `SameSite` and `Domain`; session cookie config `Secure` always returns false |
| Async processing | Partially implemented | `/async` returns `async-ok` through `startAsync`/`complete` | No `ReadListener`/`WriteListener`; `setReadListener` throws; dispatch timeout path is not fixture-tested |
| Request dispatching | Partially implemented | `forward`/`include` exist; 404 and exception error pages dispatch | No fixture test for forward/include; named dispatcher returns null; include does not protect committed responses |
| Multipart handling | Implemented and tested | `/upload` returns `upload-hello-part` when `multipart-config` is present | Parser is in-memory; missing multipart config fails; threshold spooling is unused |
| Error pages | Implemented and tested | 404 page `phase10-missing` and exception dispatch `caught-boom` | Nested error-page failure handling is minimal |
| Web fragments | Not implemented | `WebXml` never reads `META-INF/web-fragment.xml` | Required for many library WARs |
| Annotation scanning | Partially implemented | `@WebServlet` hello and annotated suite mapping work | Scans only type-level `RuntimeVisibleAnnotations`; skips inner classes; ignores `@WebServlet` init params; no `ServletContainerInitializer` / `HandlesTypes` |
| JSP | Requires external dependency | `jsp-config` and `addJspFile` are rejected | JSP engine is out of the current WAR subset |
| FORM authentication | Not implemented | Non-BASIC `login-config` is rejected at parse time | `j_security_check` and login pages are absent |
| DIGEST authentication | Not implemented | Same parse rejection | No DIGEST challenge/response |
| Security constraints | Partially implemented | BASIC plus `WEB-INF/yooz-realm.properties`; `/secure` 401 then 200 | Realm is YOOZ-specific; FORM/DIGEST/CLIENT-CERT absent; transport-guarantee is checked against runtime scheme only |
| Class loading | Partially implemented | Child-first WAR loader; parent-first `java.*`, `javax.*`, `jdk.*`, `jakarta.*`, `sun.*`, `local.yooz.runtime.*` | No TCK classloader tests; isolation WARs exist as fixtures but are not in `RuntimeFeatureTest` |
| Resource handling | Implemented and tested | Static welcome `static-from-war`; `WEB-INF`/`META-INF` return 404 | `getResourcePaths` unimplemented; MIME map is small |
| Deployment descriptors | Partially implemented | `web.xml` servlets, mappings, filters, listeners, welcome files, error pages, session timeout, constraints, BASIC login | Fragments, `mime-mapping`, env-entry, resource-ref, and many other elements are ignored; `jsp-config`/`distributable` rejected |

## Platform blockers for a 6.1 claim

| Item | Classification | Notes |
| --- | --- | --- |
| HTTP/1.1 | Implemented and tested | Public YOOZ listener and runtime bridge |
| HTTP/2 and ALPN | Not implemented | Required by Servlet 6.1 |
| PushBuilder | Not applicable until HTTP/2 | `newPushBuilder()` returns null |
| Servlet TCK | Not implemented | Not executed; see `docs/reports/phase-10-tck.md` |

## Compatibility tests run for this assessment

``` text
mvn -f examples/war-fixtures/pom.xml -DskipTests package
mvn -f yooz-runtime/pom.xml test
```

Result: fixtures packaged successfully. Runtime tests: 16 run, 0
failures.

These tests hit the loopback runtime HTTP server. They do not prove
public YOOZ routing, HTTP/2, or TCK behavior.

Covered by `RuntimeFeatureTest`:

- Annotated servlet
- Static welcome file
- Filter, listener, session cookie, 404 error page, exception page,
  multipart, async complete, BASIC constraint
- Worker-thread cleanup after shutdown

Not covered by current runtime tests:

- Forward/include dispatch
- Named dispatcher
- FORM/DIGEST
- Web fragments
- ServletContainerInitializer
- Wrapping
- Non-blocking I/O
- HTTP/2

## Minimum work for a useful Servlet MVP

The current subset can run simple WARs over HTTP/1.1: mapped servlets,
filters, a few listener types, cookie sessions, welcome files, error
pages, multipart, and BASIC constraints.

A useful general WAR MVP still needs:

1. `ServletContainerInitializer` scanning and `META-INF/web-fragment.xml`
   merge, without which many framework WARs will not start.
2. Request/response wrapping so filters can decorate bodies.
3. Streaming or at least bounded non-buffered request/response I/O.
4. Named dispatchers and tested forward/include attributes.
5. Remaining common listeners, especially session and context attribute
   listeners.
6. Standard realm integration instead of only `yooz-realm.properties`.
7. Honest version reporting until more of 6.1 exists.

HTTP/2, FORM, DIGEST, JSP, and TCK remain later work. None of those
gaps should be closed by hiding Tomcat or Jetty.

## Roadmap

1. Keep documenting the subset. Do not claim Servlet 6.1 or TCK
   compliance.
2. Add fixtures for forward/include, named dispatcher, wrapping, and
   fragment/SCI startup.
3. Implement fragments and `ServletContainerInitializer`.
4. Implement wrapping and dispatcher attributes.
5. Stream request and response bodies through the runtime bridge.
6. Complete listener and cookie contracts.
7. Add HTTP/2 in YOOZ Core before any 6.1 claim.
8. Execute the full TCK only after the required container behavior
   exists and the TCK license conditions are accepted.

This assessment does not start that rewrite.
