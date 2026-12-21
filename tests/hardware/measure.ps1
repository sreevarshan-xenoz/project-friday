# Hardware measurement, Windows (FRIDAY Live roadmap H1, section 21: wake-standby states).
# The twin of tests/hardware/measure.sh. Samples the FRIDAY process tree that is ALREADY
# RUNNING (the installed MSI: friday-daemon, friday-tray, friday-windows-host, friday-ctl
# listen ..., whisper-cli, riff) for one named state and prints one JSON line (also appended to
# the results file) plus a one-row table. It only reads process counters, performance counters
# and the registry; it never starts, stops or restarts FRIDAY, never records audio or the
# screen, and prints numbers and role names only (no tokens, no state.json, no paths).
#
# UNVERIFIED on a real machine (written from the documentation, never run on Windows by its
# author; the self-test only checks the shape of the result):
#   wakeups     the sum of '\Thread(<name>*)\Context Switches/sec' per FRIDAY process name, one
#               Get-Counter second per sample; "unsupported" when the counter cannot be read
#               (a localised Windows, no counter service). Not split into voluntary/not.
#   memory      "rss" is the working set; "pss" is PrivateMemorySize64 (Windows has no PSS).
#   microphone  the CapabilityAccessManager registry record (what listen.rs already reads)
#   battery     root\WMI BatteryStatus (RemainingCapacity in mWh); RAPL is "n/a" on Windows
#
# Usage: pwsh tests/hardware/measure.ps1 <state> [-Secs N] [-Delay N] [-Interval N] [-Room R]
#                                       [-Out FILE] [-Ctl PATH] [-StandIn PID]
#        pwsh tests/hardware/measure.ps1 -SelfTest
#   state     idle-wake-off | detector-alone | prefilter | complete-standby | active-listening |
#             speech-recognition | conversation | recovery-60s | recovery-5min
#   -Secs     how long to sample (default 60)
#   -Delay    wait this long before sampling (recovery-60s: 60, recovery-5min: 300; else 0)
#   -Interval seconds between samples (default 1, never below 1)
#   -Room     free label for the table (quiet, talk-tv, ...): letters, digits, dash only
#   -Out      results file, appended (default: a new file in the temp folder, printed)
#   -Ctl      path to friday-ctl.exe (default: the install folder, else PATH)
#   -StandIn  measure this process id (and its children) instead of FRIDAY: for tests
# Works in Windows PowerShell 5.1 and PowerShell 7.
# Exit: 0 measured (a state whose feature is not present is a result, not an error),
#       2 bad usage, 3 no FRIDAY daemon is running.
param(
    [Parameter(Position = 0)][string]$State = '',
    [int]$Secs = 60,
    [int]$Delay = -1,
    [int]$Interval = 1,
    [string]$Room = '',
    [string]$Out = '',
    [string]$Ctl = '',
    [int]$StandIn = 0,
    [switch]$SelfTest
)
$ErrorActionPreference = 'Stop'
# Numbers are formatted and parsed with '.' decimals whatever the Windows language is.
[Threading.Thread]::CurrentThread.CurrentCulture = [Globalization.CultureInfo]::InvariantCulture

$States = @('idle-wake-off', 'detector-alone', 'prefilter', 'complete-standby', 'active-listening', 'speech-recognition', 'conversation', 'recovery-60s', 'recovery-5min')
# Every key of a result line: the self-test (and the doc) check this list.
$Keys = @('schema', 'tool', 'platform', 'state', 'room', 'status', 'reason', 'preconditions', 'friday_version', 'unix_start', 'delay_s', 'secs', 'samples', 'cores', 'roles', 'procs_seen', 'cpu_pct_avg', 'cpu_pct_interval_max', 'wakeups_per_s', 'wakeups_voluntary_per_s', 'daemon_cpu_pct_avg', 'daemon_wakeups_voluntary_per_s', 'daemon_rss_mb_max', 'rss_mb_avg', 'rss_mb_max', 'pss_mb_avg', 'pss_mb_max', 'mic', 'mic_held_checks', 'mic_checks', 'mic_other_clients_max', 'battery_status', 'battery_discharge_mwh', 'battery_power_w', 'rapl_pkg_w', 'notes')

function Fail([string]$msg) { [Console]::Error.WriteLine("measure.ps1: $msg"); exit 2 }

