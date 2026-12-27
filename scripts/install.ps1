# Install a packaged YOOZ Windows archive into a prefix.
param(
    [Parameter(Mandatory = $true)][string]$Archive,
    [Parameter(Mandatory = $true)][string]$Prefix
)

$ErrorActionPreference = "Stop"
if (-not (Test-Path $Archive)) { throw "archive not found: $Archive" }
$stage = Join-Path ([System.IO.Path]::GetTempPath()) ("yooz-install-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Path $stage | Out-Null
try {
    Expand-Archive -Path $Archive -DestinationPath $stage -Force
    $source = Get-ChildItem $stage | Select-Object -First 1
    if (-not $source) { throw "archive is empty" }
    New-Item -ItemType Directory -Force -Path $Prefix | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $Prefix "data") | Out-Null
    New-Item -ItemType Directory -Force -Path (Join-Path $Prefix "logs") | Out-Null
    Copy-Item (Join-Path $source.FullName "yooz.exe") (Join-Path $Prefix "yooz.exe") -Force
    Copy-Item (Join-Path $source.FullName "yooz-runtime.jar") (Join-Path $Prefix "yooz-runtime.jar") -Force
    if (Test-Path (Join-Path $source.FullName "yooz-console")) {
        $consoleDest = Join-Path $Prefix "yooz-console"
        if (Test-Path $consoleDest) { Remove-Item -Recurse -Force $consoleDest }
        Copy-Item (Join-Path $source.FullName "yooz-console") $consoleDest -Recurse
    }
    $configDest = Join-Path $Prefix "yooz.toml"
    if (-not (Test-Path $configDest)) {
        Copy-Item (Join-Path $source.FullName "yooz.toml") $configDest
    }
    Write-Output "installed to $Prefix"
} finally {
    if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
}
