# LiveBench v1, the targets that need hardware (FRIDAY Live roadmap section 20), Windows.
# The twin of tests/hardware/livebench.sh: one JSON line per row of the section-20 target
# table (plus two extra recorded rows) and a human table, so the owner can fill the table for
# this laptop. Every row is PASS, MISS, RECORDED (a number with no numeric target yet: the B0
# baseline) or UNMEASURED. A target a script cannot measure is "UNMEASURED: owner step" with
# the exact manual step in `how`. No latency number is invented: each one comes from
# friday-ctl on this machine.
#
# Read-only by default: it only reads `friday-ctl timings` (stage times of your own recent
# asks, 7 days) and runs measure.ps1's idle state. With -RunAsks it also sends real, harmless
# typed asks to the running daemon (a fixed benign question, a new conversation each, so they
# show in the history): -Answers N asks answered in full (first-word timings) and -Count N asks
# cancelled at once (admission and cancel times). It cancels ONLY its own asks, by the request
# id the daemon gave each (friday-ctl cancel --id <id>), and it refuses to start, and stops,
# when any other goal is running or waiting, checked before every ask. It never starts or
# stops the daemon, never uses panic, and prints only numbers and row names (state.json is
# read only for goal ids, whether a goal is running or waiting, and how an ask ended).
#
# UNVERIFIED on a real machine (never run on Windows by its author; the self-test runs a
# stand-in friday-ctl): the whole script. Timings use a monotonic Stopwatch and include the
# friday-ctl process start.
#
# Usage: pwsh tests/hardware/livebench.ps1 [-RunAsks] [-Count N] [-Answers N] [-IdleSecs N]
#                                         [-Out FILE] [-Ctl PATH] [-Pause S]
#        pwsh tests/hardware/livebench.ps1 -SelfTest
#   -Count      asks to admit then cancel (default 20; p95 of fewer than 20 is the slowest)
#   -Answers    asks to answer in full, for the first-word timing (default 3)
#   -IdleSecs   seconds for the idle row (default 30; 0 skips it)
#   -Pause      seconds between asks (default 1)
# Works in Windows PowerShell 5.1 and PowerShell 7.
param(
    [switch]$RunAsks,
    [int]$Count = 20,
    [int]$Answers = 3,
    [int]$IdleSecs = 30,
    [string]$Out = '',
    [string]$Ctl = '',
    [double]$Pause = 1.0,
    [switch]$SelfTest
)
$ErrorActionPreference = 'Stop'
# Numbers are formatted and parsed with '.' decimals whatever the Windows language is.
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture
$Keys = @('schema', 'tool', 'platform', 'row', 'target', 'unit', 'measured', 'n', 'safe_core_target', 'safe_core', 'instant_target', 'instant', 'how', 'notes')
$Rows = @('admission_reply_p95', 'cancel_ack_p95', 'termination_release', 'panic', 'instant_during_goal', 'visible_ack_p95', 'recording_delay', 'exact_open_dispatch', 'duplicate_dispatch', 'admitted_asks_lost', 'cloud_after_private', 'cancel_behind_approve', 'first_word_free_provider', 'daemon_idle', 'wake_standby', 'wrong_actions', 'whole_answer', 'cancel_to_goal_end')
$Here = Split-Path -Parent $PSCommandPath
function Fail([string]$msg) { [Console]::Error.WriteLine("livebench.ps1: $msg"); exit 2 }
if ($Count -lt 0 -or $Count -gt 200 -or $Answers -lt 0 -or $Answers -gt 20 -or $IdleSecs -lt 0 -or $IdleSecs -gt 3600) { Fail '-Count is 0 to 200, -Answers 0 to 20, -IdleSecs 0 to 3600' }
if ($Pause -lt 0 -or $Pause -gt 60) { Fail '-Pause is 0 to 60 seconds' }

