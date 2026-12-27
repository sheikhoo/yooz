# Phase 8 WAR process-model security review

Date: 2026-12-24

This review supports ADR-004. It is a design review, not a penetration
test of a Servlet container. YOOZ does not run WAR applications yet.

## Assets and trust boundaries

- Uploaded WAR files are untrusted.
- The public application listener is untrusted client traffic.
- The Management API remains a separate authenticated listener.
- A future WAR runtime JVM is trusted YOOZ code, but the application
  bytecode inside it is untrusted.

## Isolated JVM per WAR

Strengths:

- A crashing or exploited application is more likely to stay inside one
  process.
- Undeploy can kill the process, which is a stronger reclaim boundary
  than classloader GC.
- Per-application JVM flags and later OS identity restrictions match the
  executable-JAR model.
- Memory metrics can keep Core RSS and each WAR JVM RSS distinct.

Risks:

- Higher memory use, measured at 200400896 bytes combined Working Set
  for four synthetic JVMs versus 75497472 bytes for one shared JVM.
- More processes to supervise, health-check, and stop.
- Loopback runtime ports increase the local attack surface unless bound
  to loopback and authenticated.

## Shared JVM with classloaders

Strengths:

- Lower measured memory and startup cost in the synthetic probe.

Risks:

- One `OutOfMemoryError`, native crash, or stuck non-daemon thread can
  affect every WAR in that JVM.
- Classloader isolation is software-only. A container bug can mix
  application types.
- Undeploy leaks from threads, `ThreadLocal`, JDBC drivers, or logging
  frameworks can pin the whole shared heap.

## Hybrid model

A hybrid policy could help dense low-risk deployments later. It also
doubles lifecycle, metrics, and test paths before the first WAR even
runs. Hybrid is deferred.

## Required controls for the recommended isolated default

- Bind each runtime to loopback only.
- Require a per-process runtime token on the Rust-to-Java bridge.
- Do not expose runtime ports as management endpoints.
- Reuse upload limits, checksum, staging, and zip-slip defenses.
- Extract each deployment to its own directory.
- Keep secrets out of logs, including the runtime token.
- Treat WAR environment values as secrets.
- Document that Windows and Linux process isolation are not identical.
  Job Objects and cgroups remain unimplemented while YOOZ crates forbid
  unsafe code.

## Decision impact

The security review supports isolated JVM per WAR as the production
default. Shared JVM remains rejected as the default because failure
containment and undeploy reclaim are stronger security properties than
the measured memory savings of the synthetic probe.
