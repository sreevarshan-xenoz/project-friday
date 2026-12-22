# The timing contract on Windows (FRIDAY Live I5, the Windows twin of tests/e2e/timings.sh): the real
# daemon and friday-ctl on a private profile, the fake model as the only provider. The host's press
# stamp is the one the tray sends: the milliseconds since boot of GetTickCount64, which is what
# [Environment]::TickCount64 returns (the tray reads it) and what the daemon reads itself. The tray is not
# driven here (no UI automation): its own stamp logic is unit-tested (FridayTray.Tests PressStampTests)
# and this script sends the same stamp with friday-ctl, as the tray does. The real Win+Y to card check is
# owed to the hardware pass (docs/HARDWARE-PASS-2026-12-15.md). Each check records pass | fail | skipped
# (a skipped check fails the run):
#   1 stages-ordered-with-a-press-stamp   an ask sent with a press stamp (taken 300 ms before) and a card
#                                         stamp (40 ms after it) has, in timings.jsonl, by its request id: press (the age
#                                         of the stamp, at least 250 ms: the two sides share one clock),
#                                         react (exactly 40 ms), admission <= context <= feedback on the ask's
#                                         own clock; only ts, goal_id, stage, ms, at and the two context
#                                         booleans; the question's words are nowhere in the file
#   2 bad-stamps-are-ignored              a stamp that is not a number, from the future, older than a
#                                         minute, or a card stamp from before its press: the ask runs and is
#                                         timed (admission) but has no press line (or no react line)
#   3 switch-off-through-friday-env       the switch is turned off by writing friday.env the way Settings and the presets do
#                                         (FRIDAY_FEATURES_OFF, a new file renamed over the old one) under the RUNNING
#                                         daemon: the next stamped ask writes no line; written back on, the next one is
#                                         timed again (the barrier)
#   4 private-writes-nothing              with the private marker written after the daemon started, an ask
#                                         with a stamp writes no line, and a later ask outside private
#                                         mode is timed again (the barrier that shows the writer works)
# Prints "Windows N/4 pass" and a table (also to $env:GITHUB_STEP_SUMMARY); exits non-zero unless all pass.
# The tray's own off cases (switch, private mode, panic, an unreadable friday.env) are PressStampTests: it
# stamps nothing then. What press and react measure: from the tray handing the ask on to the daemon getting it
# (press), and to the first card's show call returning (react); this script sends the stamps with friday-ctl.
#
# Hermetic, as requests.ps1: a temp LOCALAPPDATA, APPDATA, profile and TEMP, a dead proxy, no real
# network, no audio, never the machine's own FRIDAY state. Every process it starts is stopped by pid.
# Nothing here runs `friday panic`, a lock, a power or an input command.
#
# Usage (Windows, PowerShell 7 only; needs Python for the fake model):
#   pwsh tests/e2e/timings.ps1 [-Bin <folder with friday-daemon.exe and friday-ctl.exe>]
param([string]$Bin = '')
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) {
    Write-Host 'timings.ps1 needs PowerShell 7 (pwsh)'
    exit 2
}
$onWin = ($env:OS -eq 'Windows_NT')
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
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
if (-not $pyCmd) { Write-Host 'timings.ps1 needs Python (for the fake model)'; exit 2 }
$py = $pyCmd.Source

