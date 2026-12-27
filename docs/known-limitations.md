# Known limitations

YOOZ is not production-ready and is not a Tomcat replacement.

- The project license is not selected.
- Jakarta Servlet 6.1 compatibility is not claimed. The TCK has not
  been executed.
- HTTP/2 is not implemented.
- WAR support is a documented subset. JSP, web fragments, FORM, and
  DIGEST authentication are not implemented.
- Isolation defaults to `off`. Windows children share the YOOZ account.
- `rustls-pemfile` 2.2.0 is unmaintained. `cargo audit` reports
  RUSTSEC-2025-0134 with no fixed upgrade.
- Comparative benchmarks are published in `docs/benchmarks/`. On the
  measured Windows host, Spring Boot behind YOOZ failed most requests
  at 32 connections.
- Linux packaging and isolation permission tests were not executed on
  the Windows verification host.
- `/api/v1/system/info` still reports `"phase": 12`.
- The outbound Agent is not implemented.
- GC collection counts and JFR are not reported.
- Signed installers and OS service registration are not implemented.
