# WAR test plan and TCK strategy

## 1. Phase 9 evidence

Phase 9 runs YOOZ-owned tests for the limited Servlet subset. TCK is
still not executed.

Phase 8 verified research artifacts only:

- Build WAR fixtures with Maven.
- Generate malformed archives with
  `scripts/build-malformed-war-fixtures.ps1`.
- Re-run `scripts/phase-8-process-model.ps1` for process-model numbers.
- Confirm Management API still rejects `artifactType=WAR`.

These checks do not execute Servlets.

## 2. Fixture inventory

Valid fixtures under `examples/war-fixtures/`:

- `minimal-hello.war` --- `metadata-complete` `web.xml` mapping
- `annotated-hello.war` --- `@WebServlet`
- `static-files.war` --- static `index.html`
- `isolation-a.war` and `isolation-b.war` --- identical class names,
  different response bodies
- `phase10-suite.war` --- filters, listeners, sessions, multipart,
  async, error pages, welcome files, annotations, and BASIC security

Malformed fixtures under `examples/war-fixtures/malformed/`:

- `not-a-zip.war`
- `zip-slip.war`
- `missing-webinf.war`
- `absolute-entry.war`

## 3. Phase 9 tests

Required before Phase 9 acceptance:

- Extract and reject malformed fixtures.
- Deploy `minimal-hello.war` in an isolated runtime JVM.
- `GET /hello` returns `hello-from-war`.
- Direct request for `/WEB-INF/web.xml` returns 404.
- Stop and undeploy release the process and extracted directory.
- Unsupported features such as `@WebServlet`-only deployment fail
  clearly if annotation scanning is still out of scope.
- No Tomcat or Jetty production dependency is present.

## 4. Phase 10 tests

Executed with `mvn -f yooz-runtime/pom.xml test` against
`phase10-suite.war`, `annotated-hello.war`, and `static-files.war`.


Each newly implemented feature needs its own tests: filters, listeners,
`web.xml` expansion, annotations, sessions, error pages, welcome files,
multipart, async, and security constraints.

Isolation tests deploy `isolation-a` and `isolation-b` together.

Classloader leak tests:

- Isolated default: process exit is the reclaim boundary; also assert
  no leftover threads after a clean runtime shutdown before process
  exit.
- Any future shared JVM: undeploy, drop references, trigger GC, and
  assert the web application classloader is collectible.

## 5. TCK strategy

The Eclipse Servlet TCK is licensed under the Eclipse Foundation
Technology Compatibility Kit License v1.1.

Rules that affect YOOZ:

- The TCK may be used only to test an implementation of the
  specification.
- Compatibility requires fully meeting the TCK.
- Results must be published and a link sent to `tck@eclipse.org`.
- The TCK must not be used for partial-compatibility claims.
- TCK success does not by itself grant Eclipse or Jakarta marks.

Plan:

1. Phase 9 and early Phase 10: YOOZ-owned tests only. No TCK claim.
2. After HTTP/2 and the required Servlet 6.1 behavior exist, run
   `jakarta-servlet-tck-6.1.1`.
3. Record failures precisely in the compatibility matrix.
4. Publish results only after a full pass.
5. Re-evaluate Servlet 6.2 only after a final specification and TCK
   exist.

YOOZ must not ship the TCK in the product distribution unless the TCK
license redistribution conditions are met.

## 6. Commands

``` text
mvn -f examples/war-fixtures/pom.xml -DskipTests package
powershell -File scripts/build-malformed-war-fixtures.ps1
powershell -File scripts/phase-8-process-model.ps1
```