# ---------------------------------------------------------------- self-test ------------------
if ($SelfTest) {
    $exe = (Get-Process -Id $PID).Path
    $work = Join-Path ([IO.Path]::GetTempPath()) ('friday-measure-selftest-' + [guid]::NewGuid())
    New-Item -ItemType Directory $work | Out-Null
    $kid = Start-Process $exe -ArgumentList '-NoProfile', '-Command', 'Start-Sleep -Seconds 30' -PassThru -WindowStyle Hidden
    try {
        $res = Join-Path $work 'selftest.jsonl'
        $log = & $exe -NoProfile -File $PSCommandPath idle-wake-off -StandIn $kid.Id -Secs 3 -Delay 0 -Room selftest -Out $res 2>&1
        if ($LASTEXITCODE -ne 0) { throw "the sampler exited with $LASTEXITCODE`n$log" }
        $lines = @(Get-Content $res)
        if ($lines.Count -ne 1) { throw "expected exactly one result line, got $($lines.Count)" }
        $obj = $lines[0] | ConvertFrom-Json
        foreach ($k in $Keys) {
            if (-not ($obj.PSObject.Properties.Name -contains $k)) { throw "key $k is missing: $($lines[0])" }
        }
        if ($obj.status -ne 'ok') { throw "status is $($obj.status), not ok" }
        if ([int]$obj.samples -lt 1) { throw 'no samples taken' }
        # a bad state is a usage error and writes nothing
        $bad = Join-Path $work 'bad.jsonl'
        & $exe -NoProfile -File $PSCommandPath no-such-state -StandIn $kid.Id -Out $bad 2>&1 | Out-Null
        if ($LASTEXITCODE -ne 2 -or (Test-Path $bad)) { throw "a bad state did not exit 2 (got $LASTEXITCODE)" }
        Write-Host "measure.ps1 selftest ok: one well-formed result line with all $($Keys.Count) keys"
    }
    finally {
        if ($null -ne $kid -and -not $kid.HasExited) { $kid.Kill() }
        Remove-Item $work -Recurse -Force -ErrorAction SilentlyContinue
    }
    exit 0
}

# ---------------------------------------------------------------- arguments -----------------
if (-not $State) { Fail "name a state: $($States -join ' | ') (or -SelfTest)" }
if ($States -notcontains $State) { Fail "unknown state '$State' (one of: $($States -join ', '))" }
if ($Delay -lt 0) {
    if ($State -eq 'recovery-60s') { $Delay = 60 } elseif ($State -eq 'recovery-5min') { $Delay = 300 } else { $Delay = 0 }
}
if ($Interval -lt 1) { Fail '-Interval is at least 1 second' }
if ($Secs -lt 1 -or $Secs -gt 7200) { Fail '-Secs is 1 to 7200' }
if ($Delay -gt 3600) { Fail '-Delay is at most 3600' }
if ($Room -and $Room -notmatch '^[A-Za-z0-9-]+$') { Fail '-Room takes letters, digits and dashes only' }
if ($StandIn -ne 0 -and -not (Get-Process -Id $StandIn -ErrorAction SilentlyContinue)) { Fail "no process $StandIn" }
if (-not $Out) {
    $Out = Join-Path ([IO.Path]::GetTempPath()) ("friday-measure-" + [guid]::NewGuid().ToString('N').Substring(0, 8) + '.jsonl')
    Write-Host "results file: $Out"
}
if (-not $Ctl) {
    $cand = Join-Path $env:LOCALAPPDATA 'Programs\FRIDAY\friday-ctl.exe'
    if (Test-Path $cand) { $Ctl = $cand }
    else { $c = Get-Command friday-ctl -ErrorAction SilentlyContinue; if ($c) { $Ctl = $c.Source } }
}