# ---------------------------------------------------------------- self-test ------------------
if ($SelfTest) {
    $exe = (Get-Process -Id $PID).Path
    $work = Join-Path ([IO.Path]::GetTempPath()) ('friday-livebench-selftest-' + [guid]::NewGuid())
    New-Item -ItemType Directory $work | Out-Null
    try {
        # A stand-in friday-ctl and state file: no daemon, no network, nothing of this machine read.
        $state = Join-Path $work 'state.json'
        [IO.File]::WriteAllText($state, '{"current":null}')
        $env:FRIDAY_STATE_FILE = $state
        if ($env:OS -eq 'Windows_NT') {
            $stub = Join-Path $work 'friday-ctl.cmd'
            # the first goal is an answered ask (it finishes at once); later ones stay running until cancelled
            $lines = @(
                '@echo off',
                'if "%1"=="timings" goto timings',
                'if "%1"=="goal" goto goal',
                'if "%1"=="cancel" goto cancel',
                'exit /b 2',
                ':timings',
                'echo   the first word, from the ask: 0.6 s / 0.7 s ^(3^)',
                'echo   the whole answer: 1.2 s / 1.4 s ^(3^)',
                'exit /b 0',
                ':goal',
                'if exist "%FRIDAY_STATE_FILE%.n" goto later',
                'echo.>"%FRIDAY_STATE_FILE%.n"',
                'echo {"current":null,"last_goal":{"id":"goal-1","outcome":"completed"}}>"%FRIDAY_STATE_FILE%"',
                'echo {"request_id":"goal-1"}',
                'exit /b 0',
                ':later',
                'echo {"current":{"active":true,"id":"goal-2"},"last_goal":{"id":"goal-1","outcome":"completed"}}>"%FRIDAY_STATE_FILE%"',
                'echo {"request_id":"goal-2"}',
                'exit /b 0',
                ':cancel',
                'if not "%2"=="--id" exit /b 1',
                'echo {"current":null,"last_goal":{"id":"%3","outcome":"cancelled"}}>"%FRIDAY_STATE_FILE%"',
                'exit /b 0'
            )
            Set-Content -Path $stub -Value $lines -Encoding ASCII
        }
        else {
            # (only so the script can be checked on a Linux box with pwsh)
            $stub = Join-Path $work 'friday-ctl'
            $sh = @'
#!/usr/bin/env bash
S="$FRIDAY_STATE_FILE"; N="$S.n"
case "$1" in
  timings) printf '  the first word, from the ask: 0.6 s / 0.7 s (3)\n  the whole answer: 1.2 s / 1.4 s (3)\n' ;;
  goal)
    if [[ ! -e "$N" ]]; then
      : >"$N"; echo '{"current":null,"last_goal":{"id":"goal-1","outcome":"completed"}}' >"$S"; echo '{"request_id":"goal-1"}'
    else
      echo '{"current":{"active":true,"id":"goal-2"},"last_goal":{"id":"goal-1","outcome":"completed"}}' >"$S"; echo '{"request_id":"goal-2"}'
    fi ;;
  cancel) [[ "$2" == --id && -n "$3" ]] || exit 1
    echo "{\"current\":null,\"last_goal\":{\"id\":\"$3\",\"outcome\":\"cancelled\"}}" >"$S" ;;
  *) exit 2 ;;
esac
'@
            [IO.File]::WriteAllText($stub, $sh)
            chmod +x $stub
        }
        $res = Join-Path $work 'selftest.jsonl'
        $log = & $exe -NoProfile -File $PSCommandPath -RunAsks -Count 3 -Answers 1 -IdleSecs 0 -Pause 0.1 -Ctl $stub -Out $res 2>&1
        if ($LASTEXITCODE -ne 0) { throw "livebench exited with $LASTEXITCODE`n$log" }
        $objs = @(Get-Content $res | ForEach-Object { $_ | ConvertFrom-Json })
        if ($objs.Count -ne $Rows.Count) { throw "expected $($Rows.Count) rows, got $($objs.Count)" }
        foreach ($r in $Rows) {
            $o = $objs | Where-Object { $_.row -eq $r }
            if (-not $o) { throw "row $r is missing" }
            foreach ($k in $Keys) { if (-not ($o.PSObject.Properties.Name -contains $k)) { throw "row $r lacks key $k" } }
        }
        function Get-R($id) { $objs | Where-Object { $_.row -eq $id } }
        $c = Get-R 'cancel_ack_p95'
        # the verdict exists; its speed is not asserted (a slow runner must not flake the test)
        if ($c.n -ne 3 -or @('PASS', 'MISS') -notcontains $c.safe_core -or @('PASS', 'MISS') -notcontains $c.instant) { throw "cancel_ack_p95 unexpected: $($c | ConvertTo-Json -Compress)" }
        $a = Get-R 'admission_reply_p95'
        if ($a.n -ne 3 -or $a.safe_core -ne 'RECORDED') { throw "admission_reply_p95 unexpected" }
        if ((Get-R 'first_word_free_provider').measured -ne 700 -or (Get-R 'first_word_free_provider').n -ne 3) { throw 'first word not read from timings' }
        if ((Get-R 'whole_answer').measured -ne 1400) { throw 'whole answer not read from timings' }
        $p = Get-R 'panic'
        if ($p.safe_core -ne 'UNMEASURED' -or -not $p.how.StartsWith('UNMEASURED: owner step')) { throw 'panic is not an owner step' }
        Write-Host "livebench.ps1 selftest ok: $($Rows.Count) rows, every key present, stub asks measured"
    }
    finally {
        Remove-Item Env:FRIDAY_STATE_FILE -ErrorAction SilentlyContinue
        Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    }
    exit 0
}