$W = Join-Path ([IO.Path]::GetTempPath()) ('friday-tim-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $W | Out-Null
$W = (Resolve-Path $W).Path
$RESULTS = $env:FRIDAY_TIMINGS_OUT
if (-not $RESULTS) { $RESULTS = Join-Path $W 'results.tsv' }
[IO.File]::WriteAllText($RESULTS, '')
$script:Clock = [Diagnostics.Stopwatch]::StartNew()
function Now { [int]$script:Clock.ElapsedMilliseconds }
$script:Procs = New-Object 'System.Collections.Generic.List[object]'
$script:Fails = New-Object 'System.Collections.Generic.List[string]'
$script:Detail = ''
$script:AnyFail = $false
$script:P = $null
$script:SavedEnv = @{}
$utf8 = New-Object System.Text.UTF8Encoding $false

# ---- small helpers (copied from requests.ps1) -------------------------------------------------
function Join-Args([string[]]$argv) {
    ($argv | ForEach-Object {
        if ($_ -eq '' -or $_ -match '[\s"]') { '"' + ($_ -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' } else { $_ }
    }) -join ' '
}
function Q([string]$s) { '"' + $s + '"' }
function Read-Text([string]$path) {
    try {
        $fs = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite,Delete')
        try { $sr = New-Object IO.StreamReader($fs); return $sr.ReadToEnd() } finally { $fs.Dispose() }
    } catch { return '' }
}
function PP([string]$rel) { Join-Path $script:P $rel }
function Bad([string]$m) { $script:Fails.Add($m) }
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
function Lines-Of([string]$path) { @((Read-Text $path) -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }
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
function Stop-Tree($proc) {
    if (-not $proc) { return }
    try {
        if ($onWin) { & taskkill.exe /T /F /PID $proc.Id 2>$null | Out-Null } else { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
        $null = $proc.WaitForExit(10000)
    } catch { }
}
function Record([string]$name, [string]$result, [int]$ms, [string]$detail) {
    $line = ($name, $result, "$ms", ($detail -replace "[\t\r\n]+", ' ')) -join "`t"
    [IO.File]::AppendAllText($RESULTS, $line + "`n")
}
function Json-Of([string]$text) {
    foreach ($l in @($text -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_.StartsWith('{') } | Select-Object -Last 1)) {
        try { return ($l | ConvertFrom-Json) } catch { }
    }
    return $null
}

# The host's clock: GetTickCount64, as the tray reads it ([Environment]::TickCount64 is that call).
function Tick { [int64][Environment]::TickCount64 }

# Ask <text> through friday-ctl as the tray does, with the given stamps in the environment
# (PressStamp.ForCtl: FRIDAY_PRESS_BOOT_MS, FRIDAY_SHOWN_BOOT_MS). Waits for the answer; returns the JSON reply.
function Ask([string]$text, [hashtable]$stamps = @{}) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ctlExe
    $psi.Arguments = (Join-Args @('goal', '--wait', '--json', $text))
    $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true; $psi.RedirectStandardInput = $true
    foreach ($k in $stamps.Keys) { $psi.Environment[$k] = [string]$stamps[$k] }
    $p = [Diagnostics.Process]::Start($psi)
    $script:Procs.Add($p)
    $p.StandardInput.Close()
    $o = $p.StandardOutput.ReadToEndAsync(); $e = $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit(90000)) { Stop-Tree $p; return [pscustomobject]@{ Rc = -1; Json = $null; Out = ''; TimedOut = $true } }
    $null = $p.WaitForExit()
    return [pscustomobject]@{ Rc = $p.ExitCode; Json = (Json-Of $o.Result); Out = ($o.Result + $e.Result); TimedOut = $false }
}
# friday.env written the way the tray does (a new file renamed over the old one), under the running daemon.
function Write-Env([string]$text) {
    $dir = Join-Path (Join-Path $script:P 'roaming') 'friday'
    New-Item -ItemType Directory -Force $dir | Out-Null
    $tmp = Join-Path $dir 'friday.env.tmp'
    [IO.File]::WriteAllText($tmp, $text, $utf8)
    Move-Item -LiteralPath $tmp -Destination (Join-Path $dir 'friday.env') -Force
}
# The lines of timings.jsonl, as objects (a line being written is skipped).
function Timing-Lines {
    @(Lines-Of (PP 'timings.jsonl') | ForEach-Object { try { $_ | ConvertFrom-Json } catch { } })
}
function Lines-For([string]$id) { @(Timing-Lines | Where-Object { $_.goal_id -eq $id }) }
function Stage([string]$id, [string]$stage) { Lines-For $id | Where-Object { $_.stage -eq $stage } | Select-Object -First 1 }

# Agent CLIs on PATH are shims that record the call and fail (nothing may start a real one).
$nobin = Join-Path $W 'nobin'
New-Item -ItemType Directory -Force $nobin | Out-Null
$agentCalls = Join-Path $W 'agent-calls'
foreach ($agent in 'opencode', 'agy', 'codex', 'kiro-cli', 'kilo', 'cline', 'claude', 'gemini') {
    if ($onWin) {
        [IO.File]::WriteAllText((Join-Path $nobin "$agent.cmd"), "@echo off`r`necho $agent %*>>`"$agentCalls`"`r`nexit /b 1`r`n", $utf8)
    } else {
        [IO.File]::WriteAllText((Join-Path $nobin $agent), "#!/bin/sh`necho `"$agent `$*`" >>`"$agentCalls`"`nexit 1`n", $utf8)
        & chmod +x (Join-Path $nobin $agent)
    }
}

# ---- one daemon and one fake model per scenario ----------------------------------------------
function Up([string]$name, [hashtable]$extra = @{}) {
    $P = Join-Path $W $name
    foreach ($d in 'home', 'local', 'roaming', 'tmp', 'bin', 'run') { New-Item -ItemType Directory -Force (Join-Path $P $d) | Out-Null }
    $script:P = $P
    $port = Get-FreePort
    # No key, token or route from the machine reaches either process (restored in Down).
    foreach ($e in @(Get-ChildItem Env:)) {
        if ($e.Name -match '(_API_KEY|_TOKEN|_SECRET|_PASSWORD)$|^(FRIDAY_AGENT_CLIS|FRIDAY_PREFER_ACCOUNTS|COPILOT_CLI_ENABLED|OPENAI_BASE_URL|ANTHROPIC_BASE_URL)$|^XDG_|^FAKE_MODEL_|^OPENCODE_CONFIG|^LLAMACPP_|^OLLAMA_|^FRIDAY_(STATE|CONFIG|MEMORY|LISTEN|SESSION|VOICE|SAY|EGRESS|PRIVATE|AGENTS|GOAL_QUEUE|PROVIDER|MODEL|AUTONOMY|FEATURES|OLLAMA|OPENCODE|PRESS|SHOWN)') {
            Set-Env $e.Name $null
        }
    }
    $dead = 'http://127.0.0.1:9'
    $base = @{
        FRIDAY_STATE_FILE = (Join-Path $P 'state.json'); FRIDAY_MEMORY_DIR = (Join-Path $P 'memory')
        FRIDAY_LISTEN = '127.0.0.1:0'; FRIDAY_OPENCODE_CLI = 'off'
        LLAMACPP_ENABLED = '1'; LLAMACPP_BASE_URL = "http://127.0.0.1:$port/v1"
        HTTP_PROXY = $dead; HTTPS_PROXY = $dead; ALL_PROXY = $dead; NO_PROXY = '127.0.0.1,localhost'
        HOME = (Join-Path $P 'home'); FRIDAY_SESSION = ('tim-' + $PID)
        FAKE_MODEL_PORT = "$port"; FAKE_MODEL_PAUSE = '0'; FAKE_MODEL_CALL_LOG = (Join-Path $P 'calls')
    }
    if ($onWin) {
        $base.USERPROFILE = (Join-Path $P 'home'); $base.LOCALAPPDATA = (Join-Path $P 'local'); $base.APPDATA = (Join-Path $P 'roaming')
        $base.TEMP = (Join-Path $P 'tmp'); $base.TMP = (Join-Path $P 'tmp')
    } else {
        $base.XDG_CONFIG_HOME = (Join-Path $P 'home/config'); $base.XDG_RUNTIME_DIR = (Join-Path $P 'run')
    }
    foreach ($k in $extra.Keys) { $base[$k] = $extra[$k] }
    foreach ($k in $base.Keys) { Set-Env $k $base[$k] }
    foreach ($k in 'http_proxy', 'https_proxy', 'all_proxy') { Set-Env $k $dead }
    Set-Env 'no_proxy' '127.0.0.1,localhost'
    Set-Env 'PATH' ($nobin + [IO.Path]::PathSeparator + [Environment]::GetEnvironmentVariable('PATH'))
    $script:Fake = Start-Proc $py @((Q (Join-Path $repo 'tests/e2e/fake_model.py')), (Q (Join-Path $P 'port')), (Q (Join-Path $P 'model.log'))) (Join-Path $P 'fake')
    # Up to 90 s: Python can take a long time to start on a cold Windows runner.
    if (-not (Wait-Until 90 { (Read-Text (PP 'port')).Trim() -eq "$port" })) { Bad 'the fake model never started'; return $false }
    $script:Daemon = Start-Proc $daemonExe @() (Join-Path $P 'daemon')
    if (-not (Wait-Until 90 { (Get-State).status -eq 'running' })) { Bad 'the daemon never reported running'; return $false }
    return $true
}
function Down {
    if (-not $script:P) { return }
    $P = $script:P
    foreach ($proc in $script:Daemon, $script:Fake) { Stop-Tree $proc }
    if ($script:AnyFail -or $script:Fails.Count -gt 0) {
        Write-Host '---- diagnostics: the daemon and fake model logs (tails)'
        foreach ($f in 'daemon.out', 'daemon.err', 'fake.err') {
            $p2 = Join-Path $P $f
            if (Test-Path $p2) { Write-Host "-- $f"; Lines-Of $p2 | Select-Object -Last 12 | ForEach-Object { Write-Host "   $_" } }
        }
    }
    Restore-Env
    $script:P = $null
}

# ---- the checks ------------------------------------------------------------------------------
function Check-1 {
    $text = 'TIMING-ORDER what does E0308 mean'
    $press = Tick
    Start-Sleep -Milliseconds 300
    $r = Ask $text @{ FRIDAY_PRESS_BOOT_MS = $press; FRIDAY_SHOWN_BOOT_MS = ($press + 40) }
    if ($r.TimedOut) { Bad 'the ask did not end in 90 s'; return }
    if ($r.Rc -ne 0 -or -not $r.Json -or -not $r.Json.request_id) { Bad "the ask failed (exit $($r.Rc)): $($r.Out.Trim())"; return }
    $id = [string]$r.Json.request_id
    if (-not (Wait-Until 15 { $null -ne (Stage $id 'feedback') -and $null -ne (Stage $id 'react') })) {
        Bad "no feedback and react lines within 15 s for the ask (lines: $((Lines-For $id | ForEach-Object { $_.stage }) -join ','))"; return
    }
    $stages = @(Lines-For $id | ForEach-Object { $_.stage })
    foreach ($s in 'press', 'react', 'admission', 'context', 'feedback') {
        if ($stages -notcontains $s) { Bad "stage $s is missing (have: $($stages -join ','))" }
    }
    $press_ms = (Stage $id 'press').ms
    # The stamp was taken 300 ms before friday-ctl started: its age is that and the time to the daemon, on
    # one clock (a different clock or unit would be refused as older than a minute or in the future).
    if ($null -eq $press_ms -or $press_ms -lt 250 -or $press_ms -ge 20000) { Bad "press is $press_ms ms, expected 250 to 20000 (a stamp 300 ms before the send)" }
    $react_ms = (Stage $id 'react').ms
    if ($react_ms -ne 40) { Bad "react is $react_ms ms, expected exactly 40 (card stamp minus press stamp)" }
    $a = (Stage $id 'admission').at; $c = (Stage $id 'context').at; $f = (Stage $id 'feedback').at
    if (-not ($null -ne $a -and $null -ne $c -and $null -ne $f -and $a -le $c -and $c -le $f)) { Bad "stage order on the ask's clock: admission $a, context $c, feedback $f" }
    $allowed = 'ts', 'goal_id', 'stage', 'ms', 'at', 'screen', 'selection'
    $extra = @(Timing-Lines | ForEach-Object { $_.PSObject.Properties.Name } | Where-Object { $allowed -notcontains $_ } | Sort-Object -Unique)
    if ($extra.Count -gt 0) { Bad "unexpected fields in timings.jsonl: $($extra -join ' ')" }
    if ((Read-Text (PP 'timings.jsonl')).Contains('E0308')) { Bad 'the question text is in timings.jsonl' }
    $script:Detail = "press $press_ms ms, react $react_ms ms, admission $a <= context $c <= feedback $f; ids and numbers only"
}
function Check-2 {
    # A stamp older than a minute needs a machine that has been up for a minute: wait for that (bounded).
    if (-not (Wait-Until 70 { (Tick) -gt 62000 })) { Bad 'the machine has not been up for 62 s'; return }
    $now = Tick
    $cases = [ordered]@{
        'not a number' = @{ FRIDAY_PRESS_BOOT_MS = 'abc' }
        'from the future' = @{ FRIDAY_PRESS_BOOT_MS = ($now + 3600000) }
        'older than a minute' = @{ FRIDAY_PRESS_BOOT_MS = ($now - 61000) }
        'card before its press' = @{ FRIDAY_PRESS_BOOT_MS = ($now - 50); FRIDAY_SHOWN_BOOT_MS = ($now - 200) }
        'card from the future' = @{ FRIDAY_PRESS_BOOT_MS = ($now - 50); FRIDAY_SHOWN_BOOT_MS = ($now + 3600000) }
        'card without a press' = @{ FRIDAY_SHOWN_BOOT_MS = ($now - 20) }
    }
    # The two cases with a good press keep it; every other stamp is refused whole.
    $keepsPress = 'card before its press', 'card from the future'
    $seen = @()
    foreach ($name in $cases.Keys) {
        $r = Ask "TIMING-BAD $name" $cases[$name]
        if ($r.TimedOut -or $r.Rc -ne 0 -or -not $r.Json -or -not $r.Json.request_id) { Bad "$name`: the ask did not run (exit $($r.Rc)): $($r.Out.Trim())"; continue }
        $id = [string]$r.Json.request_id
        if (-not (Wait-Until 15 { $null -ne (Stage $id 'feedback') })) { Bad "$name`: the ask was not timed"; continue }
        if ($null -ne (Stage $id 'react')) { Bad "$name`: a react line was made up" }
        $hasPress = $null -ne (Stage $id 'press')
        if ($keepsPress -contains $name) {
            if (-not $hasPress) { Bad "$name`: the good press was dropped too" }
        } elseif ($hasPress) { Bad "$name`: a press line was made up from the stamp" }
        $seen += $name
    }
    $script:Detail = "ignored: $($seen -join ', '); the asks still ran and were timed"
}
function Check-3 {
    # The daemon looks at the switch at most every 2 s, so each change waits 2.5 s.
    $t = Tick
    $a = Ask 'TIMING-SW-A switch on' @{ FRIDAY_PRESS_BOOT_MS = ($t - 20); FRIDAY_SHOWN_BOOT_MS = ($t - 10) }
    if ($a.TimedOut -or $a.Rc -ne 0 -or -not $a.Json) { Bad "ask A failed (exit $($a.Rc)): $($a.Out.Trim())"; return }
    $ida = [string]$a.Json.request_id
    if (-not (Wait-Until 15 { $null -ne (Stage $ida 'press') -and $null -ne (Stage $ida 'feedback') })) { Bad 'with the switch on the stamped ask was not timed, so the check proves nothing'; return }
    Write-Env "FRIDAY_NOTE=settings`nFRIDAY_FEATURES_OFF=ask-timings`n"
    Start-Sleep -Milliseconds 2500
    $before = Calls-Count 'answer '
    $t = Tick
    $b = Ask 'TIMING-SW-B switch off' @{ FRIDAY_PRESS_BOOT_MS = ($t - 20); FRIDAY_SHOWN_BOOT_MS = ($t - 10) }
    if ($b.TimedOut -or $b.Rc -ne 0 -or -not $b.Json) { Bad "ask B failed (exit $($b.Rc)): $($b.Out.Trim())"; return }
    if ((Calls-Count 'answer ') -le $before) { Bad 'ask B never reached the model, so "not timed" would prove nothing'; return }
    $idb = [string]$b.Json.request_id
    Write-Env "FRIDAY_NOTE=settings`n"
    Start-Sleep -Milliseconds 2500
    $t = Tick
    $c = Ask 'TIMING-SW-C switch on again' @{ FRIDAY_PRESS_BOOT_MS = ($t - 20) }
    if ($c.TimedOut -or $c.Rc -ne 0 -or -not $c.Json) { Bad "ask C failed (exit $($c.Rc)): $($c.Out.Trim())"; return }
    $idc = [string]$c.Json.request_id
    # C is the barrier: the writer keeps order, so once C is timed a line for B would be there too.
    if (-not (Wait-Until 15 { $null -ne (Stage $idc 'press') -and $null -ne (Stage $idc 'feedback') })) { Bad 'written back on in friday.env, the next ask was not timed'; return }
    $n = @(Lines-For $idb).Count
    if ($n -ne 0) { Bad "ask B was timed ($n line(s)) after ask-timings was written off in friday.env" }
    $script:Detail = 'off then on through friday.env under the running daemon: A timed, B not (it reached the model), C timed'
}
function Check-4 {
    $marker = Join-Path (Join-Path (Join-Path $script:P 'roaming') 'friday') 'friday.env'
    New-Item -ItemType Directory -Force (Split-Path $marker) | Out-Null
    [IO.File]::WriteAllText($marker, "FRIDAY_PRIVATE=1`n", $utf8)
    $before = Calls-Count 'answer '
    $t = Tick
    $r = Ask 'TIMING-PRIVATE ask' @{ FRIDAY_PRESS_BOOT_MS = ($t - 20); FRIDAY_SHOWN_BOOT_MS = ($t - 10) }
    if ($r.TimedOut) { Bad 'the private ask did not end in 90 s'; return }
    if ((Calls-Count 'answer ') -le $before) { Bad "the private ask never reached the model (exit $($r.Rc)): $($r.Out.Trim())"; return }
    Remove-Item -LiteralPath $marker -Force
    # The barrier: once a later ask outside private mode has its lines, a private ask's would be there too.
    $t = Tick
    $r2 = Ask 'TIMING-AFTER ask' @{ FRIDAY_PRESS_BOOT_MS = ($t - 20) }
    if ($r2.TimedOut -or $r2.Rc -ne 0 -or -not $r2.Json) { Bad "the ask after private mode failed (exit $($r2.Rc)): $($r2.Out.Trim())"; return }
    $id = [string]$r2.Json.request_id
    if (-not (Wait-Until 15 { $null -ne (Stage $id 'feedback') -and $null -ne (Stage $id 'press') })) { Bad 'the ask after private mode was not timed'; return }
    $ids = @(Timing-Lines | ForEach-Object { $_.goal_id } | Where-Object { $_ } | Sort-Object -Unique)
    if ($ids.Count -ne 1 -or $ids[0] -ne $id) { Bad "lines for $($ids.Count) ask ids, expected only the one outside private mode" }
    $script:Detail = 'no line for the private ask; the next ask outside private mode was timed (press and feedback)'
}

function Run-One([string]$name, [scriptblock]$fn) {
    $script:Fails.Clear(); $script:Detail = ''
    $t = Now
    try { & $fn | Out-Null } catch { Bad "the check broke: $($_.Exception.Message)" }
    if ($script:Fails.Count -gt 0) { $script:AnyFail = $true; $result = 'fail'; $detail = (($script:Fails | ForEach-Object { $_ }) -join '; ') }
    else { $result = 'pass'; $detail = $script:Detail }
    $ms = (Now) - $t
    Record $name $result $ms $detail
    Write-Host ('  {0,-7} {1} ({2} ms) {3}' -f $result, $name, $ms, $detail)
}
# Each scenario has its own daemon (the switch and the private marker need their own); a daemon that
# cannot start skips its checks, which fails the run.
function Scenario([string]$dir, [hashtable]$vars, [string[]]$names, [scriptblock[]]$fns) {
    $script:Fails.Clear()
    if (-not (Up $dir $vars)) {
        $why = (($script:Fails | ForEach-Object { $_ }) -join '; ')
        foreach ($n in $names) { Record $n 'skipped' 0 "no stack: $why"; Write-Host "  skipped $n ($why)" }
        Down
        return
    }
    for ($i = 0; $i -lt $names.Count; $i++) { Run-One $names[$i] $fns[$i] }
    Down
}

$ok = $false
try {
    Write-Host 'timings: the timing contract with host stamps, Windows'
    Scenario 'on' @{} @('1-stages-ordered-with-a-press-stamp', '2-bad-stamps-are-ignored', '3-switch-off-through-friday-env') @({ Check-1 }, { Check-2 }, { Check-3 })
    Scenario 'private' @{} @('4-private-writes-nothing') @({ Check-4 })
    $rows = @(Lines-Of $RESULTS | ForEach-Object { $f = $_ -split "`t"; [pscustomobject]@{ Name = $f[0]; Result = $f[1]; Ms = $f[2]; Detail = $f[3] } })
    $pass = @($rows | Where-Object { $_.Result -eq 'pass' }).Count
    $fail = @($rows | Where-Object { $_.Result -eq 'fail' }).Count
    $skipped = @($rows | Where-Object { $_.Result -eq 'skipped' }).Count
    $summary = "Windows $pass/4 pass ($fail fail, $skipped skipped)"
    $table = @("### Timings: $summary", '', '| check | result | ms | detail |', '|---|---|---|---|')
    foreach ($r in $rows) { $table += "| $($r.Name) | $($r.Result) | $($r.Ms) | $($r.Detail -replace '\|', '\|') |" }
    Write-Host $summary
    if ($env:GITHUB_STEP_SUMMARY) { [IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY, (($table -join "`n") + "`n")) }
    Write-Host "results: $RESULTS"
    $ok = ($pass -eq 4 -and $fail -eq 0 -and $skipped -eq 0)
    if (-not $ok) { Write-Host 'FAIL: all 4 checks must pass; a skipped one is not a pass' }
}
finally {
    try { Down } catch { }
    foreach ($proc in $script:Procs) {
        try { if (-not $proc.HasExited) { Stop-Tree $proc } } catch { }
    }
    Restore-Env
    Remove-Item -LiteralPath $W -Recurse -Force -ErrorAction SilentlyContinue
}
if ($ok) { exit 0 } else { exit 1 }