# ---------------------------------------------------------------- what is measured ----------
# The program names of each role. friday-ctl's role comes from its command line.
$NameRole = @{
    'friday-daemon' = 'daemon'; 'friday-tray' = 'tray'; 'friday-windows-host' = 'host'
    'whisper-cli' = 'recognizer'; 'riff' = 'riff'
}
function Get-Tree {
    # Returns objects { Key; Id; Role; Name; Cpu (seconds); Ws; Priv } for the processes of this moment.
    $out = New-Object System.Collections.ArrayList
    if ($StandIn -ne 0) {
        $kids = @()
        try { $kids = @(Get-CimInstance Win32_Process -Filter "ParentProcessId=$StandIn" -ErrorAction Stop | ForEach-Object { $_.ProcessId }) } catch { $kids = @() }
        $ids = @($StandIn) + $kids
        $procs = @(Get-Process -Id $ids -ErrorAction SilentlyContinue)
        foreach ($p in $procs) { [void]$out.Add((New-Entry $p 'standin')) }
        return , $out
    }
    $names = @($NameRole.Keys) + @('friday-ctl', 'sherpa-onnx-offline')
    $procs = @(Get-Process -Name $names -ErrorAction SilentlyContinue)
    $ctlCmd = @{}
    if (@($procs | Where-Object { $_.ProcessName -eq 'friday-ctl' }).Count -gt 0) {
        foreach ($c in @(Get-CimInstance Win32_Process -Filter "Name='friday-ctl.exe'" -ErrorAction SilentlyContinue)) { $ctlCmd[[int]$c.ProcessId] = [string]$c.CommandLine }
    }
    foreach ($p in $procs) {
        $role = ''
        if ($p.ProcessName -eq 'friday-ctl') {
            $cl = [string]$ctlCmd[[int]$p.Id]
            if ($cl -match ' listen wake') { $role = 'wake-listener' }
            elseif ($cl -match ' listen spotter') { $role = 'detector' }
            elseif ($cl -match ' listen ') { $role = 'voice-helper' }
        }
        elseif ($p.ProcessName -like 'sherpa-onnx*') { $role = 'recognizer' }
        else { $role = $NameRole[$p.ProcessName] }
        if ($role) { [void]$out.Add((New-Entry $p $role)) }
    }
    return , $out
}
function New-Entry($p, [string]$role) {
    $start = 0
    try { $start = $p.StartTime.Ticks } catch { $start = 0 }
    $cpu = 0.0
    try { $cpu = $p.TotalProcessorTime.TotalSeconds } catch { $cpu = 0.0 }
    [pscustomobject]@{ Key = "$($p.Id):$start"; Id = $p.Id; Role = $role; Name = $p.ProcessName; Cpu = $cpu; Ws = $p.WorkingSet64; Priv = $p.PrivateMemorySize64 }
}

# ---------------------------------------------------------------- readers -------------------
$MicRoot = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\microphone'
function Get-Mic {
    # returns @(held 0/1/-1, others). -1 = cannot tell.
    try { if (-not (Test-Path $MicRoot)) { return @(-1, 0) } } catch { return @(-1, 0) }
    $now = [DateTime]::UtcNow.ToFileTimeUtc()
    $held = 0; $others = 0
    $keys = @()
    $keys += @(Get-ChildItem $MicRoot -ErrorAction SilentlyContinue | Where-Object { $_.PSChildName -ne 'NonPackaged' })
    $np = Join-Path $MicRoot 'NonPackaged'
    if (Test-Path $np) { $keys += @(Get-ChildItem $np -ErrorAction SilentlyContinue) }
    foreach ($k in $keys) {
        $v = Get-ItemProperty $k.PSPath -ErrorAction SilentlyContinue
        if ($null -eq $v -or $null -eq $v.LastUsedTimeStart) { continue }
        if ($null -eq $v.LastUsedTimeStop) { continue }
        $inUse = ([int64]$v.LastUsedTimeStop -eq 0) -and ($now - [int64]$v.LastUsedTimeStart -lt 12 * 3600 * 10000000)
        if (-not $inUse) { continue }
        if ($k.PSChildName -match '#(friday-ctl|friday-daemon|friday-tray|friday-windows-host)\.exe$') { $held = 1 } else { $others++ }   # the name is never printed
    }
    return @($held, $others)
}
function Get-Battery {
    # returns @(status, remaining mWh) or @('n/a', 0)
    try {
        $b = @(Get-CimInstance -Namespace root/WMI -ClassName BatteryStatus -ErrorAction Stop)
        if ($b.Count -eq 0) { return @('n/a', 0) }
        $st = 'Idle'
        if ($b[0].Discharging) { $st = 'Discharging' } elseif ($b[0].Charging) { $st = 'Charging' }
        $mwh = 0
        foreach ($x in $b) { $mwh += [int64]$x.RemainingCapacity }
        return @($st, $mwh)
    }
    catch { return @('n/a', 0) }
}

