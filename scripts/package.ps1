# Reproducible Windows packaging for YOOZ.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

cargo build -p yooz-cli --release
if (Test-Path "yooz-console\package.json") {
    Push-Location yooz-console
    if (-not (Test-Path "node_modules")) { npm ci }
    npm run build
    Pop-Location
}
if (-not (Test-Path "yooz-runtime\target\yooz-runtime.jar")) {
    mvn -f yooz-runtime\pom.xml -DskipTests package
}

$dist = Join-Path $root "dist\yooz-windows"
if (Test-Path $dist) { Remove-Item -Recurse -Force $dist }
New-Item -ItemType Directory -Path $dist | Out-Null
Copy-Item "target\release\yooz.exe" (Join-Path $dist "yooz.exe")
Copy-Item "yooz.toml" (Join-Path $dist "yooz.toml")
Copy-Item "yooz-runtime\target\yooz-runtime.jar" (Join-Path $dist "yooz-runtime.jar")
if (Test-Path "yooz-console\out") {
    New-Item -ItemType Directory -Path (Join-Path $dist "yooz-console") | Out-Null
    Copy-Item "yooz-console\out" (Join-Path $dist "yooz-console\out") -Recurse
}
$zip = Join-Path $root "dist\yooz-windows.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path $dist -DestinationPath $zip
$hash = (Get-FileHash -Algorithm SHA256 $zip).Hash.ToLowerInvariant()
Set-Content -Path (Join-Path $root "dist\yooz-windows.zip.sha256") -Value "$hash  yooz-windows.zip" -Encoding ascii
Write-Output "packaged $zip"
Write-Output "sha256 $hash"
