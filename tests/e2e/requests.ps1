# Request ids and results by id on Windows (FRIDAY Live K3/K11, the Windows twin of the
# daemon-level part of services/mobile/tests/results_by_id.rs, which is cfg(unix)).
# The real daemon and friday-ctl on a private profile, the fake model as the only provider.
# Each check records ONE of pass | fail | skipped, like tests/e2e/responsive.ps1 (a skipped
# check is not a pass: the run fails):
#   1 every-ask-gets-an-id         an ask by `friday-ctl goal --wait --json` carries a request_id,
#                                  and state.json's last_goal has that id
#   2 wait-follows-the-id          the answer it prints is the fake model's reply to THAT ask
#   3 result-by-id                 `friday-ctl result <id>` returns that answer, also after
#                                  a newer ask has moved last_goal on
#   4 unknown-id-exit-6            an id FRIDAY has no record of: exit 6, outcome unknown, the plain
#                                  sentence in the reply, and nothing is sent to the model for it
#   5 two-clients-own-results      two friday-ctl clients ask while the first one's answer step is
#                                  held 2 s (the second is sent once the model has the first), twice:
#                                  different words, then the same words. Each prints its own answer
#                                  and its own request id, and never the other's text or id
#   6 switch-through-friday-env    a switch the daemon reads (ask-timings) is turned off by writing friday.env the
#                                  way Settings and the presets do (FRIDAY_FEATURES_OFF, a new file renamed over
#                                  the old one) under the RUNNING daemon: the next ask is not timed; written back
#                                  on (the line gone), the next ask is timed again, the file wins over the daemon's start environment (which this script leaves with no list)
# Prints "Windows N/6 pass" and a table (also to $env:GITHUB_STEP_SUMMARY); exits non-zero
# unless all 6 pass. Tab-separated results go to $env:FRIDAY_REQUESTS_OUT (default a temp file).
#
# Hermetic, as responsive.ps1: a temp LOCALAPPDATA, APPDATA, profile and TEMP, a dead proxy, no
# real network, no audio, never the machine's own FRIDAY state. Every process it starts is
# stopped by pid. Nothing here runs `friday panic`, a lock, a power or an input command.
#
# Usage (Windows, PowerShell 7 only; needs Python for the fake model):
#   pwsh tests/e2e/requests.ps1 [-Bin <folder with friday-daemon.exe and friday-ctl.exe>]
param([string]$Bin = '')
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) {
    Write-Host 'requests.ps1 needs PowerShell 7 (pwsh)'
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
if (-not $pyCmd) { Write-Host 'requests.ps1 needs Python (for the fake model)'; exit 2 }
$py = $pyCmd.Source

$W = Join-Path ([IO.Path]::GetTempPath()) ('friday-req-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $W | Out-Null
$W = (Resolve-Path $W).Path
$RESULTS = $env:FRIDAY_REQUESTS_OUT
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

# ---- small helpers (copied from responsive.ps1) ----------------------------------------------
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
    # The last line that is a JSON object (friday-ctl --json prints one line).
    foreach ($l in @($text -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_.StartsWith('{') } | Select-Object -Last 1)) {
        try { return ($l | ConvertFrom-Json) } catch { }
    }
    return $null
}

# Start-Ctl <args>: friday-ctl on the private profile, not waited for (Finish-Ctl collects it).
function Start-Ctl([string[]]$argv) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ctlExe
    $psi.Arguments = (Join-Args $argv)
    $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true; $psi.RedirectStandardInput = $true
    $p = [Diagnostics.Process]::Start($psi)
    $script:Procs.Add($p)   # stopped in finally if an exception leaves it running
    $p.StandardInput.Close()
    return [pscustomobject]@{ P = $p; O = $p.StandardOutput.ReadToEndAsync(); E = $p.StandardError.ReadToEndAsync() }
}
function Finish-Ctl($h, [int]$timeoutMs = 90000) {
    $done = $h.P.WaitForExit($timeoutMs)
    if (-not $done) { Stop-Tree $h.P; $null = $h.P.WaitForExit(5000); return [pscustomobject]@{ Rc = -1; Out = ''; Err = ''; TimedOut = $true } }
    $null = $h.P.WaitForExit()
    return [pscustomobject]@{ Rc = $h.P.ExitCode; Out = $h.O.Result; Err = $h.E.Result; TimedOut = $false }
}
function Ctl([string[]]$argv, [int]$timeoutMs = 90000) { Finish-Ctl (Start-Ctl $argv) $timeoutMs }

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

