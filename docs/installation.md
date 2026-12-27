# Installation

YOOZ is installed from a local build or a packaging archive. Signed
installers are not published.

## Requirements

- Rust toolchain pinned in `rust-toolchain.toml`
- Java 21 for JAR and WAR applications
- Node.js 20 or later to build the Console
- Maven 3.9 to build WAR fixtures and `yooz-runtime`
- Windows: Visual Studio Build Tools with the MSVC C++ workload

Supported platforms are listed in `docs/supported-platforms.md`.

## Build from source

``` text
cargo build --workspace --release
mvn -f examples/war-fixtures/pom.xml -DskipTests package
mvn -f yooz-runtime/pom.xml package
cd yooz-console
npm ci
npm run build
```

On this Windows host, `mvn` may need the full Maven path if it is not on
`PATH`.

## Package and install

Windows:

``` text
powershell -File scripts/package.ps1
powershell -File scripts/install.ps1 -Archive dist/yooz-windows.zip -Prefix C:\yooz
```

Linux:

``` text
bash scripts/package.sh
bash scripts/install.sh dist/yooz-linux.tar.gz /opt/yooz
```

The Linux scripts were not executed on the Windows verification host.
Archives are unsigned. Installation preserves an existing `yooz.toml`,
`data/`, and `logs/`.

## First start

1. Copy or edit `yooz.toml`.
2. Set `YOOZ_SECRETS_KEY` to 64 hex characters if applications will
   store environment values.
3. Create the first administrator:

``` text
set YOOZ_PASSWORD=correct-horse-battery
yooz user create --config yooz.toml --username admin
```

4. Start the server:

``` text
yooz run --config yooz.toml
```

The application listener is `http://127.0.0.1:8080/health` in the
checked-in sample. The management listener stays on
`127.0.0.1:9090` by default.

See `docs/13-operations-runbook.md` for upgrade, rollback, backup, and
restore.
