# Sample Spring Boot JAR

This is a minimal executable JAR for Phase 3 supervision tests.

YOOZ launches it as a child JVM process. The application embeds its own
web server; YOOZ does not replace that container.

Build:

``` text
mvn -f examples/sample-spring-boot/pom.xml -DskipTests package
```

The packaged artifact is
`examples/sample-spring-boot/target/sample-spring-boot-0.1.0.jar`.

Useful endpoints:

- `GET /hello` returns `hello-from-jar`
- `GET /health` returns `{"status":"ok"}`