$Req = @{
    'idle-wake-off' = @('daemon'); 'detector-alone' = @('daemon', 'wake-listener', 'detector')
    'prefilter' = @('daemon', 'wake-listener', 'detector'); 'complete-standby' = @('daemon', 'wake-listener')
    'active-listening' = @('daemon', 'wake-listener'); 'speech-recognition' = @('daemon', 'recognizer')
    'conversation' = @('daemon', 'wake-listener'); 'recovery-60s' = @('daemon'); 'recovery-5min' = @('daemon')
}
$Forbid = @{
    'idle-wake-off' = @('wake-listener', 'detector', 'recognizer'); 'detector-alone' = @('recognizer')
    'recovery-60s' = @('recognizer', 'voice-helper'); 'recovery-5min' = @('recognizer', 'voice-helper')
}

$res = [ordered]@{
    schema = 1; tool = 'measure.ps1'; platform = 'windows'; state = $State; room = $(if ($Room) { $Room } else { 'unlabelled' })
    status = 'ok'; reason = 'measured'; preconditions = 'n/a'; friday_version = 'unknown'
    unix_start = [int64][DateTimeOffset]::UtcNow.ToUnixTimeSeconds(); delay_s = $Delay; secs = $Secs; samples = 0
    cores = [Environment]::ProcessorCount; roles = 'none'; procs_seen = 0
    cpu_pct_avg = 'n/a'; cpu_pct_interval_max = 'n/a'; wakeups_per_s = 'unsupported'; wakeups_voluntary_per_s = 'unsupported'
    daemon_cpu_pct_avg = 'n/a'; daemon_wakeups_voluntary_per_s = 'unsupported'; daemon_rss_mb_max = 'n/a'
    rss_mb_avg = 'n/a'; rss_mb_max = 'n/a'; pss_mb_avg = 'n/a'; pss_mb_max = 'n/a'
    mic = 'unknown'; mic_held_checks = 0; mic_checks = 0; mic_other_clients_max = 0
    battery_status = 'n/a'; battery_discharge_mwh = 'n/a'; battery_power_w = 'n/a'; rapl_pkg_w = 'n/a'; notes = ''
}
function Write-Result([string]$why) {
    $line = $res | ConvertTo-Json -Compress
    [IO.File]::AppendAllText($Out, $line + "`n", (New-Object Text.UTF8Encoding $false))
    Write-Host ('{0,-19} {1,-10} {2,-11} {3,7} {4,8} {5,8} {6,8} {7,-14} {8}' -f 'STATE', 'ROOM', 'STATUS', 'CPU%', 'WAKE/s', 'RSS_MB', 'PRIV_MB', 'MIC', 'PRECONDITIONS')
    Write-Host ('{0,-19} {1,-10} {2,-11} {3,7} {4,8} {5,8} {6,8} {7,-14} {8}' -f $res.state, $res.room, $why, $res.cpu_pct_avg, $res.wakeups_per_s, $res.rss_mb_avg, $res.pss_mb_avg, $res.mic, $res.preconditions)
    if ($res.notes) { Write-Host "note: $($res.notes)" }
    Write-Host "result appended to $Out"
}

if ($Ctl -and (Test-Path $Ctl)) {
    try {
        $v = (& $Ctl --version 2>$null | Select-Object -First 1)
        $res.friday_version = ([string]$v -replace '[^A-Za-z0-9. _-]', '').Trim()
        if ($res.friday_version.Length -gt 40) { $res.friday_version = $res.friday_version.Substring(0, 40) }
        if (-not $res.friday_version) { $res.friday_version = 'unknown' }
    }
    catch { }
}

# A daemon must be running (we measure it, we never start it).
$tree0 = Get-Tree
if ($StandIn -eq 0 -and @($tree0 | Where-Object { $_.Role -eq 'daemon' }).Count -eq 0) {
    $res.status = 'no-daemon'; $res.reason = 'no FRIDAY daemon is running'
    $res.notes = 'no friday-daemon process is running; start FRIDAY (Start menu) and run this again (this script never starts it)'
    Write-Result 'no-daemon'
    exit 3
}