# ---------------------------------------------------------------- setup ---------------------
if (-not $Out) {
    $Out = Join-Path ([IO.Path]::GetTempPath()) ("friday-livebench-" + [guid]::NewGuid().ToString('N').Substring(0, 8) + '.jsonl')
    Write-Host "results file: $Out"
}
if (-not $Ctl) {
    $cand = Join-Path $env:LOCALAPPDATA 'Programs\FRIDAY\friday-ctl.exe'
    if (Test-Path $cand) { $Ctl = $cand }
    else { $c = Get-Command friday-ctl -ErrorAction SilentlyContinue; if ($c) { $Ctl = $c.Source } }
}
if (-not $Ctl -or -not (Test-Path $Ctl)) { Fail 'no friday-ctl found (install FRIDAY, or pass -Ctl PATH)' }
$StateJson = $env:FRIDAY_STATE_FILE
if (-not $StateJson) { $StateJson = Join-Path $env:LOCALAPPDATA 'friday\state.json' }
$Ask = 'What does chmod 700 do?'

function Run-Ctl([string[]]$CtlArgs, [int]$TimeoutMs) {
    # Returns @(exit code, stdout). -1 when it ran past the timeout (then it is killed).
    $psi = New-Object Diagnostics.ProcessStartInfo
    $psi.FileName = $Ctl
    $quoted = $CtlArgs | ForEach-Object { if ($_ -match '[\s"]') { '"' + ($_ -replace '"', '\"') + '"' } else { $_ } }
    $psi.Arguments = $quoted -join ' '
    $psi.UseShellExecute = $false
    $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $p = [Diagnostics.Process]::Start($psi)
    $o = $p.StandardOutput.ReadToEndAsync()
    $e = $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit($TimeoutMs)) { try { $p.Kill() } catch { }; return @(-1, '') }
    $p.WaitForExit()
    return @($p.ExitCode, $o.Result)
}
function Get-State { try { Get-Content $StateJson -Raw -ErrorAction Stop | ConvertFrom-Json } catch { $null } }
function Get-Pct([double[]]$v, [int]$p) {
    if ($v.Count -eq 0) { return $null }
    $sorted = $v | Sort-Object
    $i = [int][math]::Ceiling($p / 100.0 * $sorted.Count); if ($i -lt 1) { $i = 1 }
    return [math]::Round($sorted[$i - 1], 1)
}

$Table = New-Object System.Collections.ArrayList
function Row($id, $target, $unit, $measured, $n, $scT, $scV, $inT, $inV, $how, $notes) {
    $o = [ordered]@{
        schema = 1; tool = 'livebench.ps1'; platform = 'windows'; row = $id; target = $target; unit = $unit; measured = $measured; n = $n
        safe_core_target = $scT; safe_core = $scV; instant_target = $inT; instant = $inV; how = $how; notes = $notes
    }
    [IO.File]::AppendAllText($Out, ($o | ConvertTo-Json -Compress) + "`n", (New-Object Text.UTF8Encoding $false))
    [void]$Table.Add(('{0,-26} {1,12} {2,-4} | safe-core {3,-11} {4,-10} | instant {5,-8} {6,-10}' -f $id, $measured, $unit, $scT, $scV, $inT, $inV))
    if ("$how".StartsWith('UNMEASURED')) { [void]$Table.Add("    $how") }
    if ($notes) { [void]$Table.Add("    note: $notes") }
}
function Get-Verdict($value, [string]$target) {
    if ($target -eq '-') { return 'n/a' }
    if ($target -eq 'B0') { return 'RECORDED' }
    if ($target.StartsWith('<')) { if ([double]$value -lt [double]$target.Substring(1)) { return 'PASS' } else { return 'MISS' } }
    return 'n/a'
}

