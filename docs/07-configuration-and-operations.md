# Configuration, Packaging and Operations

## 1. Configuration principles

-   Human-readable TOML.
-   Validate on startup.
-   Fail with actionable errors.
-   Redact secrets in API and logs.
-   Document defaults.
-   Support environment-variable overrides only with explicit naming and
    precedence.
-   Avoid hidden configuration behavior.

## 2. Example configuration

### Current supported schema

The current server accepts only these fields. Unknown keys are rejected
at startup. `[isolation]` is optional and defaults to `mode = "off"`.

``` toml
[server]
name = "yooz-local"
http_bind = "127.0.0.1:8080"
management_bind = "127.0.0.1:9090"
shutdown_timeout_seconds = 30
console_dir = "./yooz-console/out"
# tls_cert = "./certs/app.crt"
# tls_key = "./certs/app.key"
# management_tls_cert = "./certs/mgmt.crt"
# management_tls_key = "./certs/mgmt.key"
# console_origins = ["https://console.example"]

[metrics]
sample_interval_seconds = 5
retention_samples = 120

[auth]
session_ttl_seconds = 28800
login_max_attempts = 5
login_window_seconds = 60

[storage]
data_dir = "./data"
database = "./data/yooz.db"
logs_dir = "./logs"
artifacts_dir = "./data/artifacts"
staging_dir = "./data/staging"
max_upload_bytes = 67108864
max_extract_bytes = 268435456
max_extract_entry_bytes = 67108864
max_extract_entries = 10000
max_retained_deployments = 5
# secrets_key_file = "C:\\yooz-keys\\secrets.key"

[limits]
max_connections = 10000
max_concurrent_requests = 10000
max_request_body_bytes = 10485760
max_header_bytes = 32768
max_header_count = 100
request_timeout_seconds = 60
idle_timeout_seconds = 75

[proxy]
preserve_host = true
trust_forwarded_headers = false
trusted_proxies = []
allowed_backend_cidrs = ["127.0.0.0/8", "::1/128", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16"]
connect_timeout_seconds = 5
pool_idle_timeout_seconds = 30
read_timeout_seconds = 30

[health]
war_enabled = true
interval_seconds = 5
connect_timeout_seconds = 1
timeout_seconds = 2
unhealthy_threshold = 3
healthy_threshold = 1
# allow_private_application_probes = false

[isolation]
mode = "off"
# memory_bytes = 1073741824
# cpu_percent = 80
# user = "yooz-app"
# group = "yooz-app"
# cgroup = "/sys/fs/cgroup/yooz/apps"

[java]
min_version = 21

[[backends]]
id = "sample"
address = "127.0.0.1:18081"

# Optional. Omit this table to keep the previous always-eligible policy.
# [backends.health]
# enabled = true
# type = "http"
# path = "/hello"
# interval_seconds = 5
# connect_timeout_seconds = 1
# timeout_seconds = 2
# unhealthy_threshold = 3
# healthy_threshold = 1

[[routes]]
id = "sample"
host = "*"
path_prefix = "/"
backend = "sample"
strip_prefix = false
methods = []
priority = 0

[[applications]]
id = "sample"
jar = "examples/sample-spring-boot/target/sample-spring-boot-0.1.0.jar"
args = ["--server.port=18081"]
backend_address = "127.0.0.1:18081"
auto_start = true
startup_timeout_seconds = 60
shutdown_timeout_seconds = 30

[applications.health]
type = "http"
host = "127.0.0.1"
port = 18081
path = "/hello"

[applications.restart]
enabled = true
max_restarts = 3
window_seconds = 60
backoff_seconds = 1
max_backoff_seconds = 10
```

Defaults if a field is omitted:

-   `server.name`: `yooz-local`
-   `server.http_bind`: `0.0.0.0:8080`
-   `server.management_bind`: `127.0.0.1:9090`
-   `server.shutdown_timeout_seconds`: `30`
-   `server.console_dir`: `./yooz-console/out`
-   `metrics.sample_interval_seconds`: `5`
-   `metrics.retention_samples`: `120`
-   `auth.session_ttl_seconds`: `28800`
-   `auth.login_max_attempts`: `5`
-   `auth.login_window_seconds`: `60`
-   `storage.data_dir`: `./data`
-   `storage.database`: `./data/yooz.db`
-   `storage.logs_dir`: `./logs`
-   `storage.artifacts_dir`: `./data/artifacts`
-   `storage.staging_dir`: `./data/staging`
-   `storage.max_upload_bytes`: `67108864`
-   `storage.max_extract_bytes`: `268435456`
-   `storage.max_extract_entry_bytes`: `67108864`
-   `storage.max_extract_entries`: `10000`
-   `storage.max_retained_deployments`: `5`
-   `storage.secrets_key_file`: unset. Optional path to a 64-character
    hex AES-256 key. The file must not live inside `storage.data_dir`.
    `YOOZ_SECRETS_KEY` overrides the file. `YOOZ_SECRETS_PREVIOUS_KEY`
    decrypts old ciphertext during rotation. Without a key, applications
    may use an empty environment only.