# A state whose feature is not present is a result, so a later run needs no script change.
if ($StandIn -eq 0 -and ($State -eq 'detector-alone' -or $State -eq 'prefilter')) {
    $st = ''
    if ($Ctl -and (Test-Path $Ctl)) { try { $st = (& $Ctl listen prefilter status 2>&1 | Out-String) } catch { $st = '' } }
    if ($st -notmatch 'Installed: yes') {
        $res.status = 'unsupported'; $res.reason = 'feature not present'
        $res.notes = 'the wake pre-filter is not on Windows yet; rerun after it is'
        Write-Result 'unsupported'
        exit 0
    }
}

if ($Delay -gt 0) { Write-Host "waiting ${Delay}s before sampling ($State)"; Start-Sleep -Seconds $Delay }
Write-Host "sampling $State for ${Secs}s every ${Interval}s"

# ---------------------------------------------------------------- sampling ------------------
$base = @{}; $last = @{}; $rolesSeen = @{}
$n = [math]::Max(1, [int][math]::Floor($Secs / $Interval))
$cpuTotals = New-Object System.Collections.ArrayList   # @(elapsed s, total cpu s)
$wsList = New-Object System.Collections.ArrayList
$dCpu = New-Object System.Collections.ArrayList   # @(elapsed s, the daemon's cpu s)
$dWsList = New-Object System.Collections.ArrayList
$keyRole = @{}
$privList = New-Object System.Collections.ArrayList
$rates = New-Object System.Collections.ArrayList
$micChecks = 0; $micHeld = 0; $micOther = 0; $micKnown = $false
$useCounter = ($StandIn -eq 0)
$bat0 = Get-Battery
$sw = [Diagnostics.Stopwatch]::StartNew()
for ($i = 0; $i -le $n; $i++) {
    $slotStart = $sw.Elapsed.TotalSeconds
    $tree = if ($i -eq 0) { $tree0 } else { Get-Tree }
    $ws = 0.0; $priv = 0.0; $dwsNow = 0.0
    foreach ($e in $tree) {
        $rolesSeen[$e.Role] = $true; $keyRole[$e.Key] = $e.Role
        if ($e.Role -eq 'daemon' -or $e.Role -eq 'standin') { $dwsNow += $e.Ws }
        if (-not $base.ContainsKey($e.Key)) { if ($i -eq 0) { $base[$e.Key] = $e.Cpu } else { $base[$e.Key] = 0.0 } }
        $last[$e.Key] = $e.Cpu
        $ws += $e.Ws; $priv += $e.Priv
    }
    $tot = 0.0
    $dtot = 0.0
    foreach ($k in $base.Keys) {
        $tot += ($last[$k] - $base[$k])   # exited processes keep their last value
        if ($keyRole[$k] -eq 'daemon' -or $keyRole[$k] -eq 'standin') { $dtot += ($last[$k] - $base[$k]) }
    }
    [void]$dCpu.Add(@($sw.Elapsed.TotalSeconds, $dtot)); [void]$dWsList.Add($dwsNow / 1MB)
    [void]$cpuTotals.Add(@($sw.Elapsed.TotalSeconds, $tot))
    [void]$wsList.Add($ws / 1MB); [void]$privList.Add($priv / 1MB)
    if ($i -eq 0 -or $i -eq $n -or ($i % 5) -eq 0) {
        $m = Get-Mic
        if ($m[0] -ge 0) { $micKnown = $true; $micChecks++; if ($m[0] -eq 1) { $micHeld++ }; if ($m[1] -gt $micOther) { $micOther = $m[1] } }
    }
    if ($i -lt $n) {
        if ($useCounter) {
            # One Get-Counter call takes about its sample interval (1 s): it is this sample's sleep.
            $names = @($tree | ForEach-Object { $_.Name } | Sort-Object -Unique)
            $paths = @($names | ForEach-Object { "\Thread($_*)\Context Switches/sec" })
            if ($paths.Count -gt 0) {
                try {
                    $c = Get-Counter -Counter $paths -ErrorAction Stop
                    $sum = 0.0
                    foreach ($s in $c.CounterSamples) { $sum += $s.CookedValue }
                    [void]$rates.Add($sum)
                }
                catch { $useCounter = $false }
            }
        }
        $left = ($slotStart + $Interval) - $sw.Elapsed.TotalSeconds
        if ($left -gt 0.02) { Start-Sleep -Milliseconds ([int]($left * 1000)) }
    }
}
$bat1 = Get-Battery