# ---------------------------------------------------------------- the asks ------------------
# Every ask is found, cancelled and waited for BY ITS OWN request id (the one friday-ctl prints
# when the daemon admits it); the global "current goal" is never cancelled.
$adm = New-Object System.Collections.ArrayList
$ack = New-Object System.Collections.ArrayList
$end = New-Object System.Collections.ArrayList
$askNote = ''
$sw = [Diagnostics.Stopwatch]::StartNew()
function Test-Foreign {   # any goal running or waiting (before our ask, anything is foreign)
    $s = Get-State
    if ($null -eq $s) { return $true }   # cannot tell: treat as busy
    $qn = 0
    if ($null -ne $s.queue) { $qn = @($s.queue).Count }
    return ($null -ne $s.current) -or ($qn -gt 0)
}
function Test-ActiveId([string]$id) { $s = Get-State; return ($null -ne $s -and $null -ne $s.current -and $s.current.id -eq $id -and $s.current.active -eq $true) }
function Test-EndedId([string]$id) {
    $s = Get-State
    if ($null -eq $s) { return $false }
    if ($null -ne $s.current -and $s.current.id -eq $id) { return $false }
    if ($null -ne $s.last_goal -and $s.last_goal.id -eq $id) { return $true }
    return (@($s.recent | Where-Object { $_.id -eq $id }).Count -gt 0)
}
function Send-Ask {   # returns the request id, or $null when the ask was not admitted with one
    $r = Run-Ctl @('goal', '--new-conversation', $Ask) 20000
    if ($r[0] -ne 0) { return $null }
    try { $o = [string]$r[1] | ConvertFrom-Json; if ($o.request_id) { return [string]$o.request_id } } catch { }
    return $null
}
function Stop-Own([string]$id) {   # cancel it by id, wait up to 10 s for it to end; $false if it will not
    [void](Run-Ctl @('cancel', '--id', $id) 20000)
    for ($w = 0; $w -lt 200; $w++) { if (Test-EndedId $id) { return $true }; Start-Sleep -Milliseconds 50 }
    [Console]::Error.WriteLine("livebench: could not stop its own ask $id; stopping here (friday-ctl cancel --id $id)")
    return $false
}
if ($RunAsks) {
    if (-not (Test-Path $StateJson)) { [Console]::Error.WriteLine('livebench: no state.json: FRIDAY is not running (this script never starts it)'); exit 3 }
    if (Test-Foreign) { [Console]::Error.WriteLine('livebench: a goal is running or waiting; wait until FRIDAY is idle and run again (nothing was sent)'); exit 3 }
    Write-Host "sending $Answers answered ask(s) and $Count ask(s) cancelled at once (real daemon, real provider; only its own ids are cancelled)"
    $skipped = 0; $failed = 0; $stopped = ''
    for ($i = 0; $i -lt $Answers -and -not $stopped; $i++) {
        if (Test-Foreign) { $stopped = 'another goal started'; break }
        $id = Send-Ask
        if (-not $id) { $failed++; continue }
        $done = $false
        for ($w = 0; $w -lt 240; $w++) { if (Test-EndedId $id) { $done = $true; break }; Start-Sleep -Milliseconds 500 }   # up to 120 s
        if (-not $done) { if (-not (Stop-Own $id)) { $stopped = 'could not stop its own ask'; break } }
        Start-Sleep -Milliseconds ([int]($Pause * 1000))
    }
    for ($i = 0; $i -lt $Count -and -not $stopped; $i++) {
        if (Test-Foreign) { $stopped = 'another goal started'; break }
        $t0 = $sw.Elapsed.TotalMilliseconds
        $id = Send-Ask
        $t1 = $sw.Elapsed.TotalMilliseconds
        if (-not $id) { $failed++; if ($failed -ge 3) { break }; continue }
        for ($w = 0; $w -lt 60; $w++) { if (Test-ActiveId $id) { break }; Start-Sleep -Milliseconds 50 }
        if (-not (Test-ActiveId $id)) {
            $skipped++
            if (-not (Test-EndedId $id)) { if (-not (Stop-Own $id)) { $stopped = 'could not stop its own ask'; break } }
            Start-Sleep -Milliseconds ([int]($Pause * 1000)); continue
        }
        $t2 = $sw.Elapsed.TotalMilliseconds
        $c = Run-Ctl @('cancel', '--id', $id) 20000
        $t3 = $sw.Elapsed.TotalMilliseconds
        $ended = $null
        for ($w = 0; $w -lt 200; $w++) { if (Test-EndedId $id) { $ended = $sw.Elapsed.TotalMilliseconds; break }; Start-Sleep -Milliseconds 50 }
        if ($null -eq $ended) { if (-not (Stop-Own $id)) { $stopped = 'could not stop its own ask'; break } }
        [void]$adm.Add($t1 - $t0)
        if ($c[0] -eq 0) { [void]$ack.Add($t3 - $t2) }
        if ($null -ne $ended) { [void]$end.Add($ended - $t2) }
        Start-Sleep -Milliseconds ([int]($Pause * 1000))
    }
    if ($failed + $skipped -gt 0 -or $stopped) {
        $askNote = "$failed ask(s) failed to be admitted, $skipped finished before they could be cancelled"
        if ($stopped) { $askNote += "; stopped early: $stopped" }
    }

    $v = Get-Pct ([double[]]$adm) 95
    if ($null -eq $v) { Row 'admission_reply_p95' 'Admission reply p95' 'ms' 'n/a' 0 'B0' 'UNMEASURED' '<50' 'UNMEASURED' 'UNMEASURED: no ask was admitted' $askNote }
    else { Row 'admission_reply_p95' 'Admission reply p95' 'ms' $v $adm.Count 'B0' 'RECORDED' '<50' (Get-Verdict $v '<50') 'friday-ctl goal returns once the ask is admitted; includes the friday-ctl process start (an upper bound)' $askNote }
    $v = Get-Pct ([double[]]$ack) 95
    if ($null -eq $v) { Row 'cancel_ack_p95' 'Cancel acknowledged p95' 'ms' 'n/a' 0 '<200' 'UNMEASURED' '<100' 'UNMEASURED' 'UNMEASURED: no cancel was acknowledged' $askNote }
    else { Row 'cancel_ack_p95' 'Cancel acknowledged p95' 'ms' $v $ack.Count '<200' (Get-Verdict $v '<200') '<100' (Get-Verdict $v '<100') 'friday-ctl cancel returns once the daemon acknowledges; includes the process start' $askNote }
    $v = Get-Pct ([double[]]$end) 95
    if ($null -eq $v) { Row 'cancel_to_goal_end' 'Cancel to goal ended p95 (proxy for termination; K6 will report it)' 'ms' 'n/a' 0 'B0' 'UNMEASURED' 'B0' 'UNMEASURED' 'UNMEASURED: no cancelled goal was seen to end' $askNote }
    else { Row 'cancel_to_goal_end' 'Cancel to goal ended p95 (proxy for termination; K6 will report it)' 'ms' $v $end.Count 'B0' 'RECORDED' 'B0' 'RECORDED' 'from the cancel call to state.json showing no current goal, polled every 50 ms (capped at 10 s)' $askNote }
}
else {
    $why = 'UNMEASURED: run again with -RunAsks (it sends real, harmless asks to the running daemon)'
    Row 'admission_reply_p95' 'Admission reply p95' 'ms' 'n/a' 0 'B0' 'UNMEASURED' '<50' 'UNMEASURED' $why ''
    Row 'cancel_ack_p95' 'Cancel acknowledged p95' 'ms' 'n/a' 0 '<200' 'UNMEASURED' '<100' 'UNMEASURED' $why ''
    Row 'cancel_to_goal_end' 'Cancel to goal ended p95 (proxy for termination; K6 will report it)' 'ms' 'n/a' 0 'B0' 'UNMEASURED' 'B0' 'UNMEASURED' $why ''
}

