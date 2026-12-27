# Upgrade an installed YOOZ prefix while preserving config, data, and logs.
param(
    [Parameter(Mandatory = $true)][string]$Archive,
    [Parameter(Mandatory = $true)][string]$Prefix
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path (Join-Path $Prefix "yooz.exe"))) {
    throw "prefix is not an installed YOOZ directory: $Prefix"
}
$rollback = Join-Path $Prefix "rollback"
if (Test-Path $rollback) { Remove-Item -Recurse -Force $rollback }
New-Item -ItemType Directory -Path $rollback | Out-Null
Copy-Item (Join-Path $Prefix "yooz.exe") (Join-Path $rollback "yooz.exe")
if (Test-Path (Join-Path $Prefix "yooz-runtime.jar")) {
    Copy-Item (Join-Path $Prefix "yooz-runtime.jar") (Join-Path $rollback "yooz-runtime.jar")
}
if (Test-Path (Join-Path $Prefix "yooz-console")) {
    Copy-Item (Join-Path $Prefix "yooz-console") (Join-Path $rollback "yooz-console") -Recurse
}
& (Join-Path $PSScriptRoot "install.ps1") -Archive $Archive -Prefix $Prefix
Write-Output "upgraded $Prefix; previous binaries kept in $rollback"
