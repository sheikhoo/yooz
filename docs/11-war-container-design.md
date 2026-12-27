# WAR and Servlet Container Design

Phase 8 froze the research and architecture for a YOOZ-owned Jakarta
Servlet container. Phase 9 implements the approved subset: one isolated
JVM per WAR, loopback HTTP bridge, `web.xml` servlets, and safe
extraction. YOOZ still does not claim Servlet compatibility.

Do not describe this design as Jakarta Servlet compatibility. A
compatibility claim requires a full TCK pass, public results, and the
Eclipse TCK license conditions.

## 1. Verified specification baseline

Sources checked on 2026-12-24:

- Jakarta Servlet 6.1 is the current final release for Jakarta EE 11:
  https://jakarta.ee/specifications/servlet/6.1/
- Minimum Java SE version for Servlet 6.1 is 17.
- Maven coordinates: `jakarta.servlet:jakarta.servlet-api:6.1.0`
- TCK artifacts published at
  https://download.eclipse.org/jakartaee/servlet/6.1/:
  `jakarta-servlet-tck-6.1.0.zip` and `jakarta-servlet-tck-6.1.1.zip`
- Jakarta Servlet 6.2 remains under development for Jakarta EE 12:
  https://jakarta.ee/specifications/servlet/6.2/
- Official 6.2 page lists milestone artifacts (`6.2.0-M1` spec/API and
  a milestone TCK). Maven Central also publishes later milestones. No
  final `6.2.0` specification is listed on the Jakarta Servlet index.

YOOZ Java baseline remains Java 21 LTS, which satisfies the Servlet 6.1
minimum of Java SE 17.

## 2. Compatibility target

- Servlet target: Jakarta Servlet 6.1
- Java baseline: Java 21
- Initial implementation target after approval: a deliberately limited
  Servlet subset in Phase 9
- Full Servlet 6.1 compatibility is a later goal and is blocked on
  unimplemented required container behavior, including HTTP/2

Servlet 6.1 requires containers to support HTTP/1.1 and HTTP/2, including
`h2` and `h2c` and ALPN. The current YOOZ Core implements HTTP/1.1 only.
That is an explicit compatibility gap. Phase 9 may run sample WARs over
HTTP/1.1. YOOZ must not claim Servlet 6.1 compatibility until HTTP/2 and
the remaining required behavior exist and the TCK passes in full.

This is Servlet container work, not Jakarta EE platform support. JSP,
Faces, REST, Persistence, and other platform specifications are out of
scope.

The feature matrix is `docs/war-compatibility-matrix.md`. The TCK and
test strategy is `docs/war-test-plan.md`.

## 3. Process model

Recommended production default: one isolated JVM process per WAR.

Evidence:

- ADR-004
- `docs/reports/phase-8-process-model.md`
- `docs/reports/phase-8-security-review.md`

Measured probe on this Windows host, four synthetic slots with 8 MiB
payload each:

- Isolated JVMs: 380.2 ms to ready, combined Working Set 200400896 bytes
- Shared JVM: 194.2 ms to ready, Working Set 75497472 bytes

The shared model used less memory and started faster. Isolation still
wins as the default because a WAR crash, native leak, or unreclaimed
classloader is contained to one process, matching the executable-JAR
model. The probe is not a Servlet container and is not a WAR benchmark.

Hybrid per-application process-model configuration is deferred until the
isolated runtime works and a second measurement covers real WAR heaps.

Each isolated WAR JVM still uses a per-application classloader so the
Servlet classloader contract is implemented independently of process
isolation.

## 4. Rust-to-Java request bridge

JNI remains deferred. The bridge reuses the existing reverse proxy.

Each WAR runtime JVM:

- binds only to loopback
- speaks HTTP/1.1
- requires a per-process shared secret on every request
- is registered as a backend in an immutable routing snapshot after its
  health check passes

YOOZ Core terminates client TLS, enforces public request limits, then
proxies to the loopback runtime. The runtime is not reachable as a
management endpoint.

Protocol details are in ADR-007. The first protocol version is HTTP/1.1
on loopback with:

- `X-YOOZ-Runtime-Protocol: 1`
- `X-YOOZ-Runtime-Token: <secret>`
- `X-Forwarded-*` only from YOOZ Core
- no automatic retry of non-idempotent requests
- streaming bodies with the same size and timeout limits as the public
  listener

## 5. Classloader design

For each deployed WAR:

- one dedicated web-application `ClassLoader` instance
- parent is the container classloader that also loads `jakarta.servlet`
  API classes
- application classes load child-first from `WEB-INF/classes`, then
  `WEB-INF/lib/*.jar`