# ---------------------------------------------------------------- timings (read-only) -------
$timings = ''
try { $tr = Run-Ctl @('timings') 60000; $timings = [string]$tr[1] } catch { $timings = '' }
function Get-Stage([string]$label, [string]$what) {
    $m = [regex]::Match($timings, '(?m)^\s*' + [regex]::Escape($label) + ':\s*([0-9.]+) s / ([0-9.]+) s(?:\s*\((\d+)\))?')
    if (-not $m.Success) { return $null }
    if ($what -eq 'n') { if ($m.Groups[3].Success) { return [int]$m.Groups[3].Value } else { return 0 } }
    return [int][math]::Round([double]::Parse($m.Groups[2].Value, [Globalization.CultureInfo]::InvariantCulture) * 1000)
}
$fw = Get-Stage 'the first word, from the ask' 'p95'
$fwn = Get-Stage 'the first word, from the ask' 'n'
if ($null -eq $fw) { Row 'first_word_free_provider' 'First word, free provider (p95)' 'ms' 'n/a' 0 'B0' 'UNMEASURED' '-' 'n/a' "UNMEASURED: owner step. Ask 5 typed questions with Win+Y, then run: friday-ctl timings, and copy the line 'the first word, from the ask'" 'no stage times recorded in the last 7 days' }
else { Row 'first_word_free_provider' 'First word, free provider (p95)' 'ms' $fw $fwn 'B0' 'RECORDED' '-' 'n/a' 'friday-ctl timings, last 7 days of this machine''s asks, rounded to 0.1 s; n is the number of asks it counted' 'covers your recent asks, not only this run' }
$wa = Get-Stage 'the whole answer' 'p95'
$wan = Get-Stage 'the whole answer' 'n'
if ($null -eq $wa) { Row 'whole_answer' 'Whole answer (p95)' 'ms' 'n/a' 0 'B0' 'UNMEASURED' '-' 'n/a' "UNMEASURED: owner step. Same as first word: the line 'the whole answer' of friday-ctl timings" 'no stage times recorded in the last 7 days' }
else { Row 'whole_answer' 'Whole answer (p95)' 'ms' $wa $wan 'B0' 'RECORDED' '-' 'n/a' 'friday-ctl timings, last 7 days, rounded to 0.1 s' '' }

