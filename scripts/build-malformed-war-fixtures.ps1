# Builds invalid WAR fixtures used by later extraction tests.
# YOOZ does not deploy WAR files in Phase 8.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$outDir = Join-Path $root "examples\war-fixtures\malformed"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null

Add-Type -AssemblyName System.IO.Compression
Add-Type -AssemblyName System.IO.Compression.FileSystem

function New-Zip([string]$Path, [hashtable]$Entries) {
    if (Test-Path $Path) { Remove-Item -Force $Path }
    $zip = [System.IO.Compression.ZipFile]::Open($Path, "Create")
    try {
        foreach ($name in $Entries.Keys) {
            $entry = $zip.CreateEntry($name)
            $writer = New-Object System.IO.StreamWriter($entry.Open())
            try {
                $writer.Write([string]$Entries[$name])
            } finally {
                $writer.Dispose()
            }
        }
    } finally {
        $zip.Dispose()
    }
}

$notZip = Join-Path $outDir "not-a-zip.war"
Set-Content -Path $notZip -Value "this is not a zip archive" -Encoding ascii

$zipSlip = Join-Path $outDir "zip-slip.war"
New-Zip $zipSlip @{
    "../escape.txt" = "zip-slip"
    "WEB-INF/web.xml" = "<web-app/>"
}

$missingWebInf = Join-Path $outDir "missing-webinf.war"
New-Zip $missingWebInf @{
    "index.html" = "<html></html>"
}

$absolutePath = Join-Path $outDir "absolute-entry.war"
New-Zip $absolutePath @{
    "/tmp/escape.txt" = "absolute"
    "WEB-INF/web.xml" = "<web-app/>"
}

Get-ChildItem $outDir | Select-Object Name, Length
