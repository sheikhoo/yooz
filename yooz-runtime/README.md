# YOOZ WAR runtime

This Java 21 process hosts one WAR in an isolated JVM. It is YOOZ-owned
container code. It is not Tomcat, Jetty, or a Jakarta Servlet
compatibility claim.

Build:

``` text
mvn -f yooz-runtime/pom.xml package
```

The shaded JAR is `yooz-runtime/target/yooz-runtime.jar`. YOOZ starts it
with a WAR path, extract directory, loopback bind, and
`YOOZ_RUNTIME_TOKEN`. Requests without protocol version `1` and the
token are rejected.

Phase 10 supports `web.xml` and annotation registration, filters,
listeners, sessions, welcome files, error pages, multipart, limited
async completion, and BASIC security constraints. HTTP/2, TCK,
non-blocking I/O, FORM login, and web fragments remain unsupported.