-   `limits.max_connections`: `10000`
-   `limits.max_concurrent_requests`: `10000`
-   `limits.max_request_body_bytes`: `10485760`
-   `limits.max_header_bytes`: `32768`
-   `limits.max_header_count`: `100`
-   `limits.request_timeout_seconds`: `60`
-   `limits.idle_timeout_seconds`: `75`
-   `proxy.preserve_host`: `true`
-   `proxy.trust_forwarded_headers`: `false`
-   `proxy.trusted_proxies`: `[]`
-   `proxy.allowed_backend_cidrs`: loopback and RFC1918 ranges
-   `proxy.connect_timeout_seconds`: `5`
-   `proxy.pool_idle_timeout_seconds`: `30`
-   `proxy.read_timeout_seconds`: `30`
-   `health.war_enabled`: `true`
-   `health.interval_seconds`: `5`
-   `health.connect_timeout_seconds`: `1`
-   `health.timeout_seconds`: `2`
-   `health.unhealthy_threshold`: `3`
-   `health.healthy_threshold`: `1`
-   `java.min_version`: `21`
-   `isolation.mode`: `off`
-   `application.auto_start`: `true`
-   `application.health.type`: `process`
-   `application.restart.enabled`: `true`

The checked-in `yooz.toml` binds to `127.0.0.1:8080` for local
development and leaves backends, routes, and applications commented out.

### Routing and proxy behavior

-   `/health` is always handled by YOOZ and is not proxied.
-   Route precedence is: higher `priority`, then exact host, then
    `*.suffix`, then any host; then exact path, then longer prefix; then
    method-specific routes.
-   Identical overlapping routes without a unique priority are rejected.
-   Backend addresses must be `IP:port` and must fall inside
    `proxy.allowed_backend_cidrs`. Hostnames and unlisted addresses such
    as `169.254.169.254` are rejected.
-   Request and response bodies are streamed. The proxy does not retry
    failed requests, including POST and other non-idempotent methods.
-   Inbound `Forwarded` and `X-Forwarded-*` headers are trusted only when
    `proxy.trust_forwarded_headers` is true and the peer is listed in
    `proxy.trusted_proxies`.
-   A routing snapshot can be replaced with `Router::try_reload` or
    `BoundServer::reload`. Invalid reloads leave the last valid snapshot
    active. Phase 3 does not expose an HTTP reload endpoint; restart the
    process to load a changed file. Listener limits and proxy client
    settings stay those of process start.
-   Reloading TOML routes preserves dynamically published WAR routes and
    their runtime tokens. Two WAR applications cannot register the same
    context path. A WAR registered at `/` matches every unmatched path
    at WAR priority; Core still serves `/health` locally.
-   Each route still selects one backend. YOOZ does not load-balance
    across multiple backends for one route.
-   If a matched backend is not eligible, YOOZ returns HTTP 503 with
    error code `backend_unavailable`. It does not fall back to an
    unhealthy backend.
-   A TOML backend with no `[backends.health]` table keeps checks
    disabled and stays eligible. Existing routes continue to receive
    traffic even if a later proxy attempt fails.
-   When `[backends.health].enabled = true`, the backend starts in
    `starting` and receives no new requests until
    `healthy_threshold` consecutive probes succeed. `tcp` checks open a
    connection to the backend address. `http` checks request
    `health.path` and accept the configured status range. Connection
    failures, timeouts, and unexpected responses count as failures.
-   After `unhealthy_threshold` consecutive failures a healthy backend
    becomes `unhealthy`. Recovery requires the healthy threshold again
    and passes through `recovering`. Temporary failures below the
    threshold leave a healthy backend eligible.
