# WAR compatibility matrix

Status date: 2026-12-27

This matrix records the support scope. Phase 10 expands the YOOZ-owned
runtime. It is not evidence of Jakarta Servlet compatibility.
Phase 13 Task 13 reclassified the current gaps in
`docs/reports/phase-13-servlet-assessment.md`.

## Platform and specification

| Item | Planned target | Current YOOZ status | Notes |
| --- | --- | --- | --- |
| Java baseline | 21 LTS | Used for executable JARs and WAR runtime | Servlet 6.1 requires Java SE 17+ |
| Servlet specification | Jakarta Servlet 6.1 | Limited Phase 10 subset | 6.2 is still under development |
| Servlet API artifact | `jakarta.servlet-api:6.1.0` | Shaded into the runtime JAR | Fixtures keep `provided` scope |
| TCK | Servlet TCK 6.1.1 | Not executed | See `docs/reports/phase-10-tck.md` and `docs/reports/phase-13-servlet-assessment.md` |
| HTTP/1.1 | Required | Implemented in YOOZ Core | Public application listener |
| HTTP/2 and ALPN | Required by Servlet 6.1 | Not implemented | Compatibility blocker |
| HTTPS | Required as a protocol family | Optional application TLS in Core | Runtime bridge stays loopback HTTP |

## Container features

| Feature | Current status | Notes |
| --- | --- | --- |
| WAR ZIP validation and zip-slip defense | Implemented | Path traversal, absolute paths, drive prefixes, and Unix symlink entries are rejected |
| Safe extraction | Implemented | Configurable compressed, uncompressed, entry-size, and entry-count limits; streamed byte counts are enforced |
| Isolated JVM per WAR | Implemented | ADR-004 |
| Per-application classloader | Implemented | Child-first except JDK/`jakarta.*` |
| `WEB-INF/web.xml` servlet mapping | Implemented | Exact, prefix, extension, default |
| Annotation scanning | Implemented | `@WebServlet`, `@WebFilter`, `@WebListener`, `@MultipartConfig` |
| Filters and `FilterChain` | Implemented | URL and servlet-name mapping |
| Listeners | Implemented | Context, request, and session listeners |
| Sessions and cookies | Implemented | In-memory, cookie tracking, bounded to 10000 sessions |
| Welcome files | Implemented | `welcome-file-list`, default `index.html` |
| Error pages | Implemented | `error-code` and `exception-type` |
| Multipart | Implemented | Requires `multipart-config` or `@MultipartConfig` |
| Async Servlet | Partial | `startAsync`/`complete`/`dispatch`; no non-blocking I/O |
| Security constraints | Partial | BASIC plus `WEB-INF/yooz-realm.properties`; FORM/DIGEST unsupported |
| Static resources outside `WEB-INF` | Implemented | `WEB-INF` and `META-INF` remain blocked |
| Web fragments | Not implemented | Later |
| JSP | Out of scope | Not required for the current WAR goal |
| Jakarta EE platform APIs | Out of scope | Servlet support is not full Jakarta EE |

## Application types

| Application | Support |
| --- | --- |
| Executable JAR / Spring Boot JAR | Current MVP path; embedded container stays inside the JAR |
| Standalone WAR on YOOZ container | Limited Phase 10 subset; not a compatibility claim |
| WAR on hidden Tomcat or Jetty | Forbidden as the production WAR runtime |

## Claims YOOZ must not make yet

- Jakarta Servlet compatible
- Tomcat compatible
- Full WAR support
- HTTP/2 Servlet container
