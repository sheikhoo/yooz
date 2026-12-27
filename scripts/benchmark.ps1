# Reproducible YOOZ comparison benchmark.
# Measures direct Spring Boot, Spring Boot behind YOOZ, and WAR through YOOZ.
param(
    [int]$Connections = 32,
    [string]$Duration = "15s",
    [string]$OutDir = ""
)

$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
if (-not $OutDir) {
    $OutDir = Join-Path $root "docs\benchmarks"
}
$rawDir = Join-Path $OutDir "raw"
$workDir = Join-Path $OutDir "work"
New-Item -ItemType Directory -Force -Path $rawDir, $workDir | Out-Null

$oha = Join-Path $env:USERPROFILE ".cargo\bin\oha.exe"
$yooz = Join-Path $root "target\release\yooz.exe"
$jar = Join-Path $root "examples\sample-spring-boot\target\sample-spring-boot-0.1.0.jar"
$war = Join-Path $root "examples\war-fixtures\minimal-hello\target\minimal-hello.war"
$runtime = Join-Path $root "yooz-runtime\target\yooz-runtime.jar"
$java = if ($env:JAVA_HOME) { Join-Path $env:JAVA_HOME "bin\java.exe" } else { "java" }

foreach ($path in @($oha, $yooz, $jar, $war, $runtime)) {
    if (-not (Test-Path $path)) {
        throw "Required file missing: $path"
    }
}

function Wait-Http([string]$Url, [int]$TimeoutSec = 60) {
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        try {
            $response = Invoke-WebRequest -Uri $Url -UseBasicParsing -TimeoutSec 2
            if ($response.StatusCode -eq 200) {
                return
            }
        } catch {
        }
        Start-Sleep -Milliseconds 200
    }
    throw "Timed out waiting for $Url"
}

function Wait-PortFree([int]$Port, [int]$TimeoutSec = 30) {
    $deadline = (Get-Date).AddSeconds($TimeoutSec)
    while ((Get-Date) -lt $deadline) {
        $listeners = Get-NetTCPConnection -LocalPort $Port -State Listen -ErrorAction SilentlyContinue
        if (-not $listeners) {
            return
        }
        Start-Sleep -Milliseconds 200
    }
    throw "Port $Port is still listening"
}

function Stop-ChildProcesses([int]$ParentId) {
    Get-CimInstance Win32_Process -Filter "ParentProcessId = $ParentId" | ForEach-Object {
        Stop-Process -Id $_.ProcessId -Force -ErrorAction SilentlyContinue
    }
}

function Get-ProcessSample([int[]]$ProcessIds) {
    $samples = @()
    foreach ($processId in $ProcessIds) {
        $proc = Get-Process -Id $processId -ErrorAction SilentlyContinue
        if ($proc) {
            $samples += [pscustomobject]@{
                pid = $processId
                name = $proc.ProcessName
                cpuSeconds = [math]::Round($proc.CPU, 3)
                workingSetBytes = $proc.WorkingSet64
            }
        }
    }
    return $samples
}

function Invoke-Oha([string]$Name, [string]$Url) {
    $jsonPath = Join-Path $rawDir "$Name.json"
    $textPath = Join-Path $rawDir "$Name.txt"
    & $oha --no-tui -c $Connections -z $Duration -w --output-format json -o $jsonPath $Url
    if ($LASTEXITCODE -ne 0) {
        throw "oha failed for $Name"
    }
    & $oha --no-tui -c $Connections -z 1s -w $Url | Out-File -FilePath $textPath -Encoding utf8
    return $jsonPath
}

function Stop-TrackedProcess($Process) {
    if (-not $Process -or $Process.HasExited) {
        return 0
    }
    $watch = [System.Diagnostics.Stopwatch]::StartNew()
    Stop-Process -Id $Process.Id -ErrorAction SilentlyContinue
    $Process.WaitForExit(20000) | Out-Null
    $watch.Stop()
    if (-not $Process.HasExited) {
        Stop-Process -Id $Process.Id -Force -ErrorAction SilentlyContinue
        $Process.WaitForExit(10000) | Out-Null
    }
    Stop-ChildProcesses $Process.Id
    return [int]$watch.ElapsedMilliseconds
}

$results = [ordered]@{
    generatedAt = (Get-Date).ToUniversalTime().ToString("o")
    connections = $Connections
    duration = $Duration
    loadGenerator = "oha 1.17.0"
    scenarios = @()
}

