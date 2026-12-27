# Java Runtime and WAR Strategy

## 1. Java version policy

Use Java 21 as the initial baseline for the runtime development and
sample applications. Design JVM discovery so multiple installed Java
versions can be configured. Do not assume every customer has the same
Java installation.

## 2. Executable JAR support

YOOZ launches each executable JAR as a separate child process.

Required features: - Java executable selection - JVM arguments -
Application arguments - Working directory - Environment variable
configuration - Standard output/error capture - PID/process handle
tracking - Start timeout - Health check - Graceful stop - Forced stop
after timeout - Restart policy with backoff - Exit code and failure
reason - Log rotation or external log policy

Security: - Do not allow arbitrary management users to execute arbitrary
commands. - Validate paths and permissions. - Environment variables may
contain secrets; never echo them into logs or API responses. - Run under
a restricted OS account where possible. Isolation defaults to
`mode = "off"`. `[isolation] mode = "required"` clears inherited
environment variables except a small OS allow-list, then applies the
configured application environment. Windows required isolation uses Job
Objects and does not switch to a dedicated account.

## 3. Spring Boot health

Allow configuration of: - health check type: HTTP, TCP, or
process-only - path - expected status range - interval - timeout -
startup grace period - unhealthy threshold - healthy threshold

Do not assume `/actuator/health` exists. Health checks must be
configurable.

## 4. WAR support target

Advanced goal: a YOOZ-owned Servlet container targeting Jakarta Servlet
6.1. Phase 8 verified that 6.1 is the current final specification,
Java 21 satisfies its Java SE 17 minimum, `jakarta.servlet-api` 6.1.0 is
the API artifact, and TCK 6.1.0/6.1.1 are published. Servlet 6.2 remains
under development. YOOZ does not claim compatibility. HTTP/2, required
by Servlet 6.1, is not implemented yet. See
`docs/11-war-container-design.md`,
`docs/war-compatibility-matrix.md`, and
`docs/reports/phase-13-servlet-assessment.md`.

Do not claim full Jakarta EE support. Servlet container support is not
the same as a complete Jakarta EE application server.

## 5. WAR container responsibilities

-   WAR archive validation and safe extraction, including compressed,
    uncompressed, per-entry, and entry-count limits
-   `WEB-INF/web.xml` parsing
-   Servlet and filter registration
-   Servlet lifecycle
-   ServletContext
-   Request/response adapters
-   FilterChain
-   Listener lifecycle
-   Annotation scanning
-   Per-application classloader
-   Session tracking and timeout
-   Multipart handling
-   Error pages
-   Welcome files
-   Async Servlet
-   Static resources
-   Undeployment and resource cleanup

## 6. Classloader isolation

Each application must have an isolated web application classloader with
documented delegation rules. Prevent classloader leaks from: - unmanaged
threads - ThreadLocal values - JDBC drivers - logging frameworks -
static references - timer tasks - context classloader references

Undeployment tests must verify that application resources can be
reclaimed.

## 7. Process model decision

Do not assume shared-JVM WAR deployment is always safe. Evaluate: -
shared JVM with per-WAR classloader - isolated JVM per WAR - hybrid
policy

ADR-004 selects an isolated JVM per WAR. Phase 9 implements that
runtime. Phase 10 expands the Servlet subset. Hybrid mode is deferred.
Each runtime extracts into a unique directory so a replacement WAR can
start while the previous JVM is still serving. After publication, Core
health-gates the WAR route using `/__yooz/health`. A JAR reaches the
data plane when the Management API or TOML configuration supplies an
allowed `backend_address` and the backend accepts connections. A Spring
Boot JAR keeps its embedded container.

## 8. Compatibility policy

Maintain a compatibility matrix for: - Java version - Servlet API
version - Spring Framework/Spring Boot versions tested - web.xml
features - annotation features - session behavior - async behavior -
multipart - security constraints

Use real sample WARs and the applicable TCK. Never state "Tomcat
compatible" without a precise tested compatibility statement.
