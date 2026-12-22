# The baseline on Windows (FRIDAY Live roadmap B0, the Windows twin of tests/e2e/baseline.sh):
# the numbers of today's code, taken before any path changes, so later PRs compare against them.
# It runs the neighbours (ask.sh, core-eval.sh, zero-poll.sh through bash; idle.ps1), `friday-ctl
# timings`, the model calls an "open Firefox" ask makes, and the hold-then-cancel runs: an ask whose
# model reply is held 30 s (FAKE_MODEL_DELAY_<stage>), then `friday-ctl cancel`, timing the ack and
# how long the goal takes to end; then cancel by id, and cancel while queued.
# Informational: it writes the numbers and exits 0 unless it could not run at all (no binaries,
# no Python) or its own hermetic check failed (a hosted request succeeded, or a coding-agent CLI was
# started): then it exits 1 after writing the file. Counts and milliseconds only; lines are "key: value". A number this script cannot
# measure honestly on Windows is written `unsupported (<reason>)`, never a made-up value; one that
# could not be taken this time is `unknown (<reason>)`.
#
# Differences from baseline.sh, all stated here and in the output:
#   open Firefox  the desktop adapter's other end is a stand-in Windows host on the daemon's named
#                 pipe (as in responsive.ps1), so the model calls counted are the daemon's and no
#                 window title of the machine is ever read.
#   idle          idle.ps1 gives CPU and memory; Windows has no cheap per-second wakeup count, so
#                 idle.wakeups_per_s is `unsupported`.
#   ask / core-eval / zero-poll   run with bash (Git for Windows) exactly as the CI steps do; with
#                 no bash they are `unsupported`, not zero.
#   core_eval     on Windows core-eval.sh runs only its plain, selection and page cases (the screen
#                 and private cases fake grim and hyprctl and are skipped there), so core_eval.total
#                 is that subset, not the file's 32 cases; core_eval.subset says how many of the
#                 file's cases that is.
#   idle          this script runs idle.ps1 for 20 s (its own default is 45 s; IDLE_SECS or
#                 -IdleSecs changes it), so the memory and CPU are of a shorter window.
#
# Hermetic, for the daemons this script starts itself (timings, open Firefox, the cancel runs): a
# temp LOCALAPPDATA, APPDATA, profile and TEMP per daemon, a dead proxy set before any daemon
# starts (a held provider cannot fall back to a hosted free tier), no real network, never the
# machine's own FRIDAY state. The neighbours (ask.sh, core-eval.sh, zero-poll.sh, idle.ps1) get a
# temp profile and the dead proxy here too, but they reuse their own isolation: ask.sh and
# core-eval.sh strip the proxy variables and set their own HOME and state folders, and idle.ps1
# sets its own state folder and drops the proxies; the same scripts already gate in CI. Every process it starts is stopped by its pid (taskkill /T /F), with
# a final sweep. Nothing here runs `friday panic`, a lock, a power or an input command.
#
# Usage (PowerShell 7 only, as responsive.ps1; needs Python for the fake model):
#   pwsh tests/e2e/baseline.ps1 [-Bin <folder with friday-daemon.exe and friday-ctl.exe>]
#     (default: the MSI's folder)
#   BASELINE_OUT=<file> writes there (default: a temp file, printed); IDLE_SECS (default 20 s here; idle.ps1's own default is 45);
#   the table goes to $env:GITHUB_STEP_SUMMARY.
param(
    [string]$Bin = '',
    [int]$IdleSecs = $(if ($env:IDLE_SECS) { [int]$env:IDLE_SECS } else { 20 })
)
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) {
    Write-Host 'baseline.ps1 needs PowerShell 7 (pwsh): Windows PowerShell 5.1 is refused'
    exit 2
}
$onWin = ($env:OS -eq 'Windows_NT')
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$HOLD_CAP_MS = 10000   # how long a held goal is given to end after its cancel
$NEIGHBOUR_CAP_S = 420 # one neighbour script is stopped after this
$realLocal = $env:LOCALAPPDATA
if (-not $Bin) {
    if ($realLocal) { $Bin = Join-Path (Join-Path $realLocal 'Programs') 'FRIDAY' } else { $Bin = Join-Path (Join-Path $repo 'target') 'debug' }
}
function Find-Bin([string[]]$names) {
    foreach ($n in $names) {
        $p = Join-Path $Bin $n
        if (Test-Path $p -PathType Leaf) { return (Resolve-Path $p).Path }
    }
    return $null
}
$daemonExe = Find-Bin @('friday-daemon.exe', 'friday-linux-daemon.exe', 'friday-linux-daemon')
$ctlExe = Find-Bin @('friday-ctl.exe', 'friday-ctl')
if (-not $daemonExe -or -not $ctlExe) { Write-Host "no daemon/friday-ctl in $Bin"; exit 2 }
# `python` first: on Windows `python3` can be the Microsoft Store stub.
$pyCmd = Get-Command python, python3 -CommandType Application -ErrorAction SilentlyContinue |
    Where-Object { $_.Source -notmatch 'WindowsApps' } | Select-Object -First 1
