# Reproducible Phase 7 load/soak probe against a running YOOZ application listener.
param(
    [string]$BaseUrl = "http://127.0.0.1:8080",
    [int]$Requests = 200,
    [int]$SoakSeconds = 15,
    [string]$ReportPath = "",
    [int]$ProcessId = 0
)

$ErrorActionPreference = "Stop"
$latencies = New-Object System.Collections.Generic.List[double]
$errors = 0
$started = Get-Date

for ($i = 0; $i -lt $Requests; $i++) {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    try {
        $response = Invoke-WebRequest -Uri "$BaseUrl/health" -UseBasicParsing -TimeoutSec 5
        if ($response.StatusCode -ne 200) { $errors++ }
    } catch {
        $errors++
    }
    $sw.Stop()
    $latencies.Add($sw.Elapsed.TotalMilliseconds)
}

$soakDeadline = (Get-Date).AddSeconds($SoakSeconds)
$soakRequests = 0
$soakErrors = 0
while ((Get-Date) -lt $soakDeadline) {
    try {
        $response = Invoke-WebRequest -Uri "$BaseUrl/health" -UseBasicParsing -TimeoutSec 5
        if ($response.StatusCode -ne 200) { $soakErrors++ }
    } catch {
        $soakErrors++
    }
    $soakRequests++
}

$sorted = $latencies | Sort-Object
function Get-Percentile([object[]]$values, [double]$percentile) {
    $index = [Math]::Min($values.Count - 1, [Math]::Max(0, [Math]::Ceiling($values.Count * $percentile) - 1))
    return $values[$index]
}
$elapsed = ((Get-Date) - $started).TotalSeconds
$avg = ($latencies | Measure-Object -Average).Average
$os = Get-CimInstance Win32_OperatingSystem
$cpu = Get-CimInstance Win32_Processor | Select-Object -First 1
$rss = "unavailable"
if ($ProcessId -gt 0) {
    $process = Get-Process -Id $ProcessId -ErrorAction SilentlyContinue
    if ($process) { $rss = [string]$process.WorkingSet64 }
}
$report = @"
# YOOZ load and soak report

Generated: $((Get-Date).ToUniversalTime().ToString("o"))
Target: $BaseUrl/health
Load requests: $Requests
Load errors: $errors
Load duration seconds: $([Math]::Round($elapsed, 3))
Load average latency ms: $([Math]::Round($avg, 3))
Load p50 latency ms: $([Math]::Round((Get-Percentile $sorted 0.50), 3))
Load p95 latency ms: $([Math]::Round((Get-Percentile $sorted 0.95), 3))
Load p99 latency ms: $([Math]::Round((Get-Percentile $sorted 0.99), 3))
Soak seconds: $SoakSeconds
Soak requests: $soakRequests
Soak errors: $soakErrors
Core working set bytes: $rss

## Environment

- OS: $($os.Caption) $($os.Version)
- CPU: $($cpu.Name)
- Logical processors: $(if ($os.NumberOfLogicalProcessors) { $os.NumberOfLogicalProcessors } else { $env:NUMBER_OF_PROCESSORS })
- RAM bytes: $($os.TotalVisibleMemorySize * 1024)
- Build profile: release when measuring a packaged or target/release binary
- Load generator: scripts/load-soak.ps1 using Invoke-WebRequest
- Concurrency: 1
- Warm-up: none
- Commit hash: unavailable unless the operator records it separately

This report records one local run of the application `/health` endpoint.
It is not a Spring Boot reverse-proxy benchmark and does not invent JVM
metrics. Re-run ``scripts/load-soak.ps1`` against a live ``yooz run``
process to reproduce the measurement procedure.
"@

$outDir = Join-Path (Split-Path -Parent $PSScriptRoot) "docs\reports"
New-Item -ItemType Directory -Force -Path $outDir | Out-Null
if ([string]::IsNullOrWhiteSpace($ReportPath)) {
    $outFile = Join-Path $outDir "phase-12-performance-baseline.md"
} else {
    $outFile = $ReportPath
}
Set-Content -Path $outFile -Value $report -Encoding utf8
Write-Output $report
Write-Output "wrote $outFile"
