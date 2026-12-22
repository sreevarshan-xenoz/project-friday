# Responsiveness on Windows: "degrade, never freeze" (FRIDAY Live roadmap T2, the Windows twin of
# tests/e2e/responsive.sh; docs/roadmap/friday-live.md 19.1-19.4). The real daemon and
# friday-ctl on a private profile, the fake model as the only provider, and the same 16 scenarios:
# the owner's 8 with the provider held 30 s (FAKE_MODEL_DELAY_<stage>=30), then the controls
# (status, cancel) under 8 kinds of load. Each scenario records ONE of pass | fail | skipped |
# unsupported:
#   skipped      a tool is missing or the run cannot be made here: NOT a pass, the run fails
#   unsupported  a gap declared in the roadmap (19.1, 19.4). None is left: scenario 3 (deterministic
#                local commands without the provider) became real with I8; the recorder keeps the
#                word for a future declared gap, which the accounting below would still refuse.
# Prints "Windows N/16 pass (F fail, S skipped, U unsupported)" and a table, and exits non-zero
# unless all 16 scenarios pass. The recorder writes tab-separated lines (scenario,
# result, ms, detail) to $env:FRIDAY_RESPONSIVE_OUT (default a temp file, printed), and the table
# goes to $env:GITHUB_STEP_SUMMARY.
#
# How the Linux methods map here:
#   desktop adapter (stub hyprctl)  a stand-in Windows host on the daemon's named pipe
#                                   (\\.\pipe\friday-windows-<FRIDAY_SESSION>), a pwsh child that
#                                   speaks the host's frames; `windows.list` can hang on a release
#                                   file, `windows.media` (the acting verb) is recorded
#   player stand-in (pw-play)       none: the real `friday-ctl say` with FRIDAY_SAY_DUMP (it writes
#                                   each sentence to a file instead of an audio device) on a
#                                   copy of the installed voice folder that says the whole text
#                                   (junctions to the model, so no download); `say --stop` kills
#                                   the speaker's process tree
#   stand-in opencode               an opencode.cmd on PATH that runs a Python ACP stand-in
#   busy loops (sh)                 one Python spin loop per core, 10 s at most, stopped by pid
#   process groups (setsid)         every process is started by this script and stopped by its pid
#                                   (taskkill /T /F for its tree), with a final sweep
#   K1/K2 cargo tests (cfg(unix))   the same bursts sent to the real daemon over WebSocket
# Not run on Windows: the 5,000-event writer test, which is a unit test the Windows Rust job
# already runs (cargo test --all). Scenario 3 runs the tray's own local-answer code through
# `friday-tray.exe --local` (the same parse, gate and answer functions the ask box calls), not the ask box itself.
#
# Bounds are functional ("< 3 s" proves a control did not wait for the 30 s hold), not latency
# claims: the roadmap sets 3 s for Windows CI for a held provider (its panic row: "< 3 s Windows
# CI"); the 5 s under load is this script's own choice for a loaded runner, since the roadmap
# gives no number for load. Durations come from a Stopwatch (monotonic). Nothing waits on a fixed sleep for correctness: each wait polls a
# condition (every 20 ms) up to a hard timeout. The one fixed wait, scenario 7's 1.5 s, is a
# dwell for a negative assertion (a second desktop call must NOT start), after a positive
# barrier has said the step is at the adapter's door.
#
# Hermetic: a temp LOCALAPPDATA, APPDATA, profile and TEMP per scenario, a dead proxy set before
# any daemon starts (so a held provider cannot fall back to a hosted free tier), no real
# network, no audio, never the machine's own FRIDAY state. Stops every process it starts (by
# pid, in finally, and a final sweep). Nothing here runs `friday panic`, a lock, a power or an
# input command.
#
# Usage (Windows, PowerShell 7 only: it refuses to run on Windows PowerShell 5.1, because a
# recursive delete there follows the voice-folder junctions; needs Python for the fake model):
#   pwsh tests/e2e/responsive.ps1 [-Bin <folder with friday-daemon.exe and friday-ctl.exe>]
#     (default: the MSI's folder)
#   FRIDAY_RESPONSIVE_ONLY="4 5"   or -Only "4 5": run only those scenario numbers (ignored when
#     CI is set; a local subset needs at least one pass)
#   FRIDAY_VOICE_DIR / -VoiceDir     the installed voice (default: the machine's own, read only)
param(
    [string]$Bin = '',
    [string]$Only = $env:FRIDAY_RESPONSIVE_ONLY,
    [string]$VoiceDir = $env:FRIDAY_VOICE_DIR
)
$ErrorActionPreference = 'Stop'
# PowerShell 7 only: on Windows PowerShell 5.1 a recursive delete follows the junctions made to
# the installed voice folder, and would delete the real voice.
if ($PSVersionTable.PSVersion.Major -lt 7) {
    Write-Host 'responsive.ps1 needs PowerShell 7 (pwsh): Windows PowerShell 5.1 is refused (its recursive delete follows junctions)'
    exit 2
}
$onWin = ($env:OS -eq 'Windows_NT')
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$BOUND_MS = 3000    # a control must answer in under this while the provider is held (roadmap: < 3 s on Windows CI)
$LOADED_MS = 5000   # ...and under this on a busy CPU, or while speech is made: this script's choice for a loaded runner, not a roadmap number
$realLocal = $env:LOCALAPPDATA
if (-not $VoiceDir -and $realLocal) { $VoiceDir = Join-Path (Join-Path $realLocal 'friday') 'voice' }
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
$trayExe = Find-Bin @('friday-tray.exe')
if (-not $daemonExe -or -not $ctlExe) { Write-Host "no daemon/friday-ctl in $Bin"; exit 2 }
# `python` first: on Windows `python3` can be the Microsoft Store stub.
$pyCmd = Get-Command python, python3 -CommandType Application -ErrorAction SilentlyContinue |
    Where-Object { $_.Source -notmatch 'WindowsApps' } | Select-Object -First 1
if (-not $pyCmd) { Write-Host 'responsive.ps1 needs Python (for the fake model)'; exit 2 }
$py = $pyCmd.Source
$psExe = (Get-Process -Id $PID).Path   # this same PowerShell, for the stand-in host
# A subset run is for a local check only: in CI (CI is set) -Only is ignored, so the full gate runs.
$onlySet = @()
if ($Only -and $env:CI) { Write-Host "CI is set: ignoring -Only '$Only' (the full run and the full gate)" }
elseif ($Only) {
    $onlySet = @($Only -split '[\s,]+' | Where-Object { $_ })
    foreach ($o in $onlySet) {
        if ($o -notmatch '^\d+$' -or [int]$o -lt 1 -or [int]$o -gt 16) { Write-Host "unknown scenario number '$o' in -Only (1 to 16)"; exit 2 }
    }
}