if (-not $pyCmd) { Write-Host 'baseline.ps1 needs Python (for the fake model)'; exit 2 }
$py = $pyCmd.Source
$psExe = (Get-Process -Id $PID).Path   # this same PowerShell, for the stand-in host and idle.ps1
# bash for the neighbours: Git for Windows' own (never the WSL launcher in System32).
$bashExe = $null
if ($onWin) {
    foreach ($c in (Join-Path $env:ProgramFiles 'Git\bin\bash.exe'), (Join-Path $env:ProgramFiles 'Git\usr\bin\bash.exe')) {
        if (Test-Path $c -PathType Leaf) { $bashExe = $c; break }
    }
} else {
    $b = Get-Command bash -CommandType Application -ErrorAction SilentlyContinue | Select-Object -First 1
    if ($b) { $bashExe = $b.Source }
}

$W = Join-Path ([IO.Path]::GetTempPath()) ('friday-base-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $W | Out-Null
$W = (Resolve-Path $W).Path
$OUT = $env:BASELINE_OUT
if (-not $OUT) { $OUT = Join-Path ([IO.Path]::GetTempPath()) 'friday-baseline-windows.txt' }
$script:Clock = [Diagnostics.Stopwatch]::StartNew()
function Now { [int]$script:Clock.ElapsedMilliseconds }
$script:Procs = New-Object 'System.Collections.Generic.List[object]'   # every long-lived process started, by handle
$script:Rows = New-Object 'System.Collections.Generic.List[object]'
$script:P = $null
$script:Fake = $null
$script:Daemon = $null
$script:Stub = $null
$script:SavedEnv = @{}
$utf8 = New-Object System.Text.UTF8Encoding $false

# ---- small helpers -----------------------------------------------------------------------
function Write-File([string]$path, [string]$text) { [IO.File]::WriteAllText($path, $text, $utf8) }
function Q([string]$s) { '"' + $s + '"' }
function Join-Args([string[]]$argv) {
    ($argv | ForEach-Object {
        if ($_ -eq '' -or $_ -match '[\s"]') { '"' + ($_ -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' } else { $_ }
    }) -join ' '
}
function Read-Text([string]$path) {
    try {
        $fs = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite,Delete')
        try { $sr = New-Object IO.StreamReader($fs); return $sr.ReadToEnd() } finally { $fs.Dispose() }
    } catch { return '' }
}
function PP([string]$rel) { Join-Path $script:P $rel }
function Lines-Of([string]$path) { @((Read-Text $path) -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }
function Wait-Until([int]$secs, [scriptblock]$cond) {
    $end = (Now) + $secs * 1000
    while ($true) {
        if (& $cond) { return $true }
        if ((Now) -ge $end) { return $false }
        Start-Sleep -Milliseconds 20
    }
}
function Get-State {
    for ($i = 0; $i -lt 5; $i++) {
        $t = Read-Text (PP 'state.json')
        if ($t) { try { return ($t | ConvertFrom-Json) } catch { } }
        Start-Sleep -Milliseconds 20
    }
    return $null
}
function St([string]$path) {
    $o = Get-State
    foreach ($k in $path.Split('.')) { if ($null -eq $o) { return $null }; $o = $o.$k }
    return $o
}
function Calls-Count([string]$prefix) {
    @((Read-Text (PP 'calls')) -split "`n" | Where-Object { $_ -like "$prefix*" }).Count
}
function Set-Env([string]$name, $value) {
    if (-not $script:SavedEnv.ContainsKey($name)) { $script:SavedEnv[$name] = [Environment]::GetEnvironmentVariable($name) }
    [Environment]::SetEnvironmentVariable($name, $value)
}
function Restore-Env {
    foreach ($k in @($script:SavedEnv.Keys)) { [Environment]::SetEnvironmentVariable($k, $script:SavedEnv[$k]) }
    $script:SavedEnv = @{}
}
function Get-FreePort {
    $l = New-Object Net.Sockets.TcpListener ([Net.IPAddress]::Loopback), 0
    $l.Start(); $port = $l.LocalEndpoint.Port; $l.Stop()
    return $port
}
function Start-Proc([string]$file, [string[]]$argv, [string]$logBase) {
    $sp = @{ FilePath = $file; PassThru = $true; RedirectStandardOutput = "$logBase.out"; RedirectStandardError = "$logBase.err" }
    if ($argv -and $argv.Count -gt 0) { $sp.ArgumentList = $argv }
    if ($onWin) { $sp.WindowStyle = 'Hidden' }
    $p = Start-Process @sp
    $script:Procs.Add($p)
    return $p
}
# Stop a process and its children by pid (taskkill /T on Windows), never by name.
function Stop-Tree($proc) {
    if (-not $proc) { return }
    try {
        if ($onWin) { & taskkill.exe /T /F /PID $proc.Id 2>$null | Out-Null }
        else { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
        $null = $proc.WaitForExit(10000)
    } catch { }
}

# ---- the recorder: "key: value" lines ------------------------------------------------------
function Put([string]$key, $value) {
    $script:Rows.Add([pscustomobject]@{ Key = $key; Value = "$value" })
    Write-Host "  ${key}: $value"
}
function Put-Unsupported([string]$key, [string]$why) { Put $key "unsupported ($why)" }
function Put-Unknown([string]$key, [string]$why) { Put $key "unknown ($why)" }

# ---- the neighbours, through bash and idle.ps1 --------------------------------------------
# A temp profile and a dead proxy for the neighbour processes (their own scripts may override it).
function Set-Neighbour-Env {
    $n = Join-Path $W 'nbr'
    foreach ($d in 'home', 'local', 'roaming', 'tmp') { New-Item -ItemType Directory -Force (Join-Path $n $d) | Out-Null }
    $dead = 'http://127.0.0.1:9'
    if ($onWin) {
        Set-Env 'USERPROFILE' (Join-Path $n 'home'); Set-Env 'LOCALAPPDATA' (Join-Path $n 'local'); Set-Env 'APPDATA' (Join-Path $n 'roaming')
        Set-Env 'TEMP' (Join-Path $n 'tmp'); Set-Env 'TMP' (Join-Path $n 'tmp')
    }
    foreach ($k in 'HTTP_PROXY', 'HTTPS_PROXY', 'ALL_PROXY', 'http_proxy', 'https_proxy', 'all_proxy') { Set-Env $k $dead }
    Set-Env 'NO_PROXY' '127.0.0.1,localhost'; Set-Env 'no_proxy' '127.0.0.1,localhost'
}
# Put-Timeout <keys...> <label>: every key of a neighbour that did not finish in time.
function Put-Timeout([string[]]$keys, [string]$label) {
    foreach ($k in $keys) { Put-Unknown $k "$label did not finish in $NEIGHBOUR_CAP_S s and was stopped" }
}
# Run-Neighbour <file> <args...>: stdout and stderr to a file under $W; returns exit code, text, ms.
function Run-Neighbour([string]$file, [string[]]$argv, [string]$tag) {
    $log = Join-Path $W "$tag.out"
    $t = Now
    $p = Start-Process -FilePath $file -ArgumentList $argv -PassThru -NoNewWindow -WorkingDirectory $repo `
        -RedirectStandardOutput $log -RedirectStandardError (Join-Path $W "$tag.err")
    $script:Procs.Add($p)
    $done = $p.WaitForExit($NEIGHBOUR_CAP_S * 1000)
    $rc = -1
    if ($done) { $null = $p.WaitForExit(); $rc = $p.ExitCode } else { Stop-Tree $p }
    return [pscustomobject]@{ Rc = $rc; Text = ((Read-Text $log) + "`n" + (Read-Text (Join-Path $W "$tag.err"))); Ms = ((Now) - $t); TimedOut = (-not $done) }
}
function Bash-Path([string]$p) { ($p -replace '\\', '/') }

function Neighbours {
    Set-Neighbour-Env
    try { Neighbours-Run } finally { Restore-Env }
}
function Neighbours-Run {
    if (-not $bashExe) {
        foreach ($k in 'ask.checks_ok', 'ask.checks_failed', 'ask.exit', 'ask.wall_ms',
            'core_eval.passed', 'core_eval.total', 'core_eval.own_path_p50_ms', 'core_eval.own_path_p95_ms',
            'core_eval.exit', 'core_eval.wall_ms', 'zero_poll.short_timers', 'zero_poll.exit') {
            Put-Unsupported $k 'no Git for Windows bash on this machine'
        }
    } else {
        $binB = Q (Bash-Path $Bin)
        Write-Host 'ask.sh'
        $r = Run-Neighbour $bashExe @('tests/e2e/ask.sh', $binB) 'ask'
        if ($r.TimedOut) { Put-Timeout @('ask.checks_ok', 'ask.checks_failed', 'ask.exit') 'ask.sh' }
        else {
            # Case-sensitive, as baseline.sh's grep: "fails plainly" and a question with "Why" are not failures.
            Put 'ask.checks_ok' @($r.Text -split "`n" | Where-Object { $_ -cmatch '^  ok' }).Count
            Put 'ask.checks_failed' @($r.Text -split "`n" | Where-Object { $_ -cmatch 'FAIL' }).Count
            Put 'ask.exit' $r.Rc
        }
        Put 'ask.wall_ms' $r.Ms

        Write-Host 'core-eval.sh'
        $r = Run-Neighbour $bashExe @('tests/e2e/core-eval.sh', $binB) 'eval'
        if ($r.TimedOut) {
            Put-Timeout @('core_eval.passed', 'core_eval.total', 'core_eval.own_path_p50_ms', 'core_eval.own_path_p95_ms', 'core_eval.exit') 'core-eval.sh'
        } else {
            $m = [regex]::Match($r.Text, '(?m)^core ask: (\d+)/(\d+) passed')
            if ($m.Success) { Put 'core_eval.passed' $m.Groups[1].Value; Put 'core_eval.total' $m.Groups[2].Value }
            else { Put-Unknown 'core_eval.passed' 'no "core ask: N/M passed" line in the output'; Put-Unknown 'core_eval.total' 'same' }
            $m = [regex]::Match($r.Text, '(?m)^latency.*p50 (\d+) ms, p95 (\d+) ms')
            if ($m.Success) { Put 'core_eval.own_path_p50_ms' $m.Groups[1].Value; Put 'core_eval.own_path_p95_ms' $m.Groups[2].Value }
            else { Put-Unknown 'core_eval.own_path_p50_ms' 'no latency line in the output'; Put-Unknown 'core_eval.own_path_p95_ms' 'same' }
            Put 'core_eval.exit' $r.Rc
        }
        # The cases Windows runs: not screen, not private (core-eval.sh skips those there).
        $tsv = Join-Path $PSScriptRoot 'core-eval.tsv'
        $kinds = @(Lines-Of $tsv | Where-Object { $_ -notmatch '^#' } | ForEach-Object { ($_ -split "`t")[0] -replace '\+.*$', '' })
        $runs = @($kinds | Where-Object { $_ -ne 'screen' -and $_ -ne 'private' }).Count
        Put 'core_eval.subset' "Windows runs $runs of the file's $($kinds.Count) cases (the screen and private cases are skipped there)"
        Put 'core_eval.wall_ms' $r.Ms

        Write-Host 'zero-poll.sh'
        $r = Run-Neighbour $bashExe @('tests/zero-poll.sh') 'zp'
        if ($r.TimedOut) { Put-Timeout @('zero_poll.short_timers', 'zero_poll.exit') 'zero-poll.sh' }
        else {
            $m = [regex]::Match($r.Text, '(?m)^zero-poll ok: (\d+) short timers')
            if ($m.Success) { Put 'zero_poll.short_timers' $m.Groups[1].Value } else { Put-Unknown 'zero_poll.short_timers' 'no "zero-poll ok" line in the output' }
            Put 'zero_poll.exit' $r.Rc
        }
    }

    Write-Host 'idle.ps1'
    $r = Run-Neighbour $psExe @('-NoProfile', '-File', (Q (Join-Path $PSScriptRoot 'idle.ps1')), '-Bin', (Q $Bin), '-Secs', "$IdleSecs") 'idle'
    if ($r.TimedOut) { Put-Timeout @('idle.cpu_percent', 'idle.memory_mb', 'idle.exit') 'idle.ps1' }
    else {
        $m = [regex]::Match($r.Text, 'cpu ([\d.]+)%.*memory (\d+) MB')
        if ($m.Success) { Put 'idle.cpu_percent' $m.Groups[1].Value; Put 'idle.memory_mb' $m.Groups[2].Value }
        else { Put-Unknown 'idle.cpu_percent' "no idle line in the output (exit $($r.Rc))"; Put-Unknown 'idle.memory_mb' 'same' }
        Put 'idle.exit' $r.Rc
    }
    Put-Unsupported 'idle.wakeups_per_s' 'Windows exposes no cheap per-second wakeup count; idle.ps1 prints the thread count only'
}

# ---- the stand-in Windows host (the desktop adapter's other end, as in responsive.ps1) -----
# One request per connection, as the real host does: the daemon opens the pipe, sends one frame,
# reads one frame. `windows.list` (the first desktop step) answers an empty window list.
$stubHost = @'
param([string]$PipeName, [string]$Dir)
$ErrorActionPreference = 'Continue'
$utf8 = New-Object System.Text.UTF8Encoding $false
function Log([string]$file, [string]$line) { [IO.File]::AppendAllText((Join-Path $Dir $file), $line + "`n") }
function Read-Exact($s, [int]$n) {
    $buf = New-Object byte[] $n; $off = 0
    while ($off -lt $n) { $r = $s.Read($buf, $off, $n - $off); if ($r -le 0) { throw 'closed' }; $off += $r }
    return ,$buf
}
$first = $true
while ($true) {
    $pipe = New-Object System.IO.Pipes.NamedPipeServerStream($PipeName, [System.IO.Pipes.PipeDirection]::InOut, 1, [System.IO.Pipes.PipeTransmissionMode]::Byte, [System.IO.Pipes.PipeOptions]::None)
    if ($first) { [IO.File]::WriteAllText((Join-Path $Dir 'listening'), 'up'); $first = $false }
    try {
        $pipe.WaitForConnection()
        $len = [BitConverter]::ToInt32((Read-Exact $pipe 4), 0)
        $req = $utf8.GetString((Read-Exact $pipe $len)) | ConvertFrom-Json
        $action = [string]$req.message.action
        Log 'calls' $action
        $output = '{}'
        if ($action -eq 'windows.list') { $output = '[]' }
        $now = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ')
        $resp = '{"protocol_version":1,"message":{"id":"' + [guid]::NewGuid().ToString() + '","source":"windows-host","target":"windows-adapter","action":"' + $action + '.response","payload":{"ok":true,"output":' + $output + ',"error":null,"meta":null},"reply_to":"' + [string]$req.message.id + '","timestamp":"' + $now + '"}}'
        $bytes = $utf8.GetBytes($resp)
        $pipe.Write([BitConverter]::GetBytes([int]$bytes.Length), 0, 4)
        $pipe.Write($bytes, 0, $bytes.Length)
        $pipe.Flush()
    } catch {
        Log 'errors' ([string]$_.Exception.Message)
    } finally {
        try { if ($pipe.IsConnected) { $pipe.Disconnect() } } catch { }
        $pipe.Dispose()
    }
}
'@
Write-File (Join-Path $W 'stubhost.ps1') $stubHost

# Agent CLIs on PATH are shims that record the call and fail (nothing may start a real one).
$nobin = Join-Path $W 'nobin'
New-Item -ItemType Directory -Force $nobin | Out-Null
$agentCalls = Join-Path $W 'agent-calls'
foreach ($agent in 'opencode', 'agy', 'codex', 'kiro-cli', 'kilo', 'cline', 'claude', 'gemini') {
    if ($onWin) {
        Write-File (Join-Path $nobin "$agent.cmd") ("@echo off`r`necho $agent %*>>`"$agentCalls`"`r`nexit /b 1`r`n")
    } else {
        Write-File (Join-Path $nobin $agent) "#!/bin/sh`necho `"$agent `$*`" >>`"$agentCalls`"`nexit 1`n"
        & chmod +x (Join-Path $nobin $agent)
    }
}

# ---- one daemon and one fake model ---------------------------------------------------------
# Up <name> [desk] [env]: the fake model (with its call log) and the daemon in $W\<name>; desk adds
# the stand-in host. $true when the daemon reports running.
function Up([string]$name, [string]$mode = '', [hashtable]$envs = @{}) {
    $P = Join-Path $W $name
    foreach ($d in 'home', 'local', 'roaming', 'tmp', 'bin', 'run') { New-Item -ItemType Directory -Force (Join-Path $P $d) | Out-Null }
    $script:P = $P
    $port = Get-FreePort
    # No key, token or route from the machine reaches either process (restored in Down).
    foreach ($e in @(Get-ChildItem Env:)) {
        if ($e.Name -match '(_API_KEY|_TOKEN|_SECRET|_PASSWORD)$|^(FRIDAY_AGENT_CLIS|FRIDAY_PREFER_ACCOUNTS|COPILOT_CLI_ENABLED|OPENAI_BASE_URL|ANTHROPIC_BASE_URL)$|^XDG_|^FAKE_MODEL_|^OPENCODE_CONFIG|^LLAMACPP_|^OLLAMA_|^FRIDAY_(STATE|MEMORY|LISTEN|SESSION|VOICE|SAY|EGRESS|PRIVATE|AGENTS|GOAL_QUEUE|PROVIDER|MODEL|AUTONOMY|FEATURES|OLLAMA|OPENCODE)') {
            Set-Env $e.Name $null
        }
    }
    $dead = 'http://127.0.0.1:9'
    $base = @{
        FRIDAY_STATE_FILE = (Join-Path $P 'state.json'); FRIDAY_MEMORY_DIR = (Join-Path $P 'memory')
        FRIDAY_LISTEN = '127.0.0.1:0'; FRIDAY_OPENCODE_CLI = 'off'
        LLAMACPP_ENABLED = '1'; LLAMACPP_BASE_URL = "http://127.0.0.1:$port/v1"
        HTTP_PROXY = $dead; HTTPS_PROXY = $dead; ALL_PROXY = $dead; NO_PROXY = '127.0.0.1,localhost'
        HOME = (Join-Path $P 'home'); FRIDAY_SESSION = ('base-' + $PID + '-' + $name)
        FRIDAY_TEST_APP_DIRS = (Join-Path $P 'empty-menu')   # no Start menu read: an "open X" ask goes to the model (I2)
        FAKE_MODEL_PORT = "$port"; FAKE_MODEL_PAUSE = '0'; FAKE_MODEL_CALL_LOG = (Join-Path $P 'calls')
    }
    if ($onWin) {
        $base.USERPROFILE = (Join-Path $P 'home'); $base.LOCALAPPDATA = (Join-Path $P 'local'); $base.APPDATA = (Join-Path $P 'roaming')
        $base.TEMP = (Join-Path $P 'tmp'); $base.TMP = (Join-Path $P 'tmp')
    } else {
        $base.XDG_CONFIG_HOME = (Join-Path $P 'home/config'); $base.XDG_RUNTIME_DIR = (Join-Path $P 'run')
    }
    foreach ($k in $base.Keys) { Set-Env $k $base[$k] }
    foreach ($k in 'http_proxy', 'https_proxy', 'all_proxy') { Set-Env $k $dead }
    Set-Env 'no_proxy' '127.0.0.1,localhost'
    $sep = [IO.Path]::PathSeparator
    Set-Env 'PATH' ((Join-Path $P 'bin') + $sep + $nobin + $sep + [Environment]::GetEnvironmentVariable('PATH'))
    foreach ($k in $envs.Keys) { Set-Env $k ([string]$envs[$k]) }

    if ($mode -eq 'desk') {
        $pipeName = 'friday-windows-' + [Environment]::GetEnvironmentVariable('FRIDAY_SESSION')
        $script:Stub = Start-Proc $psExe @('-NoProfile', '-File', (Q (Join-Path $W 'stubhost.ps1')), '-PipeName', $pipeName, '-Dir', (Q (Join-Path $P 'bin'))) (Join-Path $P 'stub')
    }
    $script:Fake = Start-Proc $py @((Q (Join-Path $repo 'tests/e2e/fake_model.py')), (Q (Join-Path $P 'port')), (Q (Join-Path $P 'model.log'))) (Join-Path $P 'fake')
    # Up to 90 s: Python can take a long time to start on a cold Windows runner.
    if (-not (Wait-Until 90 { (Read-Text (PP 'port')).Trim() -eq "$port" })) { Write-Host 'the fake model never started'; return $false }
    if ($script:Stub -and -not (Wait-Until 60 { Test-Path (Join-Path (Join-Path $P 'bin') 'listening') })) { Write-Host 'the stand-in host never started'; return $false }
    $script:Daemon = Start-Proc $daemonExe @() (Join-Path $P 'daemon')
    if (-not (Wait-Until 90 { (St 'status') -eq 'running' })) { Write-Host 'the daemon never reported running'; return $false }
    return $true
}
# Down: stop what Up started (by pid), check nothing left the machine, restore the environment.
function Down {
    if (-not $script:P) { return }
    $P = $script:P
    foreach ($proc in $script:Daemon, $script:Fake, $script:Stub) { Stop-Tree $proc }
    $script:Daemon = $null; $script:Fake = $null; $script:Stub = $null
    if ($onWin) {
        try {
            Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
                Where-Object { $_.CommandLine -and $_.CommandLine.IndexOf($P, [StringComparison]::OrdinalIgnoreCase) -ge 0 -and $_.ProcessId -ne $PID } |
                ForEach-Object { & taskkill.exe /T /F /PID $_.ProcessId 2>$null | Out-Null }
        } catch { }
    }
    $eg = Join-Path $P 'egress.jsonl'
    if (Test-Path $eg) {
        foreach ($line in (Lines-Of $eg)) {
            $j = $null; try { $j = $line | ConvertFrom-Json } catch { Write-Host 'FAIL: egress.jsonl could not be read'; $script:Hermetic = $false; break }
            if ($j.local -ne $true -and $j.outcome -eq 'ok') { Write-Host 'FAIL: a request to a hosted provider succeeded (nothing may leave this machine)'; $script:Hermetic = $false; break }
        }
    }
    Restore-Env
    $script:P = $null
}
$script:Hermetic = $true

# Ctl <args>: friday-ctl on the private profile; the exit code, both streams and the milliseconds.
function Ctl([string[]]$argv, [int]$timeoutMs = 90000) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ctlExe
    $psi.Arguments = (Join-Args $argv)
    $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true; $psi.RedirectStandardInput = $true
    $t = Now
    $p = [Diagnostics.Process]::Start($psi)
    $done = $false
    try {
        $p.StandardInput.Close()
        $o = $p.StandardOutput.ReadToEndAsync(); $e = $p.StandardError.ReadToEndAsync()
        $done = $p.WaitForExit($timeoutMs)
    } finally {
        if (-not $done) { Stop-Tree $p; $null = $p.WaitForExit(5000) }
    }
    $ms = (Now) - $t
    $rc = -1; $out = ''; $err = ''
    if ($done) { $null = $p.WaitForExit(); $rc = $p.ExitCode; $out = $o.Result; $err = $e.Result }
    return [pscustomobject]@{ Rc = $rc; Out = $out; Err = $err; Ms = $ms; TimedOut = (-not $done) }
}
function Json-Of([string]$text) { try { return ($text | ConvertFrom-Json) } catch { return $null } }
# Admit <text>: ask it like `friday-ctl goal`; returns the request id ('' when none came back).
function Admit([string]$text) {
    $r = Ctl @('goal', $text)
    $j = Json-Of $r.Out
    if ($j -and $j.request_id) { return [string]$j.request_id }
    return ''
}
$QUESTION = 'What does the Rust error E0308 mean?'

# ---- timings and model calls ---------------------------------------------------------------
function Timings {
    Write-Host 'timings and model calls'
    if (-not (Up 'main')) {
        foreach ($k in 'first_word_p50_ms', 'first_word_p95_ms', 'whole_answer_p50_ms', 'whole_answer_p95_ms') { Put-Unknown "timings.$k" 'the daemon never started' }
        Down; return
    }
    foreach ($q in $QUESTION, 'Summarise this text: the quick brown fox.', 'What does chmod 700 do?') {
        $null = Ctl @('goal', '--wait', $q) 90000
    }
    $r = Ctl @('timings') 60000
    $timings = "$($r.Out)`n$($r.Err)"
    # "  the first word, from the ask: 0.6 s / 0.7 s (3)": seconds to 0.1 s, median / p95; kept as milliseconds.
    foreach ($pair in @(@('the first word, from the ask', 'first_word'), @('the whole answer', 'whole_answer'))) {
        $m = [regex]::Match($timings, '(?m)^\s*' + [regex]::Escape($pair[0]) + ': ([\d.]+) s / ([\d.]+) s')
        if ($m.Success) {
            Put "timings.$($pair[1])_p50_ms" ([int]([double]$m.Groups[1].Value * 1000))
            Put "timings.$($pair[1])_p95_ms" ([int]([double]$m.Groups[2].Value * 1000))
        } else {
            Put-Unknown "timings.$($pair[1])_p50_ms" "friday-ctl timings gave no such line (exit $($r.Rc))"
            Put-Unknown "timings.$($pair[1])_p95_ms" "friday-ctl timings gave no such line (exit $($r.Rc))"
        }
    }
    Down
}
function Open-Firefox {
    Write-Host 'open Firefox'
    if (-not (Up 'open' 'desk')) {
        foreach ($k in 'investigation', 'step', 'locate', 'answer', 'total') { Put-Unknown "open_firefox.model_calls_$k" 'the daemon (or its stand-in host) never started' }
        Down; return
    }
    $null = Ctl @('goal', '--wait', 'open Firefox') 120000
    foreach ($stage in 'investigation', 'step', 'locate', 'answer') { Put "open_firefox.model_calls_$stage" (Calls-Count "$stage ") }
    Put 'open_firefox.model_calls_total' @(Lines-Of (PP 'calls')).Count
    Down
}

# ---- hold-then-cancel ----------------------------------------------------------------------
# End-Of <id> <t0>: ms from t0 until goal <id> is the last goal (or, with '', no goal is current), capped.
function End-Ms([string]$id, [int]$t) {
    $ended = ">$HOLD_CAP_MS"
    while (((Now) - $t) -lt $HOLD_CAP_MS) {
        if ($id) { if ((St 'last_goal.id') -eq $id) { $ended = (Now) - $t; break } }
        else { $s = Get-State; if ($s -and $null -eq $s.current) { $ended = (Now) - $t; break } }
        Start-Sleep -Milliseconds 20
    }
    return $ended
}
function Hold-Cancel {
    Write-Host 'hold then cancel'
    foreach ($stage in 'investigation', 'answer') {
        $key = "cancel_after_hold_$stage"
        if (-not (Up "hold-$stage" '' @{ "FAKE_MODEL_DELAY_$stage" = '30' })) { Put-Unknown "$key.ack_ms" 'the daemon never started'; Down; continue }
        $null = Admit $QUESTION
        # the ask has reached the model (its call is logged) before the cancel
        $held = Wait-Until 30 { (St 'current.active') -eq $true -and @(Lines-Of (PP 'calls')).Count -ge 1 }
        if (-not $held) { Put-Unknown "$key.ack_ms" 'the held ask never became the current goal'; Down; continue }
        $t = Now
        $r = Ctl @('cancel') 20000
        $ack = (Now) - $t
        $ended = End-Ms '' $t
        Put "$key.ack_ms" $ack
        Put "$key.cancel_exit" $r.Rc
        Put "$key.goal_ended_ms" $ended
        Put "$key.last_outcome" $(if (St 'last_goal.outcome') { St 'last_goal.outcome' } else { 'none' })
        Down
    }
}
# Two asks with the answer held: the first runs, the second waits (state.json `queue`). cancel --id
# for the waiting one ends it as cancelled (it never reaches the model: the answer calls stay at 1);
# then cancel --id for the running one.
function Cancel-Queued {
    Write-Host 'cancel by id and while queued'
    if (-not (Up 'hold-queued' '' @{ FAKE_MODEL_DELAY_answer = '30' })) { Put-Unknown 'cancel_while_queued.ack_ms' 'the daemon never started'; Down; return }
    $rid = Admit "$QUESTION (first)"
    $null = Wait-Until 30 { (Calls-Count 'answer ') -ge 1 }
    $null = Admit "$QUESTION (second)"
    $null = Wait-Until 10 { $s = Get-State; [bool]($s -and $s.queue -and @($s.queue).Count -ge 1) }
    $s = Get-State
    $qid = ''; if ($s -and $s.queue -and @($s.queue).Count -ge 1) { $qid = [string]@($s.queue)[0].id }
    if (-not $qid -or -not $rid) { Put-Unknown 'cancel_while_queued.ack_ms' 'the second ask never waited'; Down; return }
    foreach ($step in @(@('cancel_while_queued', $qid), @('cancel_by_id', $rid))) {
        $key = $step[0]; $id = $step[1]
        $t = Now
        $r = Ctl @('cancel', '--id', $id) 20000
        $ack = (Now) - $t
        $ended = End-Ms $id $t
        Put "$key.ack_ms" $ack
        Put "$key.cancel_exit" $r.Rc
        Put "$key.goal_ended_ms" $ended
        Put "$key.last_outcome" $(if (St 'last_goal.outcome') { St 'last_goal.outcome' } else { 'none' })
        if ($key -eq 'cancel_while_queued') { Put 'cancel_while_queued.model_calls_answer' (Calls-Count 'answer ') }
    }
    Down
}

# ---- main ----------------------------------------------------------------------------------
$ok = $false
try {
    Write-Host 'baseline (Windows)'
    Neighbours
    Timings
    Open-Firefox
    Hold-Cancel
    Cancel-Queued
    # A coding-agent CLI started by anything here is a failure of its own.
    if ((Test-Path $agentCalls) -and (Read-Text $agentCalls).Trim()) {
        Write-Host "FAIL: a coding-agent CLI was started ($(@(Lines-Of $agentCalls).Count) call(s) recorded; FRIDAY_BASELINE_KEEP=1 keeps the log)"
        $script:Hermetic = $false
    }
    $lines = @($script:Rows | ForEach-Object { "$($_.Key): $($_.Value)" })
    $outDir = Split-Path -Parent $OUT
    if ($outDir) { New-Item -ItemType Directory -Force $outDir | Out-Null }
    Write-File $OUT (($lines -join "`n") + "`n")
    Write-Host "baseline written to $OUT"
    $unknown = @($script:Rows | Where-Object { $_.Value -like 'unknown*' }).Count
    $unsupported = @($script:Rows | Where-Object { $_.Value -like 'unsupported*' }).Count
    $summary = "Windows baseline: $($script:Rows.Count) numbers, $unsupported unsupported, $unknown unknown (informational, not a gate)"
    Write-Host $summary
    if ($env:GITHUB_STEP_SUMMARY) {
        $table = @("### Baseline: $summary", '', '| key | value |', '|---|---|')
        foreach ($r in $script:Rows) { $table += "| $($r.Key) | $($r.Value -replace '\|', '\|') |" }
        [IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY, (($table -join "`n") + "`n"))
    }
    if (-not $script:Hermetic) { Write-Host 'baseline: the hermetic check failed (see above)' }
    $ok = $true
}
finally {
    try { Down } catch { }
    foreach ($proc in $script:Procs) {
        try { if (-not $proc.HasExited) { Stop-Tree $proc } } catch { }
    }
    Restore-Env
    if ($env:FRIDAY_BASELINE_KEEP -ne '1') { Remove-Item $W -Recurse -Force -ErrorAction SilentlyContinue }
}
# Informational: exit 0 once it ran, unless the hermetic check failed (nothing may leave the machine).
if ($ok -and $script:Hermetic) { exit 0 } else { exit 1 }