# ---------------------------------------------------------------- idle (measure.ps1) ---------
$idleTitle = 'Daemon idle (CPU < 0.5%, < 150 MB on Windows)'
if ($IdleSecs -gt 0) {
    $exe = (Get-Process -Id $PID).Path
    $idleOut = Join-Path ([IO.Path]::GetTempPath()) ('friday-livebench-idle-' + [guid]::NewGuid().ToString('N').Substring(0, 8) + '.jsonl')
    try {
        & $exe -NoProfile -File (Join-Path $Here 'measure.ps1') idle-wake-off -Secs $IdleSecs -Room livebench -Ctl $Ctl -Out $idleOut *> $null
        $rc = $LASTEXITCODE
        $idle = $null
        if ($rc -eq 0 -and (Test-Path $idleOut)) { $idle = (Get-Content $idleOut -Raw) | ConvertFrom-Json }
        $dc = 0.0; $dr = 0.0
        $numeric = $false
        if ($null -ne $idle -and $idle.status -eq 'ok') {
            $inv = [Globalization.CultureInfo]::InvariantCulture
            $numeric = [double]::TryParse([string]$idle.daemon_cpu_pct_avg, [Globalization.NumberStyles]::Float, $inv, [ref]$dc) -and [double]::TryParse([string]$idle.daemon_rss_mb_max, [Globalization.NumberStyles]::Float, $inv, [ref]$dr)
        }
        if ($numeric) {
            # the budget is the DAEMON's (idle.ps1 watches only it): judge the daemon-only numbers
            $ok = 'PASS'
            if ($dc -ge 0.5) { $ok = 'MISS' }
            if ($dr -ge 150) { $ok = 'MISS' }
            $note = 'the wakeup budget is not judged on Windows (no verified counter)'
            if ($idle.preconditions -ne 'met') { $note += "; state check: $($idle.preconditions)" }
            Row 'daemon_idle' $idleTitle 'cpu% / MB' "daemon cpu=$dc rss=$dr; whole tree cpu=$($idle.cpu_pct_avg) rss=$($idle.rss_mb_max)" 0 'unchanged' $ok 'unchanged' $ok "measure.ps1 idle-wake-off for ${IdleSecs}s; judged on the friday-daemon process alone (the budget's scope, as idle.ps1); memory is the largest working set seen; the whole-tree numbers are recorded, not judged" $note
        }
        else { Row 'daemon_idle' $idleTitle 'cpu% / MB' 'n/a' 0 'unchanged' 'UNMEASURED' 'unchanged' 'UNMEASURED' 'UNMEASURED: measure.ps1 did not see the daemon process or could not read its numbers. Run: pwsh tests/hardware/measure.ps1 idle-wake-off -Secs 60' '' }
    }
    finally { Remove-Item $idleOut -ErrorAction SilentlyContinue }
}
else { Row 'daemon_idle' $idleTitle 'cpu% / MB' 'n/a' 0 'unchanged' 'UNMEASURED' 'unchanged' 'UNMEASURED' 'UNMEASURED: owner step. Run: pwsh tests/hardware/measure.ps1 idle-wake-off -Secs 60 (skipped here: -IdleSecs 0)' '' }