-   Health state lives beside the routing snapshot. Probe updates do
    not rebuild routes and do not query SQLite or the filesystem.
    Reloading configuration preserves health state for backends that
    remain enabled.
-   In-flight requests already forwarded to a backend are not cancelled
    solely because that backend later becomes unhealthy.
-   Published WAR backends use `[health]` defaults and probe
    `/__yooz/health` with the runtime token. WAR probes target the
    published loopback runtime only. Task 1 still publishes a WAR route
    only after runtime readiness. Core then continues to gate that
    route. Set `health.war_enabled = false` to keep a published WAR
    route eligible without Core probes.
-   Application process probes default to loopback hosts. Hostnames
    other than `localhost`, cloud metadata addresses, and public IPs
    are rejected. Set `health.allow_private_application_probes = true`
    only when an application health host must use a private address
    already listed in `proxy.allowed_backend_cidrs`.
-   A JAR becomes a data-plane backend when `backend_address` /
    `backendAddress` is an allowed `IP:port` and the process is
    `RUNNING` with that address accepting TCP connections. Publication
    uses the application `context_path` (default `/`) and does not strip
    the prefix. A JAR without `backend_address` is supervised as a
    process and is not routed. Operators may still map static
    `[[backends]]` and `[[routes]]`. Published JAR routes use priority
    `0`, so a more specific static route still wins. Stop, delete,
    failed start, and crash remove the route. Reload preserves a
    published JAR route. Supervisor process health remains separate from
    Core routing eligibility. After publication, Core probes the JAR
    backend.
-   External HTTP backends use the same TOML health policy as other
    static backends.

### Executable JAR supervision

-   YOOZ detects Java from `application.java_home`, then `[java].home`,
    then `JAVA_HOME`, then `PATH`. If `JAVA_HOME` is set but invalid,
    discovery falls back to `PATH`.
-   Each application is launched as `java [jvm_args] -jar <jar> [args]`
    with an argument array. No shell is used.
-   stdout/stderr are captured into a bounded in-memory buffer.
    Environment values and secret-looking arguments are redacted.
-   Health checks may be `process`, `tcp`, or `http`. Do not assume
    `/actuator/health` exists.
-   Unexpected exits can restart with bounded retries and backoff.
    A child crash does not stop YOOZ.
-   Graceful process shutdown is attempted first, then the child is
    force-killed after `shutdown_timeout_seconds`.
-   `yooz run` starts `auto_start` applications and stops them after the
    HTTP and management listeners shut down. Lifecycle actions are also
    available through `/api/v1`.
-   Isolation is configured in `[isolation]`. The default `mode = "off"`
    launches children under the YOOZ account with the inherited
    environment. `mode = "required"` fails closed if a requested control
    cannot be applied. Status and application metrics report
    `isolationApplied` only when the operating system applied a process
    or identity control.
-   Windows `required` assigns a Job Object with kill-on-close. Optional
    `memory_bytes` is a committed job and process memory cap for the
    whole JVM, so it must be larger than `-Xmx`. Optional `cpu_percent`
    is a job CPU hard cap. Dedicated Windows service accounts are not
    implemented. A child that shares the YOOZ account can still read
    files that account can read.
-   Linux `required` can switch to `isolation.user` / `isolation.group`,
    disable core dumps, and attach `isolation.cgroup`. CPU and memory
    limits require a writable cgroup v2 directory because `RLIMIT_AS` is
    not a reliable total-memory control for a JVM. Changing identity
    needs permission to `setuid`/`chown`.
-   Setting isolation controls while `mode = "off"` is rejected so a
    requested limit is never silently ignored.
-   When isolation is off, force-killing YOOZ can leave child JVMs
    running. With Windows `required`, closing the Job Object kills the
    child. Stop YOOZ gracefully so the supervisor can clean up children.

### Embedded Console

-   `server.console_dir` defaults to `./yooz-console/out`. An empty value
    disables static Console serving.
-   The management listener serves those files and falls back to
    `index.html` for Console client routes. `/api/v1` stays a JSON API.
-   Console paths are normalized and cannot escape `console_dir`.
-   Loopback browser origins such as `http://127.0.0.1:3000` may call
    the Management API so `next dev` can run before Embedded serving.
    CORS allows the `Authorization` header.
-   Management API requests other than login, bootstrap, and status
    require authentication. Remote management binds require TLS.
