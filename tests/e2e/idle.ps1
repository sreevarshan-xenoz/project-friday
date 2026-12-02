# The idle promise on Windows: the installed daemon (friday-daemon.exe) sits
# with nothing to do and is watched for -Secs seconds; the run fails when it
# used more processor time or held more memory than the budget:
#   CPU     average percent of one core   (-CpuMax, default 0.5)
#   memory  working set in MB             (-RssMax, default 150)
# The Linux twin (tests/e2e/idle.sh) also counts wakeups; Windows exposes no
# cheap per-second count, so the thread count is only printed. Usage on an
# installed MSI: pwsh tests/e2e/idle.ps1 [-Bin <install folder>]
param(
    [string]$Bin = (Join-Path $env:LOCALAPPDATA 'Programs\FRIDAY'),
    [int]$Secs = 45,
    [double]$CpuMax = 0.5,
    [int]$RssMax = 150
)
$ErrorActionPreference = 'Stop'
$daemon = Join-Path $Bin 'friday-daemon.exe'
if (-not (Test-Path $daemon)) { throw "no friday-daemon.exe in $Bin" }

$w = Join-Path ([IO.Path]::GetTempPath()) ("friday-idle-" + [guid]::NewGuid())
New-Item -ItemType Directory $w | Out-Null
# A state folder of its own and no network proxy: nothing of the machine is read.
$env:FRIDAY_STATE_FILE = Join-Path $w 'state.json'
$env:FRIDAY_MEMORY_DIR = Join-Path $w 'memory'
$env:FRIDAY_LISTEN = '127.0.0.1:0'
foreach ($v in 'HTTPS_PROXY', 'HTTP_PROXY', 'ALL_PROXY') { Remove-Item "Env:$v" -ErrorAction SilentlyContinue }

$p = Start-Process $daemon -PassThru -WindowStyle Hidden `
    -RedirectStandardOutput (Join-Path $w 'out.log') -RedirectStandardError (Join-Path $w 'err.log')
try {
    $up = $false
    for ($i = 0; $i -lt 150; $i++) {
        if ($p.HasExited) { throw "the daemon exited at start: $(Get-Content (Join-Path $w 'err.log') -Raw)" }
        if ((Test-Path $env:FRIDAY_STATE_FILE) -and ((Get-Content $env:FRIDAY_STATE_FILE -Raw) -match '"status":\s*"running"')) { $up = $true; break }
        Start-Sleep -Milliseconds 200
    }
    if (-not $up) { throw 'the daemon never reached running' }
    Start-Sleep -Seconds 5   # let start-up work finish

    $p.Refresh(); $c0 = $p.TotalProcessorTime.TotalSeconds
    Start-Sleep -Seconds $Secs
    $p.Refresh(); $c1 = $p.TotalProcessorTime.TotalSeconds
    $cpu = [math]::Round(($c1 - $c0) / $Secs * 100, 2)
    $rss = [int]($p.WorkingSet64 / 1MB)
    $line = "idle for ${Secs}s: cpu ${cpu}% (max $CpuMax), memory $rss MB (max $RssMax), threads $($p.Threads.Count)"
    Write-Host $line
    if ($env:GITHUB_STEP_SUMMARY) { Add-Content $env:GITHUB_STEP_SUMMARY "**Windows idle budget:** $line" }
    if ($cpu -gt $CpuMax) { throw "over the CPU budget: $cpu% > $CpuMax%" }
    if ($rss -gt $RssMax) { throw "over the memory budget: $rss MB > $RssMax MB" }
    Write-Host 'idle budget ok'
}
finally {
    if (-not $p.HasExited) { $p.Kill() }
    Remove-Item $w -Recurse -Force -ErrorAction SilentlyContinue
}