# ---------------------------------------------------------------- results -------------------
$first = $cpuTotals[0]; $lastT = $cpuTotals[$cpuTotals.Count - 1]
$dt = $lastT[0] - $first[0]; if ($dt -le 0) { $dt = 1 }
$res.cpu_pct_avg = [math]::Round(($lastT[1] - $first[1]) / $dt * 100, 2)
$mx = 0.0
for ($j = 1; $j -lt $cpuTotals.Count; $j++) {
    $d = $cpuTotals[$j][0] - $cpuTotals[$j - 1][0]
    if ($d -gt 0) { $x = ($cpuTotals[$j][1] - $cpuTotals[$j - 1][1]) / $d * 100; if ($x -gt $mx) { $mx = $x } }
}
$res.cpu_pct_interval_max = [math]::Round($mx, 2)
$res.samples = $cpuTotals.Count
$res.procs_seen = $base.Count
$res.roles = $(if ($rolesSeen.Count -gt 0) { (@($rolesSeen.Keys) | Sort-Object) -join ',' } else { 'none' })
if ($rolesSeen.ContainsKey('daemon') -or $rolesSeen.ContainsKey('standin')) {
    $dFirst = $dCpu[0]; $dLast = $dCpu[$dCpu.Count - 1]
    $res.daemon_cpu_pct_avg = [math]::Round(($dLast[1] - $dFirst[1]) / $dt * 100, 2)
    $res.daemon_rss_mb_max = [math]::Round((($dWsList | Measure-Object -Maximum).Maximum), 1)
}
$res.rss_mb_avg = [math]::Round((($wsList | Measure-Object -Average).Average), 1)
$res.rss_mb_max = [math]::Round((($wsList | Measure-Object -Maximum).Maximum), 1)
$res.pss_mb_avg = [math]::Round((($privList | Measure-Object -Average).Average), 1)
$res.pss_mb_max = [math]::Round((($privList | Measure-Object -Maximum).Maximum), 1)
$notes = 'pss fields are PrivateMemorySize64 (Windows has no PSS); rss is the working set'
if ($rates.Count -gt 0) {
    $res.wakeups_per_s = [math]::Round((($rates | Measure-Object -Average).Average), 1)
    $notes += '; wakeups are context switches per second of the FRIDAY threads, a 1 s window per sample (UNVERIFIED counter)'
}
elseif ($StandIn -ne 0) { $notes += '; wakeups are not sampled for a stand-in process' }
else { $notes += '; wakeups: the context-switch counter could not be read (unsupported)' }
$res.mic_checks = $micChecks; $res.mic_held_checks = $micHeld; $res.mic_other_clients_max = $micOther
if ($micKnown) {
    if ($micHeld -eq $micChecks) { $res.mic = 'held-throughout' } elseif ($micHeld -gt 0) { $res.mic = 'held-sometimes' } else { $res.mic = 'not-held' }
}
if ($bat0[0] -ne 'n/a' -and $bat1[0] -ne 'n/a') {
    $res.battery_status = "$($bat0[0])/$($bat1[0])"
    $res.battery_discharge_mwh = [math]::Round(($bat0[1] - $bat1[1]), 1)
    if ($bat0[0] -eq 'Discharging' -and $bat1[0] -eq 'Discharging') {
        $res.battery_power_w = [math]::Round((($bat0[1] - $bat1[1]) / 1000.0) / ($dt / 3600.0), 2)
    }
    else { $notes += '; battery was not discharging the whole time: power not computed' }
}
$res.notes = $notes

$pre = 'met'; $miss = ''; $extra = ''
foreach ($r in @($Req[$State])) { if ($r -and -not $rolesSeen.ContainsKey($r)) { $miss += " $r" } }
foreach ($r in @($Forbid[$State])) { if ($r -and $rolesSeen.ContainsKey($r)) { $extra += " $r" } }
if ($StandIn -ne 0) { $pre = 'skipped (stand-in process)' }
elseif ($miss -or $extra) {
    $pre = 'MISMATCH:'
    if ($miss) { $pre += " missing$miss" }
    if ($extra) { $pre += " unexpected$extra" }
}
$res.preconditions = $pre
Write-Result 'ok'
