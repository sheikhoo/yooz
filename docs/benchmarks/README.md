# YOOZ benchmarks

These measurements compare:

1. Direct Spring Boot sample JAR
2. The same JAR behind YOOZ
3. `minimal-hello.war` through the YOOZ WAR runtime

They are local results from one Windows host. They are not a claim that
YOOZ is faster than Spring Boot.

## Reproduce

``` text
cargo build -p yooz-cli --release
mvn -f examples/sample-spring-boot/pom.xml -DskipTests package
mvn -f examples/war-fixtures/pom.xml -DskipTests package
mvn -f yooz-runtime/pom.xml package
cargo install oha --locked
powershell -File scripts/benchmark.ps1
```

The primary run uses 32 connections for 15 seconds, once immediately
after readiness (cold) and once again (warm). Raw `oha` JSON is in
`docs/benchmarks/raw/`.

Additional proxy observations at 1 and 8 connections are stored as
`proxy-c1.json` and `proxy-c8.json`. Those extra runs were 10 seconds
each and are not a substitute for the 32-connection comparison.

See `docs/benchmarks/summary.md`.