$W = Join-Path ([IO.Path]::GetTempPath()) ('friday-resp-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $W | Out-Null
$W = (Resolve-Path $W).Path
$RESULTS = $env:FRIDAY_RESPONSIVE_OUT
if (-not $RESULTS) { $RESULTS = Join-Path $W 'results.tsv' }
[IO.File]::WriteAllText($RESULTS, '')
$script:Clock = [Diagnostics.Stopwatch]::StartNew()
function Now { [int]$script:Clock.ElapsedMilliseconds }
$script:Procs = New-Object 'System.Collections.Generic.List[object]'   # every long-lived process started: the final sweep, by handle (never a reused pid)
$script:Fails = New-Object 'System.Collections.Generic.List[string]'
$script:Why = ''
$script:Skipped = $false
$script:Detail = ''
$script:P = $null
$script:Fake = $null
$script:Daemon = $null
$script:Stub = $null
$script:Say = $null
$script:SavedEnv = @{}
$script:Busy = @()
$script:Junctions = New-Object 'System.Collections.Generic.List[string]'   # junctions into the real voice folder: unlinked before any recursive delete
$script:SubsetOk = $false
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
function Bad([string]$m) { $script:Fails.Add($m) }
function Need-Lt([string]$what, [int]$ms, [int]$bound) { if ($ms -ge $bound) { Bad "$what took $ms ms (bound $bound ms)" } }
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
function St-Is([string]$path, $want) { (St $path) -eq $want }
function Q-Len { $s = Get-State; if ($s -and $s.queue) { @($s.queue).Count } else { 0 } }
function Q-Ids { $s = Get-State; if ($s -and $s.queue) { (@($s.queue | ForEach-Object { $_.id })) -join ',' } else { '' } }
function Calls-Count([string]$prefix) {
    @((Read-Text (PP 'calls')) -split "`n" | Where-Object { $_ -like "$prefix*" }).Count
}
function Held-At([string]$stage, [int]$n) { (Calls-Count "$stage ") -ge $n }   # the fake model has the stage's call: the barrier, no sleep
function Ended([string]$id) { St-Is 'last_goal.id' $id }
function Lines-Of([string]$path) { @((Read-Text $path) -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }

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
# Unlink every junction made into the installed voice folder (never recursing into it), so a
# later recursive delete of the work folder cannot reach the real voice.
function Remove-Junctions {
    foreach ($j in @($script:Junctions)) {
        try {
            if (Test-Path -LiteralPath $j) { [IO.Directory]::Delete($j, $false) }
        } catch {
            try { & cmd.exe /c rmdir "`"$j`"" 2>$null | Out-Null } catch { }
        }
        if (-not (Test-Path -LiteralPath $j)) { [void]$script:Junctions.Remove($j) }   # one that is still there stays listed
    }
}
# Stop a process and its children by pid (taskkill /T on Windows), never by name.
function Stop-Tree($proc) {
    if (-not $proc) { return }
    try {
        if ($onWin) {
            & taskkill.exe /T /F /PID $proc.Id 2>$null | Out-Null
        } else {
            Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue
        }
        $null = $proc.WaitForExit(10000)
    } catch { }
}
function Alive($proc) { if (-not $proc) { return $false }; try { $proc.Refresh(); return (-not $proc.HasExited) } catch { return $false } }

# ---- the recorder: one line per scenario, then the summary -------------------------------
function Record([string]$name, [string]$result, [int]$ms, [string]$detail) {
    $line = ($name, $result, "$ms", ($detail -replace "[\t\r\n]+", ' ')) -join "`t"
    [IO.File]::AppendAllText($RESULTS, $line + "`n")
}
# Run <number> <name> <function>: the function may call Skip "why", and calls Bad "..." for each
# thing that is wrong; it may set $script:Detail.
function Skip([string]$why) { $script:Skipped = $true; $script:Why = $why }
function Run-One([int]$num, [string]$name, [string]$fn) {
    if ($onlySet.Count -gt 0 -and ($onlySet -notcontains "$num")) { return }
    $script:Fails.Clear(); $script:Why = ''; $script:Skipped = $false; $script:Detail = ''
    $t = Now
    try { & $fn | Out-Null } catch { Bad "the scenario broke: $($_.Exception.Message)" }
    try { Down } catch { Bad "cleanup broke: $($_.Exception.Message)" }
    if ($script:Skipped) { $result = 'skipped'; $detail = $script:Why }
    elseif ($script:Fails.Count -gt 0) { $result = 'fail'; $detail = (($script:Fails | ForEach-Object { $_ }) -join '; ') }
    else { $result = 'pass'; $detail = $script:Detail }
    $ms = (Now) - $t
    Record "$num-$name" $result $ms $detail
    Write-Host ('  {0,-7} {1}-{2} ({3} ms) {4}' -f $result, $num, $name, $ms, $detail)
}

# ---- the stand-in Windows host (the desktop adapter's other end) ---------------------------
# One request per connection, as the real host does: the daemon opens the pipe, sends one frame,
# reads one frame. Every request is appended to <dir>\calls (its action, and the command of a
# media request); `windows.list` (the first desktop step) logs begin/end lines to <dir>\seq and,
# with Hang, stays until <dir>\release exists (60 s at most); `windows.media`, the acting verb,
# touches <dir>\acted.
$stubHost = @'
param([string]$PipeName, [string]$Dir, [string]$Hang)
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
        $extra = ''
        if ($action -eq 'windows.media') { $extra = ' ' + [string]$req.message.payload.command }
        Log 'calls' ($action + $extra)
        $output = '{}'
        if ($action -eq 'windows.list') {
            Log 'seq' "begin $PID"
            [IO.File]::WriteAllText((Join-Path $Dir 'started'), 'x')
            if ($Hang -eq '1') {
                $end = (Get-Date).AddSeconds(60)
                while (-not (Test-Path (Join-Path $Dir 'release')) -and (Get-Date) -lt $end) { Start-Sleep -Milliseconds 50 }
            }
            Log 'seq' "end $PID"
            $output = '[]'
        } elseif ($action -eq 'windows.media') {
            [IO.File]::WriteAllText((Join-Path $Dir 'acted'), 'x')
        }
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

# ---- one daemon and one fake model per scenario ------------------------------------------
# A player that plays nothing does not exist here: speech scenarios use FRIDAY_SAY_DUMP.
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
Write-File (Join-Path $W 'stubhost.ps1') $stubHost

# Up <name> [mode] [env]: the fake model and the daemon in $W\<name>. mode: '' | desk (a stand-in
# host) | hang (a stand-in host whose window list hangs) ; -Agent adds a stand-in opencode.
function Up([string]$name, [string]$mode = '', [hashtable]$envs = @{}, [switch]$Agent) {
    $P = Join-Path $W $name
    foreach ($d in 'home', 'local', 'roaming', 'tmp', 'bin', 'run') { New-Item -ItemType Directory -Force (Join-Path $P $d) | Out-Null }
    $script:P = $P
    $port = Get-FreePort
    # No key, token or route from the machine reaches either process (restored in Down).
    foreach ($e in @(Get-ChildItem Env:)) {
        if ($e.Name -match '(_API_KEY|_TOKEN|_SECRET|_PASSWORD)$|^(FRIDAY_AGENT_CLIS|FRIDAY_PREFER_ACCOUNTS|COPILOT_CLI_ENABLED|OPENAI_BASE_URL|ANTHROPIC_BASE_URL)$|^XDG_|^FAKE_MODEL_|^OPENCODE_CONFIG|^LLAMACPP_|^OLLAMA_|^FRIDAY_(STATE|CONFIG|MEMORY|LISTEN|SESSION|VOICE|SAY|EGRESS|PRIVATE|AGENTS|GOAL_QUEUE|PROVIDER|MODEL|AUTONOMY|FEATURES|OLLAMA|OPENCODE)') {
            Set-Env $e.Name $null
        }
    }
    $dead = 'http://127.0.0.1:9'
    $base = @{
        FRIDAY_STATE_FILE = (Join-Path $P 'state.json'); FRIDAY_MEMORY_DIR = (Join-Path $P 'memory')
        FRIDAY_LISTEN = '127.0.0.1:0'; FRIDAY_OPENCODE_CLI = 'off'
        LLAMACPP_ENABLED = '1'; LLAMACPP_BASE_URL = "http://127.0.0.1:$port/v1"
        HTTP_PROXY = $dead; HTTPS_PROXY = $dead; ALL_PROXY = $dead; NO_PROXY = '127.0.0.1,localhost'
        HOME = (Join-Path $P 'home'); FRIDAY_SESSION = ('resp-' + $PID + '-' + $name)
        FAKE_MODEL_PORT = "$port"; FAKE_MODEL_PAUSE = '0'; FAKE_MODEL_CALL_LOG = (Join-Path $P 'calls')
    }
    if ($onWin) {
        $base.USERPROFILE = (Join-Path $P 'home'); $base.LOCALAPPDATA = (Join-Path $P 'local'); $base.APPDATA = (Join-Path $P 'roaming')
        $base.TEMP = (Join-Path $P 'tmp'); $base.TMP = (Join-Path $P 'tmp')
    } else {
        $base.XDG_CONFIG_HOME = (Join-Path $P 'home/config'); $base.XDG_RUNTIME_DIR = (Join-Path $P 'run')
    }
    foreach ($k in $base.Keys) { Set-Env $k $base[$k] }
    # Lower-case twins (a different variable on Linux, the same one on Windows).
    foreach ($k in 'http_proxy', 'https_proxy', 'all_proxy') { Set-Env $k $dead }
    Set-Env 'no_proxy' '127.0.0.1,localhost'
    $binDir = Join-Path $P 'bin'
    $sep = [IO.Path]::PathSeparator
    Set-Env 'PATH' ($binDir + $sep + $nobin + $sep + [Environment]::GetEnvironmentVariable('PATH'))
    if ($Agent) {
        New-Item -ItemType Directory -Force (Join-Path $P 'agent'), (Join-Path $P 'home/work') | Out-Null
        Write-File (Join-Path $binDir 'opencode.py') $agentPy
        if ($onWin) {
            Write-File (Join-Path $binDir 'opencode.cmd') ("@echo off`r`n`"$py`" `"%~dp0opencode.py`" %*`r`n")
        } else {
            Write-File (Join-Path $binDir 'opencode') "#!/bin/sh`nexec `"$py`" `"$binDir/opencode.py`" `"`$@`"`n"
            & chmod +x (Join-Path $binDir 'opencode')
        }
        Set-Env 'FAKE_AGENT_DIR' (Join-Path $P 'agent')
    }
    foreach ($k in $envs.Keys) { Set-Env $k ([string]$envs[$k]) }

    # The stand-in host, when the scenario touches the desktop.
    if ($mode -eq 'desk' -or $mode -eq 'hang') {
        $hang = '0'; if ($mode -eq 'hang') { $hang = '1' }
        $pipeName = 'friday-windows-' + [Environment]::GetEnvironmentVariable('FRIDAY_SESSION')
        $script:Stub = Start-Proc $psExe @('-NoProfile', '-File', (Q (Join-Path $W 'stubhost.ps1')), '-PipeName', $pipeName, '-Dir', (Q $binDir), '-Hang', $hang) (Join-Path $P 'stub')
    }
    $script:Fake = Start-Proc $py @((Q (Join-Path $repo 'tests/e2e/fake_model.py')), (Q (Join-Path $P 'port')), (Q (Join-Path $P 'model.log'))) (Join-Path $P 'fake')
    # Up to 90 s: Python can take a long time to start on a cold Windows runner.
    if (-not (Wait-Until 90 { (Read-Text (PP 'port')).Trim() -eq "$port" })) { Bad 'the fake model never started'; return $false }
    if ($script:Stub -and -not (Wait-Until 60 { Test-Path (Join-Path $binDir 'listening') })) { Bad 'the stand-in host never started'; return $false }
    $script:Daemon = Start-Proc $daemonExe @() (Join-Path $P 'daemon')
    if (-not (Wait-Until 90 { (St 'status') -eq 'running' })) { Bad 'the daemon never reported running'; return $false }
    return $true
}
# Down: stop what Up started (by pid), release any held stand-in, and check nothing left the machine.
function Down {
    if (-not $script:P) { return }
    $P = $script:P
    foreach ($f in (Join-Path $P 'bin/release'), (Join-Path $P 'agent/release')) {
        if (Test-Path (Split-Path -Parent $f)) { try { Write-File $f 'x' } catch { } }
    }
    foreach ($b in $script:Busy) { Stop-Tree $b }
    $script:Busy = @()
    foreach ($proc in $script:Say, $script:Daemon, $script:Fake, $script:Stub) { Stop-Tree $proc }
    $script:Say = $null; $script:Daemon = $null; $script:Fake = $null; $script:Stub = $null
    # Anything still running from this scenario's folder (the stand-in agent's Python, say).
    if ($onWin) {
        try {
            Get-CimInstance Win32_Process -ErrorAction SilentlyContinue |
                Where-Object { $_.CommandLine -and $_.CommandLine.IndexOf($P, [StringComparison]::OrdinalIgnoreCase) -ge 0 -and $_.ProcessId -ne $PID } |
                ForEach-Object { & taskkill.exe /T /F /PID $_.ProcessId 2>$null | Out-Null }
        } catch { }
    }
    Remove-Junctions
    $eg = Join-Path $P 'egress.jsonl'
    if (Test-Path $eg) {
        foreach ($line in (Lines-Of $eg)) {
            $j = $null; try { $j = $line | ConvertFrom-Json } catch { Bad 'egress.jsonl could not be read'; break }
            if ($j.local -ne $true -and $j.outcome -eq 'ok') { Bad 'a request to a hosted provider succeeded (nothing may leave this machine)'; break }
        }
    }
    # What a failed scenario's stack logged (the tails of its daemon and fake-model logs).
    if ($script:Fails.Count -gt 0) {
        Write-Host "---- diagnostics: a failed scenario's stack ($(Split-Path -Leaf $P))"
        foreach ($f in 'daemon.out', 'daemon.err', 'fake.err', 'stub.err', 'bin/errors', 'say.err') {
            $p2 = Join-Path $P $f
            if (Test-Path $p2) { Write-Host "-- $f"; Lines-Of $p2 | Select-Object -Last 12 | ForEach-Object { Write-Host "   $_" } }
        }
    }
    Restore-Env
    $script:P = $null
}

# Ctl <args>: friday-ctl on the private profile; the exit code, both streams and the milliseconds.
function Ctl([string[]]$argv, [int]$timeoutMs = 30000) {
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
        # Never leave friday-ctl running, on a timeout or an exception.
        if (-not $done) { Stop-Tree $p; $null = $p.WaitForExit(5000) }
    }
    $ms = (Now) - $t
    $rc = -1; $out = ''; $err = ''
    if ($done) { $null = $p.WaitForExit(); $rc = $p.ExitCode; $out = $o.Result; $err = $e.Result }
    return [pscustomobject]@{ Rc = $rc; Out = $out; Err = $err; Ms = $ms; TimedOut = (-not $done) }
}
function Json-Of([string]$text) { try { return ($text | ConvertFrom-Json) } catch { return $null } }

# Admit <text>: ask it like `friday-ctl goal`; sets Adm (running | queued | busy) and Rid.
function Admit([string]$text) {
    $r = Ctl @('goal', $text)
    $script:AdmMs = $r.Ms; $script:AdmRc = $r.Rc; $script:Adm = ''; $script:Rid = ''
    $j = Json-Of $r.Out
    if ($j) {
        if ($j.admission) { $script:Adm = [string]$j.admission }
        if ($j.request_id) { $script:Rid = [string]$j.request_id }
    }
    if (-not $script:Adm -and ("$($r.Out) $($r.Err)" -match 'busy')) { $script:Adm = 'busy' }
}
# Cancel-ById <id>: the cancel and the goal's terminal state; sets AckMs and EndMs.
function Cancel-ById([string]$id) {
    $t = Now
    $r = Ctl @('cancel', '--id', $id)
    if ($r.Rc -ne 0) { Bad "cancel --id $id failed: $(("$($r.Out) $($r.Err)").Trim())" }
    $script:AckMs = (Now) - $t
    if (-not (Wait-Until 10 { Ended $id })) { Bad 'the cancelled goal never reached a terminal state' }
    $script:EndMs = (Now) - $t
}
# Hold-Goal <stage> <text>: asks it and waits for the fake model to hold its call.
function Hold-Goal([string]$stage, [string]$text) {
    Admit $text
    if ($script:Adm -ne 'running') { Bad "the goal was not admitted as running ($($script:Adm))"; return $false }
    if (-not (Wait-Until 30 { Held-At $stage 1 })) { Bad "the goal never reached the held $stage call"; return $false }
    return $true
}
# Controls-During <label> <bound ms>: with a goal held ($Rid), the controls still answer: status
# (system-info) and cancel (the goal reaches `cancelled`). The third, a local command, is
# scenario 3. Sets Detail.
function Controls-During([string]$label, [int]$bound) {
    $r = Ctl @('system-info')
    if ($r.Rc -ne 0) { Bad "${label}: system-info failed: $(("$($r.Out) $($r.Err)").Trim())" }
    $statusMs = $r.Ms
    Need-Lt "${label}: status" $statusMs $bound
    Cancel-ById $script:Rid
    Need-Lt "${label}: cancel acknowledged" $script:AckMs $bound
    Need-Lt "${label}: cancel to a terminal state" $script:EndMs $bound
    if ((St 'last_goal.outcome') -ne 'cancelled') { Bad "${label}: the goal ended $(St 'last_goal.outcome'), not cancelled" }
    $script:Detail = "status $statusMs ms, cancel $($script:AckMs) ms (terminal $($script:EndMs) ms); local command: not tested here (scenario 3)"
}

# ---- speech: the installed voice, on a copy of its folder that says the whole text ---------
function Voice-Ready {
    $m = if ($VoiceDir) { Join-Path $VoiceDir 'model' } else { '' }
    if (-not $VoiceDir -or -not (Test-Path $m -PathType Container)) {
        Skip "no installed voice (FRIDAY_VOICE_DIR / -VoiceDir unset or empty; friday-ctl say --setup tinyvoca installs one)"
        return $false
    }
    if (-not $onWin) { Skip 'the speech scenarios use the Windows speaker (a junctioned voice folder, FRIDAY_SAY_DUMP)'; return $false }
    return $true
}
function Prepare-Voice {
    $v = Join-Path $script:P 'voice'
    New-Item -ItemType Directory -Force $v | Out-Null
    foreach ($item in Get-ChildItem $VoiceDir -Force) {
        if ($item.Name -eq 'settings.json') { continue }
        if ($item.PSIsContainer) {
            $j = Join-Path $v $item.Name
            New-Item -ItemType Junction -Path $j -Target $item.FullName | Out-Null
            $script:Junctions.Add($j)
        }
        else { Copy-Item $item.FullName (Join-Path $v $item.Name) }
    }
    $settings = [pscustomobject]@{}
    $real = Join-Path $VoiceDir 'settings.json'
    if (Test-Path $real) { try { $settings = (Get-Content $real -Raw) | ConvertFrom-Json } catch { } }
    if ($null -eq $settings -or $settings -isnot [pscustomobject]) { $settings = [pscustomobject]@{} }
    $settings | Add-Member -NotePropertyName length -NotePropertyValue 'detailed' -Force
    Write-File (Join-Path $v 'settings.json') ($settings | ConvertTo-Json -Depth 8)
    $dump = Join-Path $script:P 'dump'
    New-Item -ItemType Directory -Force $dump | Out-Null
    Set-Env 'FRIDAY_VOICE_DIR' $v
    Set-Env 'FRIDAY_SAY_DUMP' $dump
    return $dump
}
$SENTENCES = 'This is a long sentence that FRIDAY reads aloud for a test.', 'Here is another one to keep it going for a while.',
    'And a third one, so that playback lasts long enough to be stopped.', 'A fourth, with a few more words in it.',
    'And a fifth, just to be sure.'
$LONG_TEXT = ((1..10 | ForEach-Object { $SENTENCES }) -join ' ')
# Start-Speech: the real `friday-ctl say`, its sentences written to a folder instead of a
# speaker; waits until the first one is made (the speaker is mid-speech).
function Start-Speech([string]$dump) {
    $script:Say = Start-Proc $ctlExe @('say', (Q $LONG_TEXT)) (PP 'say')
    $ok = Wait-Until 90 { (@(Get-ChildItem $dump -Filter *.wav -ErrorAction SilentlyContinue).Count -ge 1) -or -not (Alive $script:Say) }
    if (-not $ok -or @(Get-ChildItem $dump -Filter *.wav -ErrorAction SilentlyContinue).Count -lt 1) {
        Bad "the speech never started: $((Lines-Of (PP 'say.err') | Select-Object -First 2) -join ' ')"
        return $false
    }
    return $true
}
# Stop-Speech <bound ms> <dump>: friday-ctl say --stop; the speaker's process ends, mid-speech.
function Stop-Speech([int]$bound, [string]$dump) {
    if (-not (Alive $script:Say)) { Bad 'the speech had ended before it was stopped (the test could not catch it speaking)'; return }
    $t = Now
    $r = Ctl @('say', '--stop')
    if ($r.Rc -ne 0) { Bad "say --stop failed: $(("$($r.Out) $($r.Err)").Trim())" }
    $script:StopMs = (Now) - $t
    $say = $script:Say
    if (-not (Wait-Until 10 { -not (Alive $say) })) { Bad 'the speaker was still running after say --stop' }
    $script:EndSpeechMs = (Now) - $t
    Need-Lt 'say --stop' $script:StopMs $bound
    Need-Lt 'speech ended after say --stop' $script:EndSpeechMs $bound
    $made = @(Get-ChildItem $dump -Filter *.wav -ErrorAction SilentlyContinue).Count
    $total = @($LONG_TEXT -split '(?<=[.!?])\s+').Count
    if ($made -ge $total) { Bad "the speech made all $made sentences: it was not stopped" }
    $script:Made = "$made of $total sentences"
}

# =========================================================================================
# 19.1: the owner's 8 scenarios, the provider held 30 s
# =========================================================================================

# 1. panic and cancel: a cancel (and so what panic does to the goal in flight; the panic switch
# itself is the tray's, never run here) ends a goal held at the investigation, a desktop step and
# the answer, at once.
function S01 {
    $out = @()
    foreach ($stage in 'investigation', 'step', 'answer') {
        $goal = 'What does the Rust error E0308 mean?'; $mode = ''
        if ($stage -eq 'step') { $mode = 'desk'; $goal = 'open Firefox' }
        if (-not (Up "s01-$stage" $mode @{ "FAKE_MODEL_DELAY_$stage" = '30' })) { Down; continue }
        if (-not (Hold-Goal $stage $goal)) { Down; continue }
        Cancel-ById $script:Rid
        Need-Lt "held at ${stage}: cancel acknowledged" $script:AckMs $BOUND_MS
        Need-Lt "held at ${stage}: cancel to a terminal state" $script:EndMs $BOUND_MS
        if ((St 'last_goal.outcome') -ne 'cancelled') { Bad "held at ${stage}: ended $(St 'last_goal.outcome'), not cancelled" }
        $out += "$stage $($script:AckMs)/$($script:EndMs) ms"
        Down
    }
    $script:Detail = 'cancel ack/terminal: ' + ($out -join ', ')
}

# 2. stop speech: friday-ctl say --stop ends a speaker while the provider is held.
function S02 {
    if (-not (Voice-Ready)) { return }
    if (-not (Up 's02' '' @{ FAKE_MODEL_DELAY_answer = '30' })) { return }
    if (-not (Hold-Goal 'answer' 'What does the Rust error E0308 mean?')) { return }
    $dump = Prepare-Voice
    if (-not (Start-Speech $dump)) { return }
    Stop-Speech $LOADED_MS $dump
    $script:Detail = "say --stop $($script:StopMs) ms, speaker gone $($script:EndSpeechMs) ms, $($script:Made) made (real friday-ctl say, sentences to a folder)"
}

# 3. independent deterministic commands (I8): while the provider is held 30 s, the tray's local answers
# come at once, make no model call and leave the held goal alone; panic stops them and a switch that is
# off sends the phrase on to the model; a question that is not a local one is left alone.
# Driven through `friday-tray.exe --local <words> <file>`: the tray's own parse, gate and answer code
# (LocalCommands.TryFor: the same Parse, Gate and answer functions its ask box calls) with no window, on this scenario's own FRIDAY
# folders (FRIDAY_STATE_DIR and FRIDAY_CONFIG_DIR: Windows' known-folder calls ignore LOCALAPPDATA).
# It does NOT drive the ask box itself (AskAsync, the answer window, the in-flight ask): no UI automation.
# AskRunTests (windows-tray/FridayTray.Tests) test the rule that Win+Y, the pet, the wake word, the box and a
# local answer leave a running ask alone (AskRun), not the real Win+Y wiring in TrayContext: that wiring is
# only read and reviewed, and owed to the hardware pass. This scenario does not cover it either.
function Tray-Local([string]$words) {
    $out = Join-Path $script:P 'local.out'
    Remove-Item $out -Force -ErrorAction SilentlyContinue
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $trayExe
    $psi.Arguments = (Join-Args @('--local', $words, $out))
    $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.EnvironmentVariables['FRIDAY_STATE_DIR'] = (Join-Path (Join-Path $script:P 'local') 'friday')
    $psi.EnvironmentVariables['FRIDAY_CONFIG_DIR'] = (Join-Path (Join-Path $script:P 'roaming') 'friday')
    $t = Now
    $p = [Diagnostics.Process]::Start($psi)
    $done = $false
    try { $done = $p.WaitForExit(20000) } finally { if (-not $done) { Stop-Tree $p; $null = $p.WaitForExit(5000) } }
    $ms = (Now) - $t
    $text = if (Test-Path $out) { (Read-Text $out) -split "`n", 2 } else { @('', '') }
    return [pscustomobject]@{ Rc = $(if ($done) { $p.ExitCode } else { -1 }); Ms = $ms; Answer = ([string]$text[1]).Trim() }
}
function S03 {
    if (-not $trayExe) { Skip "no friday-tray.exe in $Bin (scenario 3 runs its local answers)"; return }
    if (-not (Up 's03' '' @{ FAKE_MODEL_DELAY_answer = '30' })) { return }
    if (-not (Hold-Goal 'answer' 'What does the Rust error E0308 mean?')) { return }
    $state = Join-Path (Join-Path $script:P 'local') 'friday'
    $config = Join-Path (Join-Path $script:P 'roaming') 'friday'
    New-Item -ItemType Directory -Force $state, $config | Out-Null
    # The held goal is a model call the log saw: an extra call would show in the same log.
    $modelCalls = { (Lines-Of (PP 'calls')).Count }
    $before = & $modelCalls
    if ($before -lt 1) { Bad 'the fake model has no call on record (the call count cannot see a call)'; return }
    $worst = 0
    foreach ($case in @(@('what time is it', '^It''s \d'), @('what is today''s date', '^Today is '), @('what is 12 * 7', '^12 \* 7 = 84$'))) {
        $r = Tray-Local $case[0]
        if ($r.Rc -ne 0 -or $r.Answer -notmatch $case[1]) { Bad "'$($case[0])' was not answered locally (exit $($r.Rc), '$($r.Answer)')" }
        Need-Lt "'$($case[0])'" $r.Ms $BOUND_MS
        if ($r.Ms -gt $worst) { $worst = $r.Ms }
    }
    # Not local questions: left to the model (exit 1), nothing answered here.
    foreach ($q in 'what is the capital of France', 'what time is the meeting', '1,5 + 2,5') {
        $r = Tray-Local $q
        if ($r.Rc -ne 1) { Bad "'$q' was answered locally (exit $($r.Rc), '$($r.Answer)')" }
    }
    # The switch off (this scenario's own friday.env): the phrase goes to the model path, not answered.
    $envFile = Join-Path $config 'friday.env'
    Write-File $envFile "FRIDAY_FEATURES_OFF=instant-answers`n"
    $r = Tray-Local 'what time is it'
    if ($r.Rc -ne 1) { Bad "with instant-answers off the time was still answered locally (exit $($r.Rc), '$($r.Answer)')" }
    Remove-Item $envFile -Force
    # Panic on (this scenario's own panic marker): no local answer at all.
    $marker = Join-Path $state 'panic'
    Write-File $marker ''
    $r = Tray-Local 'what time is it'
    if ($r.Rc -ne 4) { Bad "with panic on the time was answered (exit $($r.Rc), '$($r.Answer)')" }
    Remove-Item $marker -Force
    # Back to normal: the same phrase answers again (the checks above did not leave a switch behind).
    $r = Tray-Local 'what time is it'
    if ($r.Rc -ne 0) { Bad "after panic and the switch were cleared the time was not answered (exit $($r.Rc))" }
    if ((& $modelCalls) -ne $before) { Bad "the local answers made model call(s): $before -> $(& $modelCalls)" }
    if (-not (St-Is 'current.active' $true)) { Bad 'the held goal was disturbed' }
    $script:Detail = "time, date and a sum from the tray's local code in at most $worst ms; not-local phrases, switch off and panic honoured; 0 model calls; the held goal untouched (the ask box itself is not driven)"
}

# Fill-Queue: 1 held + 4 queued. $script:Ids[0] runs, [1..4] wait; the sixth is busy.
function Fill-Queue([string]$name) {
    $script:Ids = @()
    if (-not (Up $name '' @{ FAKE_MODEL_DELAY_answer = '30' })) { return $false }
    if (-not (Hold-Goal 'answer' 'What does the Rust error E0308 mean? (ask 1)')) { return $false }
    $script:Ids += $script:Rid
    foreach ($n in 2..5) {
        Admit "What does the Rust error E0308 mean? (ask $n)"
        if ($script:Adm -ne 'queued') { Bad "ask $n was $($script:Adm), not queued"; return $false }
        Need-Lt "ask $n admitted" $script:AdmMs $BOUND_MS
        $script:Ids += $script:Rid
    }
    return $true
}
# 4. a new goal gets queued or busy: 1 running + 4 waiting (FRIDAY_GOAL_QUEUE default), the 6th is busy.
function S04 {
    if (-not (Fill-Queue 's04')) { return }
    Admit 'What does the Rust error E0308 mean? (ask 6)'
    if ($script:Adm -ne 'busy' -or $script:AdmRc -eq 0) { Bad "the 6th ask was '$($script:Adm)' (exit $($script:AdmRc)), not busy" }
    Need-Lt 'the busy answer' $script:AdmMs $BOUND_MS
    if (-not (Wait-Until 10 { (Q-Len) -eq 4 })) { Bad 'state.json queue is not 4 long' }
    $script:Detail = "1 running + 4 queued + busy (answered in $($script:AdmMs) ms)"
}

# 5. queued goals cancel: the one at position 2 ends cancelled without starting; the rest are unaffected.
function S05 {
    if (-not (Fill-Queue 's05')) { return }
    $ids = $script:Ids
    Cancel-ById $ids[2]
    Need-Lt 'queued cancel acknowledged' $script:AckMs $BOUND_MS
    Need-Lt 'queued cancel to a terminal state' $script:EndMs $BOUND_MS
    if ((St 'last_goal.outcome') -ne 'cancelled') { Bad "position 2 ended $(St 'last_goal.outcome')" }
    if ($null -ne (St 'last_goal.started_ms')) { Bad 'the cancelled queued ask had started' }
    if ((St 'current.id') -ne $ids[0]) { Bad 'the running goal changed' }
    $want = ($ids[1], $ids[3], $ids[4]) -join ','
    if (-not (Wait-Until 10 { (Q-Ids) -eq $want })) { Bad "the queue is not the other three, in order ($(Q-Ids))" }
    # ...and when the running one is cancelled, the next one in line starts.
    Cancel-ById $ids[0]
    $next = $ids[1]
    if (-not (Wait-Until 10 { (St 'current.id') -eq $next })) { Bad "after the running goal's cancel the next ask did not start" }
    $script:Detail = "position 2 cancelled in $($script:AckMs) ms; the other three kept their places"
}

# 6. a late response cannot authorise an obsolete action: the model's reply to a cancelled step
# arrives after the cancel; the desktop adapter is never asked to act. A control run with no
# cancel proves the stand-in host would have recorded the action.
function S06 {
    if (-not (Up 's06-control' 'desk')) { return }
    Admit 'pause the music'
    $rid = $script:Rid
    if (-not (Wait-Until 30 { Ended $rid })) { Bad 'the control run never ended' }
    if (-not (Test-Path (PP 'bin/acted'))) { Bad 'control: the stand-in host recorded no media action (the rig cannot see an action)' }
    Down
    if (-not (Up 's06' 'desk' @{ FAKE_MODEL_DELAY_step = '8' })) { return }
    if (-not (Hold-Goal 'step' 'pause the music')) { return }
    $doneAt = (Now) + 8500   # the held reply is released 8 s after its call arrived
    Cancel-ById $script:Rid
    Need-Lt 'cancel acknowledged' $script:AckMs $BOUND_MS
    if ((St 'last_goal.outcome') -ne 'cancelled') { Bad "ended $(St 'last_goal.outcome'), not cancelled" }
    while ((Now) -lt $doneAt) { Start-Sleep -Milliseconds 50 }
    if (Test-Path (PP 'bin/acted')) { Bad "the late reply acted: $((Lines-Of (PP 'bin/calls') | Where-Object { $_ -like 'windows.media*' }) -join ', ')" }
    $script:Detail = 'reply released after the cancel: 0 adapter actions (control run: 1 media action recorded)'
}

# 7. conflicting desktop operations never run at once: a cancelled goal's desktop call is still
# hanging (`terminating`), and the next goal's desktop step waits for it (or is refused): the
# adapter log never shows two calls at once.
function S07 {
    if (-not (Up 's07' 'hang')) { return }
    Admit 'open Firefox'; $a = $script:Rid
    if (-not (Wait-Until 30 { Test-Path (PP 'bin/started') })) { Bad 'the desktop call never started'; return }
    Cancel-ById $a
    Need-Lt 'cancel acknowledged' $script:AckMs $BOUND_MS
    if ((St 'last_goal.cancel') -ne 'terminating') { Bad "the cancelled goal says $(St 'last_goal.cancel'), not terminating" }
    Admit 'open Firefox'; $b = $script:Rid
    if ($script:Adm -ne 'running') { Bad "the next goal was $($script:Adm)" }
    # Its model reply for the desktop step has arrived (the fake model answers at once): the step
    # is at the adapter's door. Give it a moment: a second call must still not start.
    if (-not (Wait-Until 30 { Held-At 'step' 2 })) { Bad 'the next goal never reached its desktop step' }
    Start-Sleep -Milliseconds 1500
    $seq = Lines-Of (PP 'bin/seq')
    $begins = @($seq | Where-Object { $_ -like 'begin*' }).Count; $ends = @($seq | Where-Object { $_ -like 'end*' }).Count
    if (-not ($begins -eq 1 -and $ends -eq 0)) { Bad "while the first call hung, the adapter log shows $begins begin(s) and $ends end(s)" }
    if ((St 'current.id') -ne $b) { Bad "the next goal is not the one waiting: $(St 'current.id')" }
    Write-File (PP 'bin/release') 'x'    # the first call returns: the desktop is released
    if (-not (Wait-Until 30 { Ended $b })) { Bad 'the next goal never ended after the release' }
    # Never two at once: begin and end alternate.
    $open = $false; $overlap = $false
    foreach ($l in (Lines-Of (PP 'bin/seq'))) {
        if ($l -like 'begin*') { if ($open) { $overlap = $true }; $open = $true } else { $open = $false }
    }
    $log = ((Lines-Of (PP 'bin/seq')) | ForEach-Object { ($_ -split ' ')[0] }) -join ' '
    if ($overlap) { Bad "the adapter log interleaves: $log" }
    if ($log -ne 'begin end begin end') { Bad "the adapter log should be exactly 'begin end begin end', not '$log'" }
    $script:Detail = "2nd desktop call waited for the 1st to return (adapter log: $log)"
}

# 8. human takeover is authoritative: a pause during a held desktop step is acknowledged at once,
# the goal ends paused, and the step the model answers later is never run.
function S08 {
    if (-not (Up 's08' 'desk' @{ FAKE_MODEL_DELAY_step = '8' })) { return }
    if (-not (Hold-Goal 'step' 'pause the music')) { return }
    $t = Now
    $r = Ctl @('pause', '--id', $script:Rid)
    if ($r.Rc -ne 0) { Bad "pause failed: $(("$($r.Out) $($r.Err)").Trim())" }
    $ackMs = (Now) - $t
    Need-Lt 'pause acknowledged' $ackMs $BOUND_MS
    $j = Json-Of $r.Out
    if (-not $j -or $j.pause -ne 'acknowledged') { Bad "pause said: $(("$($r.Out)").Trim())" }
    # It takes effect at the next boundary: when the held model call returns (8 s here, 15 s at most).
    if (-not (Wait-Until 30 { (St 'current.phase') -eq 'paused' })) { Bad "the goal never reached paused (phase $(St 'current.phase'))" }
    $pausedMs = (Now) - $t
    if (Test-Path (PP 'bin/acted')) { Bad 'the desktop acted after the pause' }
    $script:Detail = "pause acknowledged in $ackMs ms; goal paused after $pausedMs ms (at the held reply); 0 adapter actions"
}

# =========================================================================================
# 19.2: under load, the controls still answer: degrade, never freeze
# =========================================================================================

# 9. slow provider: the answer held 30 s.
function S09 {
    if (-not (Up 's09' '' @{ FAKE_MODEL_DELAY_answer = '30' })) { return }
    if (-not (Hold-Goal 'answer' 'What does the Rust error E0308 mean?')) { return }
    Controls-During 'slow provider' $BOUND_MS
}

# The stand-in opencode: an ACP agent, as the supervisor drives it. It keeps a run open and
# streams steps until <dir>\release exists (60 s at most).
$agentPy = @'
import json, os, sys, time
base = os.environ["FAKE_AGENT_DIR"]
def send(o):
    sys.stdout.write(json.dumps(o) + "\n")
    sys.stdout.flush()
def update(u):
    send({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "fake", "update": u}})
for line in sys.stdin:
    m = json.loads(line)
    method, mid = m.get("method"), m.get("id")
    if method == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": 1, "agentCapabilities": {}}})
    elif method == "session/new":
        send({"jsonrpc": "2.0", "id": mid, "result": {"sessionId": "fake"}})
    elif method == "session/prompt":
        open(os.path.join(base, "started"), "w").close()
        end, n = time.time() + 60, 0
        while time.time() < end and not os.path.exists(os.path.join(base, "release")):
            n += 1
            update({"sessionUpdate": "tool_call", "toolCallId": "t%d" % n, "title": "Read file", "kind": "read", "status": "pending"})
            update({"sessionUpdate": "tool_call_update", "toolCallId": "t%d" % n, "status": "completed"})
            time.sleep(0.05)
        send({"jsonrpc": "2.0", "id": mid, "result": {"stopReason": "end_turn"}})
'@
# 10. an active coding agent: a stand-in opencode keeps a run open and streams steps; with the run
# active, a held goal's controls still answer.
function S10 {
    if (-not (Up 's10' 'desk' @{ FAKE_MODEL_DELAY_step = '30' } -Agent)) { return }
    # Inside the profile's home folder: the supervisor refuses a folder under C:\Users that is not under home.
    $work = (PP 'home/work') -replace '\\', '/'
    Admit "have opencode fix the tests in $work"
    if ($script:Adm -ne 'running') { Bad "the agent goal was $($script:Adm)"; return }
    $a = $script:Rid
    if (-not (Wait-Until 30 { Ended $a })) { Bad 'the agent goal never ended' }
    if ((St 'last_goal.outcome') -ne 'completed') { Bad "the agent goal ended $(St 'last_goal.outcome'): $(St 'last_goal.error')"; return }
    if (-not (Wait-Until 30 { Test-Path (PP 'agent/started') })) { Bad 'the stand-in agent never started its run'; return }
    if (-not (Hold-Goal 'step' 'open Firefox')) { return }
    Controls-During 'active coding agent' $BOUND_MS
    # The run was still open and streaming through all of it.
    $live = Json-Of (Read-Text (PP 'agents-live.json'))
    if (-not $live -or @($live)[0].state -ne 'running') { Bad 'the agent run was not running at the end' }
    $n = 0
    foreach ($f in @(Get-ChildItem (PP 'agents') -Filter *.jsonl -ErrorAction SilentlyContinue)) { $n += @((Read-Text $f.FullName) -split "`n" | Where-Object { $_ -match 'step_done' }).Count }
    if ($n -le 0) { Bad 'the agent run logged no steps (it was not streaming)' }
    $script:Detail = "$($script:Detail); agent run open, $n steps logged"
}

# 11. heavy event traffic: a 1,000-command burst from each of four clients while a goal is held
# (K1 and K2 against the real daemon, over WebSocket; the Linux twin runs the cargo tests, which
# are cfg(unix)). Every reply is ok or busy, never twice; afterwards the control lane (a cancel),
# an ordinary command and the state writer (the held goal's cancel reaches state.json) still work.
# The 5,000-event writer test is a unit test the Windows Rust job runs.
Add-Type -TypeDefinition @'
using System;
using System.Collections.Concurrent;
using System.Net.WebSockets;
using System.Text;
using System.Threading;
public class WsBurst : IDisposable {
    ClientWebSocket[] socks;
    Thread[] readers;
    public ConcurrentQueue<string> Frames = new ConcurrentQueue<string>();
    public int[] ReadErrors;   // exceptions in each client's receive loop
    public int[] Closed;       // close frames each client received
    public int SendFails;      // sends that timed out or threw
    public WsBurst(string url, int n) {
        socks = new ClientWebSocket[n]; readers = new Thread[n];
        ReadErrors = new int[n]; Closed = new int[n];
        for (int i = 0; i < n; i++) {
            socks[i] = new ClientWebSocket();
            if (!socks[i].ConnectAsync(new Uri(url), CancellationToken.None).Wait(20000))
                throw new Exception("client " + i + " did not connect within 20 s");
            readers[i] = new Thread(Read); readers[i].IsBackground = true;
            readers[i].Start(i);
        }
    }
    void Read(object o) {
        int i = (int)o;
        var buf = new byte[65536];
        var sb = new StringBuilder();
        try {
            while (socks[i].State == WebSocketState.Open) {
                var res = socks[i].ReceiveAsync(new ArraySegment<byte>(buf), CancellationToken.None).Result;
                if (res.MessageType == WebSocketMessageType.Close) { Interlocked.Increment(ref Closed[i]); break; }
                sb.Append(Encoding.UTF8.GetString(buf, 0, res.Count));
                if (res.EndOfMessage) {
                    Frames.Enqueue(i + "|" + sb.ToString());
                    sb.Length = 0;
                    // The last client reads slowly on purpose, so it falls behind the outbound broadcast.
                    if (i == socks.Length - 1) Thread.Sleep(2);
                }
            }
        } catch (Exception) { Interlocked.Increment(ref ReadErrors[i]); }
    }
    public bool Send(int i, string text) {
        try {
            var b = Encoding.UTF8.GetBytes(text);
            var t = socks[i].SendAsync(new ArraySegment<byte>(b), WebSocketMessageType.Text, true, CancellationToken.None);
            if (t.Wait(20000)) return true;
        } catch (Exception) { }
        Interlocked.Increment(ref SendFails);
        return false;
    }
    public string[] Drain() {
        var list = new System.Collections.Generic.List<string>();
        string s;
        while (Frames.TryDequeue(out s)) list.Add(s);
        return list.ToArray();
    }
    public void Dispose() {
        foreach (var s in socks) { try { s.Abort(); s.Dispose(); } catch (Exception) { } }
    }
}
'@
function Ws-Command([string]$id, [string]$method, [string]$token, [string]$goal, [string]$taskId) {
    $params = [ordered]@{ token = $token }
    if ($goal) { $params.goal = $goal }
    if ($taskId) { $params.task_id = $taskId }
    return ([ordered]@{ type = 'command'; id = $id; method = $method; params = $params } | ConvertTo-Json -Compress -Depth 5)
}
function S11 {
    $clients = 4; $per = 1000
    if (-not (Up 's11' '' @{ FAKE_MODEL_DELAY_answer = '120' })) { return }
    $st = Get-State
    $token = [string]$st.token; $listen = [string]$st.listen
    if (-not $token -or -not $listen) { Bad 'state.json has no listen address or token'; return }
    if (-not (Hold-Goal 'answer' 'K1 held goal')) { return }
    $held = $script:Rid
    $ws = $null
    try { $ws = New-Object WsBurst ("ws://$listen", $clients) } catch { Bad "the WebSocket clients could not connect: $($_.Exception.Message)"; return }
    $seen = @{}; $ok = 0; $busy = 0; $dup = 0; $perClient = @(0, 0, 0, 0)
    $cancelOk = $false; $infoOk = $false; $midCancelOk = $null; $infoBusy = 0
    # Reads what has arrived (dot-sourced, so it updates the counters above): each reply ok or
    # busy, none twice, and the answers to the mid-flood cancel and the post-flood probes.
    $take = {
        foreach ($f in $ws.Drain()) {
            if ($f -notlike '*command_result*') { continue }
            $c = [int]$f.Substring(0, $f.IndexOf('|'))
            $v = Json-Of $f.Substring($f.IndexOf('|') + 1)
            if (-not $v -or $v.type -ne 'command_result') { continue }
            $id = [string]$v.id; $isOk = ($v.ok -eq $true)
            $adm = ''; if ($v.result) { if ($v.result.admission) { $adm = [string]$v.result.admission } elseif ($v.result.error) { $adm = [string]$v.result.error } }
            if (-not $isOk -and $adm -ne 'busy') { Bad "$id to client $c was refused for another reason: $adm"; continue }
            if ($id -like 'cancel-after-*' -and $c -eq 0) { if ($isOk) { $cancelOk = $true } else { Bad 'a cancel was answered busy: the control lane was not free' } }
            elseif ($id -like 'info-after-*' -and $c -eq 0) { if ($isOk) { $infoOk = $true } else { $infoBusy++ } }
            elseif ($id -eq 'cancel') { $midCancelOk = $isOk; if (-not $isOk) { Bad 'the cancel sent mid-flood was answered busy' } }
            else {
                $key = "$c/$id"
                if ($seen.ContainsKey($key)) { $dup++; Bad "$id was answered twice to client $c" } else { $seen[$key] = 1 }
                $perClient[$c]++
                if ($isOk) { $ok++ } else { $busy++ }
            }
        }
    }
    try {
        $t0 = Now
        for ($n = 0; $n -lt $per; $n++) {
            for ($c = 0; $c -lt $clients; $c++) { [void]$ws.Send($c, (Ws-Command "c$c-$n" 'planner.goal' $token 'K2 flood' '')) }
            if ($n -eq [int]($per / 3)) { [void]$ws.Send(0, (Ws-Command 'cancel' 'task.cancel' $token '' 'k2-no-such-task')) }
        }
        $floodMs = (Now) - $t0
        if ($ws.SendFails -gt 0) { Bad "$($ws.SendFails) send(s) timed out or failed (each waits up to 20 s)" }
        # After the flood the control lane (a cancel) and an ordinary command (system.info) must
        # answer ok within $LOADED_MS: the roadmap gives no number for load (its 3 s is the
        # Windows CI bound for a held provider), so this is the same 5 s choice as the other loads.
        $probeStart = Now; $probe = 0
        while (-not ($cancelOk -and $infoOk) -and ((Now) - $probeStart) -lt $LOADED_MS) {
            $probe++
            [void]$ws.Send(0, (Ws-Command "cancel-after-$probe" 'task.cancel' $token '' 'k2-no-such-task'))
            [void]$ws.Send(0, (Ws-Command "info-after-$probe" 'system.info' $token '' ''))
            $roundEnd = (Now) + 1000
            while (-not ($cancelOk -and $infoOk) -and (Now) -lt $roundEnd -and ((Now) - $probeStart) -lt $LOADED_MS) {
                . $take
                Start-Sleep -Milliseconds 20
            }
        }
        $controlMs = (Now) - $probeStart
        if (-not ($cancelOk -and $infoOk)) { Bad "after the flood a cancel and system.info were not both answered ok within $LOADED_MS ms (cancel $cancelOk, info $infoOk; of $probe info probes $infoBusy were answered busy, the rest not at all; flood replies so far $($ok + $busy))" }
        # The mid-flood cancel's answer may still be on its way: give it 2 s, then count the rest.
        $until = (Now) + 2000
        while ((Now) -lt $until -and $null -eq $midCancelOk) { . $take; Start-Sleep -Milliseconds 20 }
        . $take
        if ($null -eq $midCancelOk) { Bad 'the cancel sent mid-flood never got an answer' }
        if (($ok + $busy) -le 0) { Bad 'no flood command was answered at all' }
        # The three clients that read normally keep their connection and get replies (the fourth
        # reads slowly on purpose and may fall behind: K11).
        foreach ($c in 0..2) {
            if ($ws.ReadErrors[$c] -gt 0 -or $ws.Closed[$c] -gt 0) { Bad "client $c lost its connection during the flood (read errors $($ws.ReadErrors[$c]), closes $($ws.Closed[$c]))" }
            if ($perClient[$c] -le 0) { Bad "client $c got no reply to its flood" }
        }
    } finally { $ws.Dispose() }
    # The daemon's own CLI still reaches it, and the writer still publishes: the held goal's
    # cancel (an ordinary goal ended by the control lane) shows in state.json.
    $r = Ctl @('system-info')
    if ($r.Rc -ne 0) { Bad "system-info failed after the flood: $(("$($r.Out) $($r.Err)").Trim())" }
    Need-Lt 'status after the flood' $r.Ms $LOADED_MS
    Cancel-ById $held
    Need-Lt 'cancel after the flood' $script:AckMs $LOADED_MS
    if ((St 'last_goal.outcome') -ne 'cancelled') { Bad "the held goal ended $(St 'last_goal.outcome') after the flood, not cancelled (the state writer)" }
    if (-not (Alive $script:Daemon)) { Bad 'the daemon is not running after the flood' }
    $lag = St 'lag'
    $lagText = if ($lag) { ($lag | ConvertTo-Json -Compress) } else { 'none' }
    $script:Detail = "$($clients * $per) commands from $clients clients sent in $floodMs ms: $ok ok and $busy busy replies (per client $($perClient -join '/')), then cancel and system.info answered in $controlMs ms, mid-flood cancel ok, state writer alive (lag counts: $lagText); 5,000-event writer: Rust job unit test"
}

# 12. large memory retrieval: 50,000 synthetic episodes in the journal; five asks in a row each
# recall from it, and the controls answer all the while.
$journalPy = @'
import json, sys
goal = {"id": "", "description": "", "context": None, "created_at_ms": 1700000000000, "confidence": 0.5}
ep = {"id": "", "goal": goal, "world_before": None, "plan": None,
      "execution_result": {"success": True, "output": "completed", "error": None, "duration_ms": 0, "metadata": {}},
      "verification_result": {"verified": True, "tool_success": True, "checks": [], "confidence": 0.5},
      "reflection": "", "world_after": None, "trace": {"goal_id": "", "nodes": []}, "confidence": 0.5,
      "outcome": "Success", "started_ms": 0, "finished_ms": 0, "tags": []}
with open(sys.argv[1], "w") as out:
    for i in range(50000):
        goal.update(id=f"goal_seed-{i}", description=f"What does the Rust error E0308 mean in module{i % 977} for crate{i}?")
        ep.update(id=f"cog_ep_seed-{i}", reflection=f"Pattern mismatched types seen in module{i % 977}: expected type{i % 31} found type{i % 37}.",
                  started_ms=1700000000000 + i, finished_ms=1700000000100 + i)
        out.write(json.dumps(ep, separators=(",", ":")) + "\n")
'@
function S12 {
    $ids = @(); $probes = 0; $worstStatus = 0
    $mem = Join-Path (Join-Path $W 's12') 'memory'
    New-Item -ItemType Directory -Force $mem | Out-Null
    $gen = Join-Path $W 'journal.py'
    Write-File $gen $journalPy
    & $py $gen (Join-Path $mem 'episodes.jsonl')
    if ($LASTEXITCODE -ne 0) { Bad "the journal generator failed (exit $LASTEXITCODE)"; return }
    if (-not (Up 's12')) { return }
    $log = (Read-Text (PP 'daemon.out')) + (Read-Text (PP 'daemon.err'))
    if ($log -notmatch '50000 episode\(s\) replayed') { Bad 'the journal was not replayed' }
    foreach ($n in 1..5) {
        Admit "What does the Rust error E0308 mean? (ask $n)"
        if ($script:Adm -ne 'running' -and $script:Adm -ne 'queued') { Bad "ask $n was $($script:Adm)" }
        if ($n -eq 4 -and $script:Adm -ne 'queued') { Bad "ask 4 (the one cancelled while queued) was $($script:Adm), not queued" }
        $ids += $script:Rid
    }
    Cancel-ById $ids[3]     # a queued ask, while the others retrieve
    Need-Lt 'cancel acknowledged' $script:AckMs $BOUND_MS
    Need-Lt 'cancel to a terminal state' $script:EndMs $BOUND_MS
    if ((St 'last_goal.outcome') -ne 'cancelled') { Bad "the queued ask ended $(St 'last_goal.outcome'), not cancelled" }
    # While the asks recall, probe the controls until the last one has ended.
    $last = $ids[4]
    while (-not (Ended $last) -and $probes -lt 40) {
        $probes++
        $r = Ctl @('system-info')
        if ($r.Rc -ne 0) { Bad 'system-info failed during retrieval' }
        if ($r.Ms -gt $worstStatus) { $worstStatus = $r.Ms }
    }
    if (-not (Wait-Until 60 { Ended $last })) { Bad 'the last ask never ended' }
    if ($probes -lt 1) { Bad 'no control was probed while the asks recalled (the asks ended first)' }
    Need-Lt 'worst status during retrieval' $worstStatus $BOUND_MS
    if ((St 'last_goal.outcome') -ne 'completed') { Bad "the last ask ended $(St 'last_goal.outcome')" }
    $script:Detail = "50,000 episodes; $probes probes while 4 asks recalled: worst status $worstStatus ms; a queued cancel $($script:AckMs) ms"
}

# 13. speech playback: the real friday-ctl say makes sentences while a goal is held; the controls
# still answer, and the speech still stops.
function S13 {
    if (-not (Voice-Ready)) { return }
    if (-not (Up 's13' '' @{ FAKE_MODEL_DELAY_answer = '30' })) { return }
    if (-not (Hold-Goal 'answer' 'What does the Rust error E0308 mean?')) { return }
    $dump = Prepare-Voice
    if (-not (Start-Speech $dump)) { return }
    Controls-During 'speech playback' $LOADED_MS
    $detail = $script:Detail
    Stop-Speech $LOADED_MS $dump
    $script:Detail = "$detail; say --stop $($script:StopMs) ms, $($script:Made) made"
}

# 14. hung accessibility adapter: a desktop call that does not return. Cancel is answered at once
# as `terminating`, the controls answer, and the desktop is released when the call returns.
function S14 {
    if (-not (Up 's14' 'hang')) { return }
    Admit 'open Firefox'
    if (-not (Wait-Until 30 { Test-Path (PP 'bin/started') })) { Bad 'the desktop call never started'; return }
    Controls-During 'hung adapter' $BOUND_MS
    if ((St 'last_goal.cancel') -ne 'terminating') { Bad "cancel said $(St 'last_goal.cancel'), not terminating" }
    Write-File (PP 'bin/release') 'x'
    $isNum = { $v = St 'last_goal.released_ms'; ($v -is [int]) -or ($v -is [long]) -or ($v -is [double]) -or ($v -is [decimal]) }
    if (-not (Wait-Until 30 $isNum)) { Bad 'the desktop was never reported released' }
    $script:Detail = "$($script:Detail); released $(St 'last_goal.released_ms') ms after the cancel"
}

# 15. CPU busy: one busy loop per core for at most 10 s (bounded); the controls answer in under 5 s.
$spinPy = @'
import time
end = time.time() + 10
while time.time() < end:
    pass
'@
function S15 {
    if (-not (Up 's15' '' @{ FAKE_MODEL_DELAY_answer = '30' })) { return }
    if (-not (Hold-Goal 'answer' 'What does the Rust error E0308 mean?')) { return }
    $n = [Environment]::ProcessorCount
    $spin = Join-Path $W 'spin.py'
    Write-File $spin $spinPy
    for ($i = 0; $i -lt $n; $i++) { $script:Busy += (Start-Proc $py @((Q $spin)) (PP "spin$i")) }
    Controls-During "busy CPU ($n loops)" $LOADED_MS
    foreach ($b in $script:Busy) { Stop-Tree $b }
    $script:Busy = @()
}

# 16. offline: the provider cannot be reached (and no hosted one either): the controls answer, an
# ask ends in an honest failure instead of hanging, and the next ask is taken.
function S16 {
    if (-not (Up 's16' '' @{ LLAMACPP_BASE_URL = 'http://127.0.0.1:1/v1' })) { return }
    $statusMs = 0
    $asks = @()
    foreach ($n in 1..2) {
        Admit "What does the Rust error E0308 mean? (ask $n)"
        $askWatch = [Diagnostics.Stopwatch]::StartNew()
        if ($script:Adm -ne 'running') { Bad "ask $n was $($script:Adm) while offline" }
        $rid = $script:Rid
        $r = Ctl @('system-info')
        if ($r.Rc -ne 0) { Bad "system-info failed offline: $(("$($r.Out) $($r.Err)").Trim())" }
        $statusMs = $r.Ms
        Need-Lt 'offline: status' $statusMs $BOUND_MS
        if (-not (Wait-Until 30 { Ended $rid })) { Bad "ask $n never ended" }
        $asks += [int]$askWatch.ElapsedMilliseconds
        if ((St 'last_goal.outcome') -ne 'failed') { Bad "ask $n ended $(St 'last_goal.outcome'), not an honest failure" }
        if (-not (St 'last_goal.error')) { Bad "ask $n failed without saying why" }
    }
    $r = Ctl @('cancel')
    Need-Lt 'offline: cancel with nothing running' $r.Ms $BOUND_MS
    if ("$($r.Out) $($r.Err)" -notmatch 'no goal is running') { Bad "cancel with nothing running said: $(("$($r.Out) $($r.Err)").Trim())" }
    $why = [string](St 'last_goal.error'); if ($why.Length -gt 40) { $why = $why.Substring(0, 40) }
    $script:Detail = "status $statusMs ms, 2 asks failed honestly (ms to the failure: $($asks -join ' ')): $why; local command: not tested here (scenario 3)"
}

# ---- main ---------------------------------------------------------------------------------
$summaryOk = $false
try {
    Write-Host 'responsiveness (provider held 30 s, then under load), Windows'
    Run-One 1 'panic-and-cancel' 'S01'
    Run-One 2 'stop-speech' 'S02'
    Run-One 3 'local-commands' 'S03'
    Run-One 4 'queue-busy' 'S04'
    Run-One 5 'queued-cancel' 'S05'
    Run-One 6 'late-response' 'S06'
    Run-One 7 'desktop-exclusive' 'S07'
    Run-One 8 'human-takeover' 'S08'
    Run-One 9 'load-slow-provider' 'S09'
    Run-One 10 'load-coding-agent' 'S10'
    Run-One 11 'load-event-traffic' 'S11'
    Run-One 12 'load-memory-retrieval' 'S12'
    Run-One 13 'load-speech-playback' 'S13'
    Run-One 14 'load-hung-adapter' 'S14'
    Run-One 15 'load-cpu-busy' 'S15'
    Run-One 16 'load-offline' 'S16'

    # ---- the accounting (roadmap 19.4) ----------------------------------------------------
    # A coding-agent CLI started by anything here is a failure of its own, in the table.
    if ((Test-Path $agentCalls) -and (Read-Text $agentCalls).Trim()) {
        Record '0-hermetic' 'fail' 0 "a coding-agent CLI was started: $(((Lines-Of $agentCalls) | Select-Object -First 3) -join ' ')"
    }
    $pass = 0; $fail = 0; $skipped = 0; $unsupported = 0
    $rows = @(Lines-Of $RESULTS | ForEach-Object { $f = $_ -split "`t"; [pscustomobject]@{ Name = $f[0]; Result = $f[1]; Ms = $f[2]; Detail = $f[3] } })
    foreach ($r in $rows) {
        switch ($r.Result) { 'pass' { $pass++ } 'fail' { $fail++ } 'skipped' { $skipped++ } 'unsupported' { $unsupported++ } }
    }
    $total = 16
    $summary = "Windows $pass/$total pass ($fail fail, $skipped skipped, $unsupported unsupported)"
    $table = @("### Responsiveness: $summary", '', '| scenario | result | ms | detail |', '|---|---|---|---|')
    foreach ($r in $rows) { $table += "| $($r.Name) | $($r.Result) | $($r.Ms) | $($r.Detail -replace '\|', '\|') |" }
    Write-Host $summary
    $table | ForEach-Object { Write-Host $_ }
    if ($env:GITHUB_STEP_SUMMARY) { [IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY, (($table -join "`n") + "`n")) }
    Write-Host "results: $RESULTS"
    # All 16 must pass; a skipped or unsupported one is not a pass.
    $summaryOk = ($pass -eq 16 -and $fail -eq 0 -and $skipped -eq 0 -and $unsupported -eq 0)
    # A local subset: no failure or skip, and at least one scenario passed.
    $script:SubsetOk = ($fail -eq 0 -and $skipped -eq 0 -and $unsupported -eq 0 -and $pass -ge 1)
    if (-not $summaryOk) { Write-Host "FAIL: all 16 scenarios must pass; a skipped or unsupported one is not a pass ($pass/16)" }
}
finally {
    # Whatever is left: the current stack, then every pid this script started (never by name).
    try { Down } catch { }
    foreach ($proc in $script:Procs) {
        try { if (-not $proc.HasExited) { Stop-Tree $proc } } catch { }
    }
    Restore-Env
    Remove-Junctions
    # The junctions are gone: the recursive delete cannot reach the installed voice. If one could
    # not be unlinked, the work folder is left in place rather than risk the voice.
    if ($script:Junctions.Count -eq 0 -and $env:FRIDAY_RESPONSIVE_KEEP -ne '1') { Remove-Item $W -Recurse -Force -ErrorAction SilentlyContinue }
}
if ($summaryOk -or ($onlySet.Count -gt 0 -and $script:SubsetOk)) { exit 0 } else { exit 1 }
