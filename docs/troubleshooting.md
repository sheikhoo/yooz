# Troubleshooting

## Server does not start

- `yooz run --config yooz.toml` requires a readable config file.
- Unknown TOML keys are rejected.
- A non-loopback `management_bind` is rejected unless management TLS
  certificates are configured.
- Java 21 must be available through `java.home`, `JAVA_HOME`, or
  `PATH` when applications start.

## Application environment values cannot be stored

Non-empty `env` values require a 64-character hex secrets key. Set
`YOOZ_SECRETS_KEY` or `storage.secrets_key_file`. The key file must not
live inside `storage.data_dir`. YOOZ does not fall back to plaintext.

If a backup is restored without the original key, encrypted values
cannot be decrypted.

## JAR starts but the public URL returns 404

The process may be running without a published route. Confirm
`backendAddress` is set to the address the JAR actually listens on, the
address is inside `proxy.allowed_backend_cidrs`, and the TCP port is
accepting connections. A JAR without `backendAddress` is intentionally
unpublished.

## WAR does not start

- Confirm `yooz-runtime.jar` can be found.
- Confirm the archive contains `WEB-INF` and is within extraction
  limits.
- Path traversal, absolute paths, duplicate entries, symlink entries,
  and truncated ZIP files are rejected.

## HTTP 503 from the public listener

The matched backend is not eligible. For WAR runtimes, Core probes
`/__yooz/health`. For static backends, enable `[backends.health]` only
when active checks are intended. In-flight requests are not cancelled
when health later changes.

## Management login returns 429

The login limiter rejected further attempts for that username inside
`auth.login_window_seconds`. Wait for the window to expire.

## CLI HTTPS login fails

The CLI never falls back from HTTPS to HTTP. Trust the server
certificate or set `YOOZ_MANAGEMENT_CA` to a PEM file. Loopback
`http://` remains available for local management.

## Child JVM remains after a crash

When isolation is off, force-killing YOOZ can leave children running.
Stop YOOZ with Ctrl+C so the supervisor can shut children down. On
Windows, `mode = "required"` uses a Job Object with kill-on-close.

## Metrics show Unavailable

Unavailable is distinct from zero. Heap, threads, and some latency
fields stay `null` until they can be measured. GC totals and JFR are
not reported.