-   The management listener uses `limits.max_connections`, header
    limits, `idle_timeout_seconds` for handshake and header reads, and
    `request_timeout_seconds`. Shutdown drains in-flight management
    connections until `server.shutdown_timeout_seconds`.
-   Certificates are loaded when the management listener binds. Restart
    YOOZ after replacing certificate files.
-   Session cookies add `Secure` when management TLS is configured.
-   CLI management commands accept `https://` URLs and validate
    certificates with the system trust roots plus optional
    `YOOZ_MANAGEMENT_CA`. HTTPS never falls back to HTTP. Plain
    `http://` remains limited to loopback.
-   Build the static export with `npm run build` in `yooz-console`.
    Node.js is not required at runtime.

### Unused historical example

The following example includes keys the current server still rejects,
such as `[applications.defaults]`. Do not use it as a live
configuration.

``` toml
[server]
name = "yooz-local"
http_bind = "0.0.0.0:8080"
management_bind = "127.0.0.1:9090"
shutdown_timeout_seconds = 30

[limits]
max_connections = 10000
max_request_body_bytes = 10485760
max_header_bytes = 32768
request_timeout_seconds = 60
idle_timeout_seconds = 75

[storage]
data_dir = "./data"
database = "./data/yooz.db"
logs_dir = "./logs"

[applications.defaults]
startup_timeout_seconds = 60
shutdown_timeout_seconds = 30
health_interval_seconds = 5
```

Validate field names and values in the implementation and keep the
sample synchronized.

## 3. CLI

Current commands: - `yooz --version` - `yooz run --config yooz.toml` -
`yooz java detect` - `yooz user create --username <name>` -
`yooz login --username <name>` - `yooz apps list|start|stop|restart` -
`yooz deploy --app <id> --file <artifact>` - `yooz backup --output <dir>`
- `yooz restore --input <dir>`

`yooz init`, `yooz validate-config`, `yooz status`, and `yooz logs` are
not current CLI commands. CLI operations must call the same
application/service layer as the API where practical.

The password for `yooz user create` is read from `YOOZ_PASSWORD` and
stored as an Argon2id hash. There is no default shared administrator
password. `yooz login` also reads `YOOZ_PASSWORD`. Remote management
URLs must use HTTPS.

Phase 12 implements `yooz backup --output <dir>` and
`yooz restore --input <dir>`. Stop YOOZ before either command. Backup
writes `manifest.json`, `yooz.db`, and `artifacts/` when present.
Restore refuses to continue if the live database is locked.

Application environment values in `yooz.db` are stored as AES-GCM
ciphertext. Backup copies that ciphertext. The encryption key is not
included in the backup. Restore the same key before starting YOOZ, or
stored secrets cannot be decrypted. Existing plaintext `env_json` rows
are encrypted on the next successful open when a key is present. Opening
a database that already contains ciphertext or non-empty plaintext
without a key fails.

## 4. Packaging

Target: - Linux x86_64 initially - Linux aarch64 after CI/build
validation - Windows x86_64

Define: - install directory - config directory - data directory - log
directory - service registration - upgrade behavior - uninstall
behavior - backup/restore behavior

Do not assume paths are identical across operating systems.

Phase 12 packaging:

-   Windows: `scripts/package.ps1` builds a release binary, copies the
    Console export and `yooz-runtime.jar`, and writes
    `dist/yooz-windows.zip` plus a SHA-256 sidecar.
-   Linux: `scripts/package.sh` writes `dist/yooz-linux.tar.gz` plus a
    SHA-256 sidecar.
-   Install, upgrade, and rollback scripts live under `scripts/`.
-   Operator steps are in `docs/13-operations-runbook.md`.

These archives are unsigned. Service registration is not implemented.

## 5. Shutdown

1.  Stop accepting new connections.
2.  Mark server as draining.
3.  Stop routing new traffic to stopping applications.
4.  Wait for in-flight requests up to configured timeout.
5.  Gracefully stop child JVMs.
6.  Force terminate only after timeout.
7.  Flush logs and metadata.
8.  Exit.

## 6. Backups and upgrades

-   Back up SQLite metadata before schema migrations.
-   Keep artifacts immutable and versioned.
-   Support rollback to previous application deployment.
-   Document config compatibility and migration.
-   Never overwrite a running artifact in place.
-   Stop YOOZ, then run `yooz backup` or `yooz restore`.
-   Binary upgrade keeps `yooz.toml`, `data/`, and `logs/`, and stores
    previous binaries in `rollback/`.