# 1. Direct Spring Boot
$directOut = Join-Path $workDir "direct-stdout.txt"
$directErr = Join-Path $workDir "direct-stderr.txt"
$startWatch = [System.Diagnostics.Stopwatch]::StartNew()
$direct = Start-Process -FilePath $java -ArgumentList @("-jar", $jar, "--server.port=18081") -PassThru -RedirectStandardOutput $directOut -RedirectStandardError $directErr -NoNewWindow
Wait-Http "http://127.0.0.1:18081/hello"
$startWatch.Stop()
$directCold = Invoke-Oha "direct-cold" "http://127.0.0.1:18081/hello"
$directWarm = Invoke-Oha "direct-warm" "http://127.0.0.1:18081/hello"
$directMetrics = Get-ProcessSample @($direct.Id)
$directStopMs = Stop-TrackedProcess $direct
Wait-PortFree 18081
$results.scenarios += [ordered]@{
    name = "direct-spring-boot"
    url = "http://127.0.0.1:18081/hello"
    startupMs = [int]$startWatch.ElapsedMilliseconds
    shutdownMs = $directStopMs
    shutdownMethod = "Stop-Process"
    processes = $directMetrics
    cold = (Get-Content $directCold -Raw | ConvertFrom-Json)
    warm = (Get-Content $directWarm -Raw | ConvertFrom-Json)
}

# 2. Spring Boot behind YOOZ
$proxyConfig = Join-Path $OutDir "yooz-proxy.toml"
$proxyOut = Join-Path $workDir "proxy-stdout.txt"
$proxyErr = Join-Path $workDir "proxy-stderr.txt"
$env:YOOZ_RUNTIME_JAR = $runtime
$startWatch = [System.Diagnostics.Stopwatch]::StartNew()
$proxy = Start-Process -FilePath $yooz -ArgumentList @("run", "--config", $proxyConfig) -PassThru -RedirectStandardOutput $proxyOut -RedirectStandardError $proxyErr -WorkingDirectory $root -NoNewWindow
Wait-Http "http://127.0.0.1:18080/hello" 90
$startWatch.Stop()
$proxyCold = Invoke-Oha "proxy-cold" "http://127.0.0.1:18080/hello"
$proxyWarm = Invoke-Oha "proxy-warm" "http://127.0.0.1:18080/hello"
$javaChildren = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($proxy.Id)" | ForEach-Object { $_.ProcessId }
$proxyMetrics = Get-ProcessSample (@($proxy.Id) + @($javaChildren))
$proxyStopMs = Stop-TrackedProcess $proxy
Wait-PortFree 18080
Wait-PortFree 18081
$results.scenarios += [ordered]@{
    name = "spring-boot-behind-yooz"
    url = "http://127.0.0.1:18080/hello"
    startupMs = [int]$startWatch.ElapsedMilliseconds
    shutdownMs = $proxyStopMs
    shutdownMethod = "Stop-Process"
    processes = $proxyMetrics
    cold = (Get-Content $proxyCold -Raw | ConvertFrom-Json)
    warm = (Get-Content $proxyWarm -Raw | ConvertFrom-Json)
}

# 3. WAR through YOOZ
$warConfig = Join-Path $OutDir "yooz-war.toml"
$warOut = Join-Path $workDir "war-stdout.txt"
$warErr = Join-Path $workDir "war-stderr.txt"
$startWatch = [System.Diagnostics.Stopwatch]::StartNew()
$warProc = Start-Process -FilePath $yooz -ArgumentList @("run", "--config", $warConfig) -PassThru -RedirectStandardOutput $warOut -RedirectStandardError $warErr -WorkingDirectory $root -NoNewWindow
Wait-Http "http://127.0.0.1:18082/hello" 90
$startWatch.Stop()
$warCold = Invoke-Oha "war-cold" "http://127.0.0.1:18082/hello"
$warWarm = Invoke-Oha "war-warm" "http://127.0.0.1:18082/hello"
$warChildren = Get-CimInstance Win32_Process -Filter "ParentProcessId = $($warProc.Id)" | ForEach-Object { $_.ProcessId }
$warMetrics = Get-ProcessSample (@($warProc.Id) + @($warChildren))
$warStopMs = Stop-TrackedProcess $warProc
Wait-PortFree 18082
$results.scenarios += [ordered]@{
    name = "war-through-yooz"
    url = "http://127.0.0.1:18082/hello"
    startupMs = [int]$startWatch.ElapsedMilliseconds
    shutdownMs = $warStopMs
    shutdownMethod = "Stop-Process"
    processes = $warMetrics
    cold = (Get-Content $warCold -Raw | ConvertFrom-Json)
    warm = (Get-Content $warWarm -Raw | ConvertFrom-Json)
}

$summaryPath = Join-Path $rawDir "summary.json"
$results | ConvertTo-Json -Depth 8 | Set-Content -Path $summaryPath -Encoding utf8
Write-Output "Wrote $summaryPath"
