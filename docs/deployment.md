# Deployment

YOOZ deploys executable JARs as child JVM processes and WARs through
the YOOZ-owned runtime. A Spring Boot JAR keeps its embedded container.
YOOZ does not remove that container and is not a Tomcat replacement.

## Executable JAR

A JAR is supervised as a process. It becomes reachable on the public
listener only when `backendAddress` / `backend_address` is an allowed
`IP:port` and that address accepts connections after the process is
running.

Ways to deploy:

- Declare the application in `yooz.toml` and start with `yooz run`.
- Create the application through the Management API or Console, then
  start it.
- Upload a later JAR with `yooz deploy --app <id> --file app.jar
  --activate` or the Console Deployments page.

A JAR without a backend address is started and health-checked as a
process. YOOZ does not invent an HTTP route for it.

## WAR

Build `yooz-runtime.jar` and place it next to the `yooz` binary, in
`yooz-runtime/target/`, or in `YOOZ_RUNTIME_JAR`.

A WAR upload is validated and extracted with the configured archive
limits. Activation starts a candidate runtime, waits for readiness,
publishes the public route, and only then stops the previous JVM if a
replacement is in progress.

WAR support is a documented subset. See
`docs/war-compatibility-matrix.md`. Do not claim Jakarta Servlet
compatibility.

## Secrets and isolation

Non-empty application environment values require `YOOZ_SECRETS_KEY`,
`YOOZ_SECRETS_KEY_FILE`, or `storage.secrets_key_file`. Keep the key
outside `data/` and outside backups.

`[isolation] mode = "required"` applies the strongest practical host
control and fails closed if that control cannot be applied. The default
is `off`.

## Management access

Keep the management listener on loopback unless TLS is configured.
Remote Console URLs must use HTTPS. There is no default administrator
password.
