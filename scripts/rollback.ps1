# Restore the previous YOOZ binaries saved by upgrade.ps1.
param(
    [Parameter(Mandatory = $true)][string]$Prefix
)

$ErrorActionPreference = "Stop"
$rollback = Join-Path $Prefix "rollback"
if (-not (Test-Path (Join-Path $rollback "yooz.exe"))) {
    throw "no rollback binaries found in $rollback"
}
Copy-Item (Join-Path $rollback "yooz.exe") (Join-Path $Prefix "yooz.exe") -Force
if (Test-Path (Join-Path $rollback "yooz-runtime.jar")) {
    Copy-Item (Join-Path $rollback "yooz-runtime.jar") (Join-Path $Prefix "yooz-runtime.jar") -Force
}
if (Test-Path (Join-Path $rollback "yooz-console")) {
    $consoleDest = Join-Path $Prefix "yooz-console"
    if (Test-Path $consoleDest) { Remove-Item -Recurse -Force $consoleDest }
    Copy-Item (Join-Path $rollback "yooz-console") $consoleDest -Recurse
}
Write-Output "rolled back binaries in $Prefix"
