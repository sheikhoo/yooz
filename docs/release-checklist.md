# Release checklist

Do not mark YOOZ production-ready from this checklist alone.

## Before any publication

- [ ] Owner confirms authority to license the code
- [ ] Employment and other intellectual-property review completed
- [ ] Project license selected and `LICENSE` added
- [ ] `NOTICE` added for redistributed third-party components
- [ ] No secrets, private keys, or live credentials committed
- [ ] Documentation matches the implementation
- [ ] No unsupported Servlet, Tomcat, or TCK claims

## Build and test

- [ ] `cargo fmt --check`
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings`
- [ ] `cargo test --workspace`
- [ ] `mvn -f yooz-runtime/pom.xml test package`
- [ ] `mvn -f examples/war-fixtures/pom.xml -DskipTests package`
- [ ] `mvn -f examples/sample-spring-boot/pom.xml -DskipTests package`
- [ ] Console `npm ci`, lint, typecheck, test, and build
- [ ] Packaging scripts produce archives and SHA-256 sidecars

## Security and operations

- [ ] Management listener remains loopback-only by default
- [ ] Remote management requires TLS and authentication
- [ ] Secrets key is stored outside `data/` and backups
- [ ] Isolation claims match what the operating system applied
- [ ] Backup and restore verified with the same secrets key
- [ ] Known limitations published

## Current blockers

- License not selected
- Isolation defaults to `off`; Windows children share the YOOZ account
- WAR support is a subset; HTTP/2 and Servlet TCK are absent
- Spring Boot behind YOOZ failed most requests at 32 connections on
  the measured host
- Linux packaging and isolation were not verified on the Windows host
