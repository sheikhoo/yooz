# Contributing to YOOZ

YOOZ is developed one phase at a time. Read `AGENTS.md`, `docs/PHASES.md`,
and the current phase document before changing code.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml`
- `rustfmt` and `clippy` components
- Git

Java 21 is required for Phase 3 process-manager tests, Phase 4 and
Phase 5 lifecycle API tests, the sample Spring Boot JAR, and the Phase 8
WAR fixtures. Node.js 20 or later is required to lint, test, and build
the Phase 6 Console.

On Windows, a working linker is required. Install Visual Studio Build
Tools with the MSVC C++ workload, or another supported Rust Windows
toolchain.

## Local commands

```text
cargo check --workspace
cargo fmt --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
cargo run -p yooz-cli -- --version
cargo run -p yooz-cli -- java detect
cargo run -p yooz-cli -- run --config ./yooz.toml
cargo run -p yooz-cli -- backup --config ./yooz.toml --output ./backup
cargo run -p yooz-cli -- login --username admin
cargo run -p yooz-cli -- apps list
cargo run -p yooz-cli -- deploy --app hello --file .\app.war --activate
cargo audit
mvn -f examples/sample-spring-boot/pom.xml -DskipTests package
mvn -f examples/war-fixtures/pom.xml -DskipTests package
mvn -f yooz-runtime/pom.xml test package
cd yooz-console
npm ci
npm run lint
npm run typecheck
npm test
npm run build
```

Format code with `cargo fmt` before committing.

## Workflow

- Keep `main` buildable.
- Use a focused branch for each change.
- Implement only the current phase.
- Add tests for new behavior.
- Update documentation when behavior or contracts change.
- Record material architecture changes as ADRs in `docs/adr/`.

## Commit messages

Use Conventional Commits, for example:

```text
feat(core): add HTTP listener
fix(cli): reject unknown arguments
docs(phase-1): document health endpoint and local run command
```

## Conduct and security

Follow `CODE_OF_CONDUCT.md`. Report vulnerabilities as described in
`SECURITY.md`. Do not open a public issue that includes exploit details,
credentials, or private keys.

## License

A project license has not been selected yet. Do not add a license file
until the owner chooses one and confirms authority to license the code.
Task 11 may use Apache License 2.0 only after that confirmation. YOOZ is
not an Apache Software Foundation project.

Before publication, the owner must also review employment and other
intellectual-property obligations that may apply to this code.
