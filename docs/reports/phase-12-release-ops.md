# Phase 12 packaging, upgrade, backup, and restore

Date: 2026-12-24

Command:

``` text
powershell -File scripts/release-ops.ps1
```

Observed result: `release operations probe passed`

The probe:

1. Built `dist/yooz-windows.zip` and `dist/yooz-windows.zip.sha256`
2. Installed the archive into `dist/ops-prefix`
3. Created an administrator and started the packaged binary
4. Confirmed `/health` and authenticated `/api/v1/system/info`
5. Confirmed unauthenticated management access failed
6. Wrote a backup with `yooz backup`
7. Upgraded binaries while preserving `data/`
8. Rolled binaries back from `rollback/`
9. Restored the backup with `yooz restore`
10. Restarted YOOZ and confirmed the same `serverId`

Recorded `serverId`: `5846ef4a-9b7d-434c-a05f-bfafa4b6f809`

Package SHA-256 from that run:
`6592280d4a7bb67ba23a3e664525a3bb79d846746fc00d620f8d4f87b45ac7f9`

The archive contained `yooz.exe`, `yooz-runtime.jar`, `yooz.toml`, and
the Console static export.

Linux packaging scripts exist. This Windows session did not execute
`scripts/package.sh`.
