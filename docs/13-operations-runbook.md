# Operations runbook

## Install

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

The Linux scripts were not executed on the Windows host used for the
Phase 12 operations probe.

Installation preserves an existing `yooz.toml`, `data/`, and `logs/`.

## Start and stop

``` text
yooz user create --config yooz.toml --username admin
yooz run --config yooz.toml
```

Stop with Ctrl+C so child JVMs shut down. Force-kill can leave orphans.

## Upgrade

Stop YOOZ first.

``` text
powershell -File scripts/upgrade.ps1 -Archive dist/yooz-windows.zip -Prefix C:\yooz
```

Upgrade replaces binaries and Console files. It keeps configuration and
data. Previous binaries are stored in `rollback/`.

## Rollback

``` text
powershell -File scripts/rollback.ps1 -Prefix C:\yooz
```

Rollback restores binaries only. Use backup restore for metadata.

## Backup

Stop YOOZ first.

``` text
yooz backup --config yooz.toml --output ./backup-2026-12-24
```

The backup contains `manifest.json`, `yooz.db`, and `artifacts/` when
that directory exists. Encrypted application environment values stay in
`yooz.db`. Keep `YOOZ_SECRETS_KEY` or `storage.secrets_key_file`
outside the backup and restore the same key before the next start.

## Restore

Stop YOOZ first. Restore refuses to continue if the database is locked.

``` text
yooz restore --config yooz.toml --input ./backup-2026-12-24
```

## Security defaults

- Management binds to loopback unless TLS is configured.
- Remote Console URLs must use HTTPS.
- There is no default administrator password.
- Non-empty application environment values require a secrets key stored
  outside `data/` and outside backups.