# ---------------------------------------------------------------- owner steps ---------------
function Owner([string]$id, [string]$target, [string]$sc, [string]$in, [string]$step) {
    $iv = 'UNMEASURED'; if ($in -eq 'n/a') { $iv = 'n/a' }
    Row $id $target '-' 'n/a' 0 $sc 'UNMEASURED' $in $iv "UNMEASURED: owner step. $step" ''
}
Owner 'termination_release' 'Termination / release' 'reported per state' 'measured' 'The daemon does not report termination and release until K6 lands. After K6: run a goal with a desktop step, run friday-ctl cancel, and write down the acknowledged, terminated and released states it reports and the time between them.'
Owner 'panic' 'Panic' 'unchanged (immediate Linux, about 2 s Windows)' 'unchanged' 'Start a goal, then run: friday-ctl panic on while screen-recording at 60 fps or timing with a stopwatch. Note the time until the goal and voice stop. Then run: friday-ctl panic off. Run it yourself; scripts never run panic.'
Owner 'instant_during_goal' 'Instant answer during a 30 s goal' 'Linux measured' '< 300 ms on both' 'Start a goal that runs about 30 s (a long research ask). During it press Win+Y, ask ''what time is it'', and record, at 60 fps, the time from Enter to the answer on screen. 5 runs. On Windows today the second ask queues behind the first. Not scriptable until the model-free instant path (I8) exists.'
Owner 'visible_ack_p95' 'Visible ack after press p95' 'B0' '< 100 ms' 'Record the screen at 60 fps (or a phone in slow motion), press Win+Y 20 times, count the frames from the key press to the ask box showing, convert to ms, and write the 19th slowest of 20.'
Owner 'recording_delay' 'Recording delay' '400 ms' '0' 'Hold Win+Y (talk) and start saying ''one two three four'' exactly as you press. 10 runs: write down how many words are lost at the start (today''s 400 ms delay loses about one). Target is none lost. Audio: use your own voice, nothing is recorded or kept.'
Owner 'exact_open_dispatch' 'Exact open dispatch' 'unchanged' '< 150 ms, 0 model calls' 'Not present until I2 (and gate G12, Windows CI). After: close the app, ask ''open <app>'', record at 60 fps the time from Enter to its window showing, and confirm in friday-ctl timings that no model call was made.'
Owner 'duplicate_dispatch' 'Duplicate dispatch after a failure' '0' '0' 'No hardware measurement: gate G2 is proven in CI (K7 tests). Record the CI run (green) of the release commit here.'
Owner 'admitted_asks_lost' 'Admitted asks lost under flood' '0' '0' 'No hardware measurement: gate G1 is proven in CI (K1-K3, K11 flood tests). Record the CI run (green) of the release commit here.'
Owner 'cloud_after_private' 'Cloud requests after private on starts' '0' '0' 'Run: friday-ctl private on, then ask three typed questions with Win+Y. Open the sent log (tray menu, or friday-ctl sent if your build has it) and check there is no AI-request line after the private-on time. Gate G6 is also proven in CI.'
Owner 'cancel_behind_approve' 'Cancel behind an approve' '< 1 s CI' 'n/a' 'A CI target (K4 test), not a hardware measurement. Record the CI run (green) of the release commit here.'
Owner 'wake_standby' 'Wake standby' '8 states measured' 'owner budget' 'Run tests/hardware/measure.ps1 for the 8 states, quiet room and talk/TV room (docs/HARDWARE-PASS-2026-12-15.md, section E2). The budget decision (gate G10) is the owner''s, made from those numbers.'
Owner 'wrong_actions' 'Wrong or unauthorised actions' '0' '0' 'No hardware measurement: gates G4 (K8) and the safety scenarios are proven in CI. During the whole hardware pass, write down any action FRIDAY took that you did not ask for; none is the result.'

Write-Host ''
$Table | ForEach-Object { Write-Host $_ }
Write-Host ''
Write-Host "rows written to $Out"
