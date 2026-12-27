# Phase 8 research measurement for WAR process-model evidence.
# This does not start a Servlet container.
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
$src = Join-Path $root "research\phase-8-war\ProcessModelProbe.java"
$outDir = Join-Path $root "research\phase-8-war\out"
$reportDir = Join-Path $root "docs\reports"
New-Item -ItemType Directory -Force -Path $outDir, $reportDir | Out-Null

$javaHome = $env:JAVA_HOME
if (-not $javaHome -or -not (Test-Path (Join-Path $javaHome "bin\java.exe"))) {
    $javaHome = "C:\Program Files\Java\jdk-21"
}
$javac = Join-Path $javaHome "bin\javac.exe"
$java = Join-Path $javaHome "bin\java.exe"
if (-not (Test-Path $javac)) { throw "javac not found at $javac" }

& $javac -d $outDir $src
if ($LASTEXITCODE -ne 0) { throw "javac failed" }

function Get-RssBytes([int]$ProcessId) {
    $proc = Get-Process -Id $ProcessId -ErrorAction Stop
    return [int64]$proc.WorkingSet64
}

function Wait-Ready([string]$Path, [int]$TimeoutMs = 15000) {
    $deadline = (Get-Date).AddMilliseconds($TimeoutMs)
    while ((Get-Date) -lt $deadline) {
        if (Test-Path $Path) { return }
        Start-Sleep -Milliseconds 50
    }
    throw "probe did not become ready: $Path"
}

$count = 4
$holdMs = 8000
$work = Join-Path $env:TEMP ("yooz-phase8-probe-" + [guid]::NewGuid().ToString("N"))
New-Item -ItemType Directory -Force -Path $work | Out-Null

$isolated = @()
$isolatedProcs = @()
$sw = [System.Diagnostics.Stopwatch]::StartNew()
for ($i = 0; $i -lt $count; $i++) {
    $ready = Join-Path $work "isolated-$i.ready"
    $argList = @(
        "-Dyooz.probe.ready=$ready",
        "-Dyooz.probe.holdMs=$holdMs",
        "-cp", $outDir,
        "ProcessModelProbe",
        "isolated",
        "$i"
    )
    $isolatedProcs += Start-Process -FilePath $java -ArgumentList $argList -PassThru -WindowStyle Hidden
}
foreach ($i in 0..($count - 1)) {
    Wait-Ready (Join-Path $work "isolated-$i.ready")
}
$isolatedStartupMs = $sw.Elapsed.TotalMilliseconds
Start-Sleep -Milliseconds 500
$isolatedRss = 0L
foreach ($proc in $isolatedProcs) {
    $proc.Refresh()
    $isolatedRss += Get-RssBytes $proc.Id
}
foreach ($proc in $isolatedProcs) {
    if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force }
}

$sharedReady = Join-Path $work "shared.ready"
$sw = [System.Diagnostics.Stopwatch]::StartNew()
$shared = Start-Process -FilePath $java -ArgumentList @(
    "-Dyooz.probe.ready=$sharedReady",
    "-Dyooz.probe.holdMs=$holdMs",
    "-cp", $outDir,
    "ProcessModelProbe",
    "shared",
    "$count"
) -PassThru -WindowStyle Hidden
Wait-Ready $sharedReady
$sharedStartupMs = $sw.Elapsed.TotalMilliseconds
Start-Sleep -Milliseconds 500
$shared.Refresh()
$sharedRss = Get-RssBytes $shared.Id
if (-not $shared.HasExited) { Stop-Process -Id $shared.Id -Force }

$os = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$javaVersion = cmd /c "`"$java`" -version 2>&1"
$report = @"
# Phase 8 WAR process-model probe

Generated: $((Get-Date).ToUniversalTime().ToString("o"))
This probe is research evidence only. It is not a Servlet container and does not
run WAR applications.

## Workload

- Application slots: $count
- Payload per slot: 8 MiB
- Hold time: $holdMs ms
- Isolated model: one JVM process per slot
- Shared model: one JVM with $count child URLClassLoaders

## Results

- Isolated startup until all ready files existed: $([Math]::Round($isolatedStartupMs, 1)) ms
- Isolated combined Working Set: $isolatedRss bytes
- Shared startup until ready file existed: $([Math]::Round($sharedStartupMs, 1)) ms
- Shared Working Set: $sharedRss bytes

## Environment

- OS: $($os.Caption) $($os.Version)
- CPU: $($cpu.Name)
- Logical processors: $($cpu.NumberOfLogicalProcessors)
- RAM bytes: $($os.TotalVisibleMemorySize * 1024)
- Java:
$javaVersion

Re-run ``scripts/phase-8-process-model.ps1`` to reproduce the measurement procedure.
Numbers vary by machine load and JVM ergonomics.
"@

$reportPath = Join-Path $reportDir "phase-8-process-model.md"
Set-Content -Path $reportPath -Value $report -Encoding utf8
Write-Output $report
Write-Output "wrote $reportPath"
Remove-Item -Recurse -Force $work