# ---- one daemon and one fake model ---------------------------------------------------------
function Up {
    $P = Join-Path $W 'p'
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
        HOME = (Join-Path $P 'home'); FRIDAY_SESSION = ('req-' + $PID)
        FAKE_MODEL_PORT = "$port"; FAKE_MODEL_PAUSE = '0'; FAKE_MODEL_CALL_LOG = (Join-Path $P 'calls')
        FAKE_MODEL_DELAY_answer = '2'   # the answer step is held 2 s: two asks overlap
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
$answerPrefix = 'FAKE-MODEL-ANSWER: '
$script:IdA = ''
$script:TextA = 'REQ-A first ask'

function Check-1 {
    $r = Ctl @('goal', '--wait', '--json', $script:TextA)
    $j = Json-Of $r.Out
    if ($r.TimedOut) { Bad 'the ask did not end in 90 s'; return }
    if ($r.Rc -ne 0) { Bad "goal --wait exited $($r.Rc): $($r.Out.Trim()) $($r.Err.Trim())"; return }
    if (-not $j -or -not $j.request_id) { Bad "the reply has no request_id: $($r.Out.Trim())"; return }
    $script:IdA = [string]$j.request_id
    $st = Get-State
    if ($st.last_goal.id -ne $script:IdA) { Bad "state.json last_goal.id is '$($st.last_goal.id)', not the ask's id '$($script:IdA)'" }
    $script:Detail = 'request_id ' + $script:IdA.Substring(0, [Math]::Min(8, $script:IdA.Length))
    $script:J1 = $j
}
function Check-2 {
    $j = $script:J1
    if (-not $j) { Bad 'no reply from check 1'; return }
    if ($j.outcome -ne 'completed') { Bad "outcome is '$($j.outcome)', not completed" }
    if (-not ([string]$j.result).StartsWith($answerPrefix + $script:TextA)) { Bad "the answer is not the model's reply to this ask: '$($j.result)'" }
    $script:Detail = 'answer is the reply to that ask'
}
function Check-3 {
    if (-not $script:IdA) { Bad 'no id from check 1'; return }
    # A newer ask moves last_goal on; the first stays found by its id (`recent`).
    $b = Ctl @('goal', '--wait', '--json', 'REQ-B newer ask')
    if ($b.Rc -ne 0) { Bad "the newer ask exited $($b.Rc): $($b.Out.Trim())"; return }
    $jb = Json-Of $b.Out
    if (-not $jb -or -not $jb.request_id -or [string]$jb.request_id -eq $script:IdA) { Bad "the newer ask has no id of its own: $($b.Out.Trim())"; return }
    if ((Get-State).last_goal.id -ne [string]$jb.request_id) { Bad 'last_goal did not move on to the newer ask, so the lookup would not use `recent`'; return }
    $r = Ctl @('result', $script:IdA, '--json') 30000
    $j = Json-Of $r.Out
    if ($r.Rc -ne 0) { Bad "result exited $($r.Rc): $($r.Out.Trim()) $($r.Err.Trim())"; return }
    if (-not $j) { Bad "result printed no JSON: $($r.Out.Trim())"; return }
    if ($j.outcome -ne 'completed') { Bad "result outcome is '$($j.outcome)'" }
    if ([string]$j.request_id -ne $script:IdA) { Bad "result is for id '$($j.request_id)', not '$($script:IdA)'" }
    if (-not ([string]$j.result).StartsWith($answerPrefix + $script:TextA)) { Bad "result returned '$($j.result)', not the first ask's answer" }
    $script:Detail = 'found by id after a newer ask'
}
function Check-4 {
    $before = Calls-Count 'answer '
    $fake = '00000000000000000000000000000000'
    $r = Ctl @('result', $fake, '--json') 30000
    if ($r.Rc -ne 6) { Bad "an unknown id exited $($r.Rc), not 6: $($r.Out.Trim()) $($r.Err.Trim())" }
    $j = Json-Of $r.Out
    if (-not $j) { Bad "the reply is not JSON: $($r.Out.Trim()) $($r.Err.Trim())" }
    else {
        if ($j.outcome -ne 'unknown') { Bad "the outcome is '$($j.outcome)', not unknown" }
        if ([string]$j.request_id -ne $fake) { Bad "the reply is for id '$($j.request_id)', not the one asked" }
        if ([string]$j.error -notmatch "don't know whether it finished") { Bad "the plain sentence is missing: '$($j.error)'" }
    }
    if ((Calls-Count 'answer ') -ne $before) { Bad 'looking up an unknown id called the model' }
    $script:Detail = 'exit 6, said it does not know'
}
# Two clients: the first is sent, and the second only once the model has the first one's answer
# step (a barrier, no sleep), so the two overlap. Each must get its own answer and its own id,
# and never see the other's text or id.
function Pair([string]$ta, [string]$tb, [string]$label) {
    $before = Calls-Count 'answer '
    $a = Start-Ctl @('goal', '--wait', '--json', $ta)
    if (-not (Wait-Until 60 { (Calls-Count 'answer ') -ge ($before + 1) })) { Bad "$label`: the model never got the first ask"; Finish-Ctl $a | Out-Null; return }
    $b = Start-Ctl @('goal', '--wait', '--json', $tb)
    $ra = Finish-Ctl $a; $rb = Finish-Ctl $b
    if ($ra.TimedOut -or $rb.TimedOut) { Bad "$label`: an ask did not end in 90 s"; return }
    $ja = Json-Of $ra.Out; $jb = Json-Of $rb.Out
    if ($ra.Rc -ne 0 -or $rb.Rc -ne 0) { Bad "$label`: exit codes $($ra.Rc) and $($rb.Rc): $($ra.Out.Trim()) | $($rb.Out.Trim())"; return }
    if (-not $ja -or -not $jb) { Bad "$label`: a client printed no JSON"; return }
    if ($ja.outcome -ne 'completed' -or $jb.outcome -ne 'completed') { Bad "$label`: outcomes '$($ja.outcome)' and '$($jb.outcome)'" }
    if (-not ([string]$ja.result).StartsWith($answerPrefix + $ta)) { Bad "$label`: client A got '$($ja.result)'" }
    if (-not ([string]$jb.result).StartsWith($answerPrefix + $tb)) { Bad "$label`: client B got '$($jb.result)'" }
    if (-not $ja.request_id -or -not $jb.request_id -or $ja.request_id -eq $jb.request_id) { Bad "$label`: not two different ids: '$($ja.request_id)' '$($jb.request_id)'"; return }
    $ta2 = $ra.Out + $ra.Err; $tb2 = $rb.Out + $rb.Err
    if ($ta2.Contains([string]$jb.request_id)) { Bad "$label`: client A saw client B's request id" }
    if ($tb2.Contains([string]$ja.request_id)) { Bad "$label`: client B saw client A's request id" }
    if ($ta -ne $tb) {
        if ($ta2.Contains($tb)) { Bad "$label`: client A saw client B's text" }
        if ($tb2.Contains($ta)) { Bad "$label`: client B saw client A's text" }
    }
}
function Check-5 {
    Pair 'CLIENT-A alpha' 'CLIENT-B beta' 'different words'
    Pair 'CLIENT-S same words' 'CLIENT-S same words' 'same words'
    $script:Detail = 'two clients, two ids, each its own text (different and same words)'
}

# Check 6. The daemon reads a switch live from friday.env on Windows (features::on). ask-timings is seen
# through timings.jsonl; the daemon looks at the switch at most every 2 s, so each change waits 2.5 s.
function Write-Env([string]$text) {
    $dir = Join-Path (Join-Path $script:P 'roaming') 'friday'
    New-Item -ItemType Directory -Force $dir | Out-Null
    $tmp = Join-Path $dir 'friday.env.tmp'
    [IO.File]::WriteAllText($tmp, $text, $utf8)
    Move-Item -LiteralPath $tmp -Destination (Join-Path $dir 'friday.env') -Force
}
function Timed-Ids {
    @(Lines-Of (PP 'timings.jsonl') | ForEach-Object { try { ($_ | ConvertFrom-Json).goal_id } catch { } } | Where-Object { $_ } | Sort-Object -Unique)
}
function Ask-Id([string]$text) {
    $r = Ctl @('goal', '--wait', '--json', $text)
    $j = Json-Of $r.Out
    if ($r.TimedOut -or $r.Rc -ne 0 -or -not $j -or -not $j.request_id) { Bad "the ask '$text' failed (exit $($r.Rc)): $($r.Out.Trim())"; return $null }
    return [string]$j.request_id
}
function Check-6 {
    $a = Ask-Id 'SW-A switch on'
    if (-not $a) { return }
    if (-not (Wait-Until 15 { (Timed-Ids) -contains $a })) { Bad 'with the switch on the ask was not timed, so the check proves nothing'; return }
    Write-Env "FRIDAY_NOTE=settings`nFRIDAY_FEATURES_OFF=ask-timings`n"
    Start-Sleep -Milliseconds 2500
    $b = Ask-Id 'SW-B switch off through friday.env'
    if (-not $b) { return }
    Write-Env "FRIDAY_NOTE=settings`n"
    Start-Sleep -Milliseconds 2500
    $c = Ask-Id 'SW-C switch on again'
    if (-not $c) { return }
    # C is the barrier: the writer keeps order, so once C is timed a line for B would be there too.
    if (-not (Wait-Until 15 { (Timed-Ids) -contains $c })) { Bad 'turned back on through friday.env the next ask was not timed'; return }
    if ((Timed-Ids) -contains $b) { Bad 'the ask after ask-timings was written off in friday.env was still timed' }
    $script:Detail = 'off then on through friday.env under the running daemon: A timed, B not, C timed'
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

$ok = $false
try {
    Write-Host 'requests: ids and results by id, Windows'
    $script:Fails.Clear()
    if (-not (Up)) {
        $why = (($script:Fails | ForEach-Object { $_ }) -join '; ')
        foreach ($n in '1-every-ask-gets-an-id', '2-wait-follows-the-id', '3-result-by-id', '4-unknown-id-exit-6', '5-two-clients-own-results', '6-switch-through-friday-env') {
            Record $n 'skipped' 0 "no stack: $why"
            Write-Host ("  skipped $n ($why)")
        }
    } else {
        Run-One '1-every-ask-gets-an-id' { Check-1 }
        Run-One '2-wait-follows-the-id' { Check-2 }
        Run-One '3-result-by-id' { Check-3 }
        Run-One '4-unknown-id-exit-6' { Check-4 }
        Run-One '5-two-clients-own-results' { Check-5 }
        Run-One '6-switch-through-friday-env' { Check-6 }
    }
    $rows = @(Lines-Of $RESULTS | ForEach-Object { $f = $_ -split "`t"; [pscustomobject]@{ Name = $f[0]; Result = $f[1]; Ms = $f[2]; Detail = $f[3] } })
    $pass = @($rows | Where-Object { $_.Result -eq 'pass' }).Count
    $fail = @($rows | Where-Object { $_.Result -eq 'fail' }).Count
    $skipped = @($rows | Where-Object { $_.Result -eq 'skipped' }).Count
    $summary = "Windows $pass/6 pass ($fail fail, $skipped skipped)"
    $table = @("### Requests: $summary", '', '| check | result | ms | detail |', '|---|---|---|---|')
    foreach ($r in $rows) { $table += "| $($r.Name) | $($r.Result) | $($r.Ms) | $($r.Detail -replace '\|', '\|') |" }
    Write-Host $summary
    if ($env:GITHUB_STEP_SUMMARY) { [IO.File]::AppendAllText($env:GITHUB_STEP_SUMMARY, (($table -join "`n") + "`n")) }
    Write-Host "results: $RESULTS"
    $ok = ($pass -eq 6 -and $fail -eq 0 -and $skipped -eq 0)
    if (-not $ok) { Write-Host 'FAIL: all 6 checks must pass; a skipped one is not a pass' }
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
