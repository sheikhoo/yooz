# YOOZ Application Server

**Tagline:** Built for Speed.\
**Project status:** Phase 13 — Reliability, security, and release
readiness in progress. YOOZ is not production-ready.\
**Primary goal:** Build a modern Java Application Server with a Rust
networking and management core, a Java runtime, and a web management
console.

## Start here

1.  Read `AGENTS.md` before asking Cursor to change anything.
2.  Read `docs/00-project-charter.md`.
3.  Read `docs/01-architecture.md`.
4.  Follow the phases in `docs/PHASES.md` in order.
5.  Execute only one phase at a time. Do not start a later phase until
    the current phase's acceptance criteria pass.

## Product boundaries

YOOZ has two distinct execution paths:

-   **Executable JAR (initial delivery):** YOOZ launches and supervises
    a Spring Boot executable JAR as a separate JVM process. If the
    application bundles Embedded Tomcat, that Tomcat remains inside the
    application. This is not standalone WAR support.
-   **WAR (advanced delivery):** YOOZ will eventually provide its own
    Jakarta Servlet container and execute WAR files without requiring an
    external Tomcat or Jetty installation. This is a substantial
    compatibility project and must not be claimed complete until
    compatibility testing and applicable TCK work are complete.

The Rust Core handles network ingress, routing, proxying, TLS,
management APIs, process supervision, and observability. Java handles
JVM application execution and, in the advanced phase, the Servlet
runtime.

Phase 12 packages YOOZ for local installation, upgrade, rollback,
backup, and restore. Phase 13 adds JAR route publication, archive
extraction limits, optional process isolation, management TLS bounds,
encrypted application environment values, probe destination policy, and
honest management metrics. The Console still registers and manages
multiple YOOZ instances. Each server keeps its own identity, users, and
roles. Remote management URLs must use HTTPS, and remote binds still
require TLS plus authentication. Disconnected servers stay visible. The
outbound Agent is designed but not implemented. WAR support remains a
documented Phase 10 subset, not a Jakarta Servlet compatibility claim.
Executable JARs still launch as child JVM processes. A Spring Boot JAR
keeps its embedded container. The project license remains deferred.
Ownership and employer intellectual-property review are required before
publication.

## Current repository layout

``` text
yooz/
├── AGENTS.md
├── CONTRIBUTING.md
├── README.md
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── rustfmt.toml
├── clippy.toml
├── yooz.toml
├── yooz-core/
├── yooz-manager/
├── yooz-api/
├── yooz-cli/
├── yooz-runtime/
├── yooz-console/
├── examples/
├── .github/workflows/ci.yml
└── docs/
    ├── phases/
    └── adr/
```

The Java WAR runtime lives in `yooz-runtime/`. Later phases expand
Servlet compatibility, benchmarks, and packaging.

## Local build

Install [rustup](https://rustup.rs/). The pinned toolchain in
`rust-toolchain.toml` is installed automatically on first use.
Phase 3 and later also need a Java 21 JDK on `PATH` or in `JAVA_HOME`.
Phase 6 and later need Node.js 20 or later to build the Console.

On Windows, install Visual Studio Build Tools with the MSVC C++
workload so `link.exe` and the Windows SDK are available. If `cargo`
cannot find the linker, run the commands from an **x64 Native Tools**
or **Developer Command Prompt**.

``` text
cargo check --workspace
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo run -p yooz-cli -- --version
cargo run -p yooz-cli -- java detect
cargo run -p yooz-cli -- run --config ./yooz.toml
```

Build the Embedded Console before opening it from the management
listener:

``` text
cd yooz-console
npm ci
npm run build
```

Then call the health endpoint and open the Console:

``` text
curl http://127.0.0.1:8080/health
curl http://127.0.0.1:9090/api/v1/auth/status
```

Create the first administrator from the Console bootstrap form, or:

``` text
$env:YOOZ_PASSWORD = "correct-horse-battery"
cargo run -p yooz-cli -- user create --username admin --role SUPER_ADMIN
```

Then open `http://127.0.0.1:9090/` after `yooz-console/out` exists. For
`next dev`, the Console calls `http://127.0.0.1:9090/api/v1` with a
bearer token.

Expected application health body:

``` json
{"status":"ok"}
```

Build the sample Spring Boot JAR with Maven, then uncomment the sample
backend, route, and application in `yooz.toml`:

``` text
mvn -f examples/sample-spring-boot/pom.xml -DskipTests package
curl http://127.0.0.1:8080/hello
```

Build the WAR runtime and fixtures before running a WAR:

``` text
mvn -f examples/war-fixtures/pom.xml -DskipTests package
mvn -f yooz-runtime/pom.xml -DskipTests package
```

A WAR application uses `artifact_type = "WAR"` and a `.war` path. YOOZ
looks for `yooz-runtime.jar` next to the `yooz` binary, in
`yooz-runtime/target/`, or in `YOOZ_RUNTIME_JAR`. Activating a new WAR
while the application is running starts the replacement runtime, waits
for health, publishes the new public route, and only then stops the
previous JVM. After a WAR route is published, Core continues to probe
`/__yooz/health` and returns HTTP 503 for new requests while that
runtime is ineligible. Static TOML backends stay eligible unless
`[backends.health]` enables active checks.

Expected body after the sample application becomes healthy:

``` text
hello-from-jar
```

Stop the server with Ctrl+C. On Windows, Ctrl+Break and closing the
console also start the same graceful shutdown path.

Persian operator guides: `docs/fa/rahnama-sakht-va-ejra.md` and
`docs/fa/rahnama-bakhshha.md`.
Post-Phase-12 operator work is recorded in
`docs/fa/gozaresh-karhaye-jadid.md`.

An API-created JAR becomes reachable on the public listener only when
`backendAddress` is an allowed `IP:port` and that address accepts
connections after the process is running. A JAR without `backendAddress`
is supervised as a process and is not routed. Non-empty application
environment values require `YOOZ_SECRETS_KEY` or
`storage.secrets_key_file`.

See `CONTRIBUTING.md` for contribution workflow and commit format.
See `yooz.toml` and `docs/07-configuration-and-operations.md` for the
current configuration schema. Installation, deployment, troubleshooting,
supported platforms, and known limitations are in `docs/installation.md`,
`docs/deployment.md`, `docs/troubleshooting.md`,
`docs/supported-platforms.md`, and `docs/known-limitations.md`.
Packaging, upgrade, backup, and restore steps are in
`docs/13-operations-runbook.md`. Release notes are in
`docs/release-notes.md`. Report vulnerabilities as described in
`SECURITY.md`.

## Cursor workflow

Use this prompt after opening the repository:

> Read `AGENTS.md`, `README.md`, `docs/00-project-charter.md`,
> `docs/01-architecture.md`, and the current phase document. Inspect the
> repository before editing. Implement only the current phase. First
> provide a concise plan and identify risks. Then implement, add tests,
> run formatting, linting and tests, update documentation, and report
> exact commands and results. Do not implement future phases or silently
> change architecture decisions.

## Definition of done

A phase is done only when its code, tests, documentation, security
considerations, and acceptance criteria are complete. A successful
compile alone is not sufficient.