- JDK classes and `jakarta.*` platform classes stay parent-first
- applications must not override or access container implementation
  classes
- `Thread.currentThread().getContextClassLoader()` is set to the web
  application classloader before every container callback and restored
  afterwards
- container-wide shared libraries, if added later, live on one parent
  classloader shared by all applications in that JVM

Because the recommended process model is one WAR per JVM, a classloader
leak can still pin heap inside that process. Undeploy must stop the JVM.
A later shared-JVM mode would additionally require GC-based leak tests.

## 6. Deployment lifecycle

WAR artifacts remain untrusted input.

Planned states reuse the application and deployment machines:

1. Upload to staging with the existing size limit.
2. Validate extension, ZIP structure, size, checksum, and archive paths.
3. Reject zip-slip, absolute entries, missing `WEB-INF`, and oversized
   archives.
4. Store the immutable WAR under `storage.artifacts_dir`.
5. Extract into a deployment-specific directory. Never extract over the
   active deployment.
6. Start the isolated runtime JVM with context path, bind address, and
   runtime token.
7. Wait for runtime health, then publish the backend into the routing
   snapshot.
8. Activation of a new version starts the new JVM first. The previous
   JVM stays until the new one is healthy, then is drained and stopped.
9. Failed activation restores the previous deployment, matching the JAR
   rule.
10. Undeploy or cleanup stops the JVM, waits for exit, then deletes the
    extracted directory when retention allows.

Phase 9 accepts WAR applications and WAR uploads. Activation starts a
new runtime instead of overwriting an extracted directory in place.

Phase 13 Task 1 implements the cutover rules above: each runtime uses a
unique extract directory, activation waits for readiness and health,
the public route is published only after the new runtime is usable, and
the previous JVM is drained only after that publication succeeds. Failed
activation keeps the previous deployment and route.

Phase 13 Task 2 continues to health-check a published WAR backend at
`/__yooz/health` with the runtime token. New public requests are refused
with HTTP 503 while that backend is ineligible. Crash restart still
unpublishes the dead route immediately and republishes only after the
replacement runtime is healthy.

## 7. Request threading and async semantics

- YOOZ Core remains async Tokio/Hyper and must not run Servlet code.
- The Java runtime owns a bounded request executor.
- A blocking `service()` call runs on a Java worker thread, never on a
  Tokio worker.
- Request and response bodies stream across the loopback HTTP bridge.
- Public timeouts cancel the proxied backend request.
- `ReadListener` / `WriteListener` and `AsyncContext` are Phase 10
  work. Until then, unsupported async calls must fail clearly.
- The first runtime may complete a request only after `service()`
  returns.

## 8. Cleanup and leak tests

Phase 9 and later must prove:

- undeploy stops the WAR JVM
- extracted files can be deleted after the process exits
- no leftover loopback listener remains
- zip-slip archives never write outside the extraction root
- `WEB-INF` content is not served as a static file
- two isolation WARs with the same class name return different bodies
- later, if a shared JVM exists, undeploy plus GC releases the web
  application classloader

## 9. Phase 9 implementation subset

After this design is approved, Phase 9 may implement only:

- isolated WAR runtime process bootstrap
- WAR validation and safe extraction
- minimal `ServletContext`
- `web.xml` servlet registration for the `minimal-hello` fixture
- basic request/response adapters
- exact and prefix mapping needed by the sample
- static `WEB-INF` protection
- lifecycle start/stop/cleanup tests

Out of Phase 9 unless separately approved:

- annotation scanning
- filters, listeners, sessions, multipart, async, security constraints
- HTTP/2
- TCK execution
- Tomcat or Jetty as a production runtime

Unsupported features must fail with a documented error rather than
silent partial behavior.

## 10. Phase 9 implementation notes

- Runtime JAR: `yooz-runtime/target/yooz-runtime.jar`
- Public sample: `GET /hello` on a deployed `minimal-hello.war` returns
  `hello-from-war`
- Annotation-only WARs fail with a clear unsupported error
- HTTP/2, TCK, filters, sessions, and async remain unimplemented

## 11. Phase 10 implementation notes

- Filters, listeners, expanded `web.xml`, annotation scanning, sessions,
  welcome files, error pages, multipart, limited async, and BASIC
  security constraints are implemented.
- BASIC users come from `WEB-INF/yooz-realm.properties`. This is a
  limited test realm, not a production identity store.
- `ReadListener` / `WriteListener`, FORM login, web fragments, HTTP/2,
  and TCK remain unimplemented.
- TCK status: `docs/reports/phase-10-tck.md`.
