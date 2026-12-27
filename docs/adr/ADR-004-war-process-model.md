# ADR-004: WAR Process Model

- Status: Accepted
- Decision: Run each WAR in a separate child JVM process.
- Context: YOOZ needs a WAR process model before any Servlet container
  implementation. Options were a shared JVM with per-application
  classloaders, an isolated JVM per WAR, and a hybrid configurable
  model.
- Evidence:
  - Synthetic probe in `docs/reports/phase-8-process-model.md`
  - Security review in `docs/reports/phase-8-security-review.md`
  - Architecture in `docs/11-war-container-design.md`
- Measured result on the Phase 8 Windows host: four isolated probe JVMs
  used 200400896 bytes combined Working Set and 380.2 ms to become
  ready. One shared probe JVM used 75497472 bytes and 194.2 ms. The
  probe is not a WAR or Servlet benchmark.
- Rationale: Isolated processes cost more memory and startup time, but
  they contain crashes, make undeploy reclaim a process exit, and match
  ADR-003. Classloader isolation is still required inside each WAR JVM.
- Consequences: YOOZ must supervise one runtime process per WAR, publish
  a loopback backend only after health checks pass, and report each WAR
  JVM RSS separately from Core RSS.
- Deferred: Hybrid or shared-JVM modes may be reconsidered after the
  isolated runtime exists and real WAR memory is measured.
- Review: Accepted when Phase 9 implementation was explicitly started.
