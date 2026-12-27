# Windows release operations probe: package, install, run, backup, upgrade, rollback, restore.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

& (Join-Path $PSScriptRoot "package.ps1")
$archive = Join-Path $root "dist\yooz-windows.zip"
$prefix = Join-Path $root "dist\ops-prefix"
if (Test-Path $prefix) { Remove-Item -Recurse -Force $prefix }

& (Join-Path $PSScriptRoot "install.ps1") -Archive $archive -Prefix $prefix

$config = Join-Path $prefix "yooz.toml"
$toml = Get-Content $config -Raw
$toml = $toml -replace 'http_bind = "127.0.0.1:8080"', 'http_bind = "127.0.0.1:18080"'
$toml = $toml -replace 'management_bind = "127.0.0.1:9090"', 'management_bind = "127.0.0.1:19090"'
$toml = $toml -replace 'data_dir = "./data"', 'data_dir = "./data"'
Set-Content -Path $config -Value $toml -Encoding utf8

$env:YOOZ_PASSWORD = "correct-horse-battery"
Push-Location $prefix
& .\yooz.exe user create --config .\yooz.toml --username admin --role SUPER_ADMIN
if ($LASTEXITCODE -ne 0) { throw "user create failed" }

$proc = Start-Process -FilePath ".\yooz.exe" -ArgumentList @("run", "--config", ".\yooz.toml") -PassThru -WindowStyle Hidden
try {
    $deadline = (Get-Date).AddSeconds(20)
    $healthy = $false
    while ((Get-Date) -lt $deadline) {
        try {
            $health = Invoke-WebRequest -Uri "http://127.0.0.1:18080/health" -UseBasicParsing -TimeoutSec 2
            if ($health.StatusCode -eq 200) { $healthy = $true; break }
        } catch {
            Start-Sleep -Milliseconds 250
        }
    }
    if (-not $healthy) { throw "installed YOOZ did not become healthy" }

    $unauth = $null
    try {
        Invoke-WebRequest -Uri "http://127.0.0.1:19090/api/v1/system/info" -UseBasicParsing -TimeoutSec 5 | Out-Null
        throw "unauthenticated management request unexpectedly succeeded"
    } catch {
        if ($_.Exception.Response -and [int]$_.Exception.Response.StatusCode -ne 401) {
            throw
        }
    }

    $login = Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:19090/api/v1/auth/login" -ContentType "application/json" -Body '{"username":"admin","password":"correct-horse-battery"}'
    $info = Invoke-RestMethod -Uri "http://127.0.0.1:19090/api/v1/system/info" -Headers @{ Authorization = "Bearer $($login.token)" }
    if (-not $info.serverId) { throw "system info missing serverId" }
    $serverId = $info.serverId
} finally {
    if ($proc -and -not $proc.HasExited) {
        Stop-Process -Id $proc.Id -Force
        Start-Sleep -Seconds 1
    }
}

$backup = Join-Path $prefix "backup-1"
if (Test-Path $backup) { Remove-Item -Recurse -Force $backup }
& .\yooz.exe backup --config .\yooz.toml --output $backup
if ($LASTEXITCODE -ne 0) { throw "backup failed" }

Set-Content -Path (Join-Path $prefix "data\marker.txt") -Value "before-restore"
Remove-Item -Force (Join-Path $prefix "data\yooz.db") -ErrorAction SilentlyContinue

& (Join-Path $PSScriptRoot "upgrade.ps1") -Archive $archive -Prefix $prefix
if (-not (Test-Path (Join-Path $prefix "rollback\yooz.exe"))) { throw "upgrade did not keep rollback binaries" }
if (-not (Test-Path (Join-Path $prefix "data\marker.txt"))) { throw "upgrade did not preserve data" }

& (Join-Path $PSScriptRoot "rollback.ps1") -Prefix $prefix
& .\yooz.exe restore --config .\yooz.toml --input $backup
if ($LASTEXITCODE -ne 0) { throw "restore failed" }
if (Test-Path (Join-Path $prefix "data\marker.txt")) {
    # marker is outside backup contents; restore does not delete unrelated files
}

$proc = Start-Process -FilePath ".\yooz.exe" -ArgumentList @("run", "--config", ".\yooz.toml") -PassThru -WindowStyle Hidden
try {
    $deadline = (Get-Date).AddSeconds(20)
    $healthy = $false
    while ((Get-Date) -lt $deadline) {
        try {
            $health = Invoke-WebRequest -Uri "http://127.0.0.1:18080/health" -UseBasicParsing -TimeoutSec 2
            if ($health.StatusCode -eq 200) { $healthy = $true; break }
        } catch {
            Start-Sleep -Milliseconds 250
        }
    }
    if (-not $healthy) { throw "restored YOOZ did not become healthy" }
    $login = Invoke-RestMethod -Method Post -Uri "http://127.0.0.1:19090/api/v1/auth/login" -ContentType "application/json" -Body '{"username":"admin","password":"correct-horse-battery"}'
    $info = Invoke-RestMethod -Uri "http://127.0.0.1:19090/api/v1/system/info" -Headers @{ Authorization = "Bearer $($login.token)" }
    if ($info.serverId -ne $serverId) { throw "restore changed serverId" }
} finally {
    if ($proc -and -not $proc.HasExited) {
        Stop-Process -Id $proc.Id -Force
    }
    Pop-Location
}

Write-Output "release operations probe passed"
Write-Output "serverId=$serverId"
