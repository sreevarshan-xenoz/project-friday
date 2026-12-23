# End-to-end window evidence for an exact open on Windows (FRIDAY Live I13, the Windows twin of
# tests/e2e/launch-seen.sh; docs/roadmap/friday-live.md section 9), hermetic like open.ps1: the
# real daemon and friday-ctl on a private profile, the REAL friday-windows-host.exe on made-up
# Start menu folders (FRIDAY_TEST_APP_DIRS, FRIDAY_TEST_PLACES: the machine's own menu is never
# read), and as every target a copy of a FIXTURE program that can open a plain window (never an app
# of the person): its mode is a file beside it (window, none, gate:<file>, splash, spawn:<exe>,
# single-raise, single-new), and it appends to <name>.ran and <name>.shown. Nothing is proved by a
# sleep: the host's answer, a log line or a file the fixture writes is the barrier. It requires:
#   the host, driven directly over its pipe (openstart with a watch id, then watchwindow):
#   - a new normal window of the started program: seen, with the host's own time,
#   - no window; a window that opens after the bound; a splash (a captionless popup); a window of
#     ANOTHER program (the target starts a different one): not seen,
#   - an already running single-instance app that only raises its old window: not seen; one that
#     opens a NEW window through its running process: seen,
#   - the connection closing during the wait (a cancel, the daemon gone): the watch ends at once, and
#     other host calls are served while a watch waits; a fifth watch connection is refused; at rest no
#     watch is open (the hook removed and its thread ended),
#   the daemon on the real host:
#   - "open X" answers at once ("Requested the launch of X.", dispatched, 0 model calls) and the
#     SAME request becomes verified, "X opened.", with evidence, an I0 verification line, and no
#     window title in the log or state.json; no window: stays dispatched; a window after the bound,
#     and one that opens after private mode began during the wait (the marker only): nothing said,
#   - a cancel by id ends the wait and the host's watch; the host killed during the wait: dispatched,
#   a stand-in host: an old host (no watch taken) leaves the answer as it was and no wait is made;
#   evidence-labels off and private mode: the host is never asked to watch.
# Usage (Windows, PowerShell 7; needs Python for the fake model and Windows PowerShell 5.1 to build
# the fixture):
#   pwsh tests/e2e/launch-seen.ps1 [-Bin <folder with friday-daemon.exe, friday-ctl.exe, friday-windows-host.exe>]
param([string]$Bin = '')
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { Write-Host 'launch-seen.ps1 needs PowerShell 7 (pwsh)'; exit 2 }
if ($env:OS -ne 'Windows_NT') { Write-Host 'launch-seen.ps1 needs Windows (it makes .lnk shortcuts and runs a stand-in host on a named pipe)'; exit 2 }
$repo = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
$realLocal = $env:LOCALAPPDATA
if (-not $Bin) {
    if ($realLocal) { $Bin = Join-Path (Join-Path $realLocal 'Programs') 'FRIDAY' } else { $Bin = Join-Path (Join-Path $repo 'target') 'debug' }
}
function Find-Bin([string[]]$names) {
    foreach ($n in $names) { $p = Join-Path $Bin $n; if (Test-Path $p -PathType Leaf) { return (Resolve-Path $p).Path } }
    return $null
}
$daemonExe = Find-Bin @('friday-daemon.exe', 'friday-linux-daemon.exe')
$ctlExe = Find-Bin @('friday-ctl.exe')
$hostExe = Find-Bin @('friday-windows-host.exe')
if (-not $daemonExe -or -not $ctlExe -or -not $hostExe) { Write-Host "no daemon, friday-ctl or friday-windows-host in $Bin"; exit 2 }
$pyCmd = Get-Command python, python3 -CommandType Application -ErrorAction SilentlyContinue |
    Where-Object { $_.Source -notmatch 'WindowsApps' } | Select-Object -First 1
if (-not $pyCmd) { Write-Host 'launch-seen.ps1 needs Python (for the fake model)'; exit 2 }
$py = $pyCmd.Source
$psExe = (Get-Process -Id $PID).Path
$utf8 = New-Object System.Text.UTF8Encoding $false

# Under the per-user folder from Windows' own list, not the temp folder: a runner's temp path holds a short
# (8.3) user name with a tilde. The name starts with friday-test-: the host honours the test places override
# only inside a folder named like that, next to a test menu folder.
$W = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) ('friday-test-seen-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $W | Out-Null
$W = (Resolve-Path $W).Path
$script:Clock = [Diagnostics.Stopwatch]::StartNew()
function Now { [int]$script:Clock.ElapsedMilliseconds }
$script:Procs = New-Object 'System.Collections.Generic.List[object]'
$script:Fails = 0

function Pass([string]$m) { Write-Host "  ok   $m" }
function Fail([string]$m) { Write-Host "  FAIL $m"; $script:Fails++ }
function Write-File([string]$path, [string]$text) { [IO.File]::WriteAllText($path, $text, $utf8) }
function Read-Text([string]$path) {
    try {
        $fs = [IO.File]::Open($path, 'Open', 'Read', 'ReadWrite,Delete')
        try { $sr = New-Object IO.StreamReader($fs); return $sr.ReadToEnd() } finally { $fs.Dispose() }
    } catch { return '' }
}
function Lines-Of([string]$path) { @((Read-Text $path) -split "`n" | ForEach-Object { $_.Trim() } | Where-Object { $_ }) }
function Count-Of([string]$path) { (Lines-Of $path).Count }
function Join-Args([string[]]$argv) {
    ($argv | ForEach-Object {
        if ($_ -eq '' -or $_ -match '[\s"]') { '"' + ($_ -replace '(\\*)"', '$1$1\"' -replace '(\\+)$', '$1$1') + '"' } else { $_ }
    }) -join ' '
}
function Q([string]$s) { '"' + $s + '"' }
function Wait-Until([int]$secs, [scriptblock]$cond) {
    $end = (Now) + $secs * 1000
    while ($true) {
        if (& $cond) { return $true }
        if ((Now) -ge $end) { return $false }
        Start-Sleep -Milliseconds 20
    }
}
function Get-FreePort {
    $l = New-Object Net.Sockets.TcpListener ([Net.IPAddress]::Loopback), 0
    $l.Start(); $port = $l.LocalEndpoint.Port; $l.Stop()
    return $port
}
function Start-Proc([string]$file, [string[]]$argv, [string]$logBase) {
    $sp = @{ FilePath = $file; PassThru = $true; RedirectStandardOutput = "$logBase.out"; RedirectStandardError = "$logBase.err"; WindowStyle = 'Hidden' }
    if ($argv -and $argv.Count -gt 0) { $sp.ArgumentList = $argv }
    $p = Start-Process @sp
    $script:Procs.Add($p)
    return $p
}
function Stop-Tree($proc) {
    if (-not $proc) { return }
    try { & taskkill.exe /T /F /PID $proc.Id 2>$null | Out-Null; $null = $proc.WaitForExit(10000) } catch { }
}
$script:SavedEnv = @{}
function Set-Env([string]$name, $value) {
    if (-not $script:SavedEnv.ContainsKey($name)) { $script:SavedEnv[$name] = [Environment]::GetEnvironmentVariable($name) }
    [Environment]::SetEnvironmentVariable($name, $value)
}
function Restore-Env {
    foreach ($k in @($script:SavedEnv.Keys)) { [Environment]::SetEnvironmentVariable($k, $script:SavedEnv[$k]) }
    $script:SavedEnv = @{}
}

# ---- the fixture: the only program any shortcut starts -----------------------------------------
# A Windows program (built with Windows PowerShell 5.1: Add-Type writes an exe there, C# 5) that
# appends to <name>.ran, reads <name>.mode and does what it says, and ends itself after 40 s.
$bins = Join-Path $W 'bin'; $menu = Join-Path $W 'menu'
foreach ($d in $bins, $menu) { New-Item -ItemType Directory -Force $d | Out-Null }
$recSrc = Join-Path $W 'winapp.cs'
Write-File $recSrc @'
using System;
using System.Drawing;
using System.IO;
using System.Threading;
using System.Windows.Forms;

public static class WinApp
{
    static object[] keep = new object[8];
    static string Me = System.Reflection.Assembly.GetExecutingAssembly().Location;
    static string Side(string ext) { return Path.ChangeExtension(Me, ext); }

    static Form Show(string tag)
    {
        var f = new Form();
        f.Text = "friday fixture";
        f.Size = new Size(420, 320);
        f.StartPosition = FormStartPosition.Manual;
        f.Location = new Point(60, 60);
        f.Shown += delegate { File.AppendAllText(Side(".shown"), tag + "\n"); };
        f.Show();
        return f;
    }

    [STAThread]
    public static void Main()
    {
        File.AppendAllText(Side(".ran"), "ran\n");
        string mode = File.Exists(Side(".mode")) ? File.ReadAllText(Side(".mode")).Trim() : "window";
        var ctx = new ApplicationContext();
        var stop = new System.Windows.Forms.Timer();
        stop.Interval = 40000;
        stop.Tick += delegate { ctx.ExitThread(); };
        stop.Start();
        keep[0] = stop;
        if (mode == "window") { Show("first"); }
        else if (mode.StartsWith("late:"))
        {
            var t = new System.Windows.Forms.Timer();
            t.Interval = int.Parse(mode.Substring(5));
            t.Tick += delegate { t.Stop(); Show("late"); };
            t.Start();
            keep[1] = t;
        }
        else if (mode.StartsWith("gate:"))
        {
            // Shows its window only once the test creates this file: the test decides the order.
            string gate = mode.Substring(5);
            var g = new System.Windows.Forms.Timer();
            g.Interval = 20;
            g.Tick += delegate { if (File.Exists(gate)) { g.Stop(); Show("gated"); } };
            g.Start();
            keep[1] = g;
        }
        else if (mode.StartsWith("spawn:")) { System.Diagnostics.Process.Start(mode.Substring(6)); }
        else if (mode == "splash")
        {
            var f = new Form();
            f.FormBorderStyle = FormBorderStyle.None;
            f.ShowInTaskbar = false;
            f.Size = new Size(420, 320);
            f.StartPosition = FormStartPosition.Manual;
            f.Location = new Point(60, 60);
            f.Shown += delegate { File.AppendAllText(Side(".shown"), "splash\n"); };
            f.Show();
            keep[4] = f;
        }
        else if (mode == "single-raise" || mode == "single-new")
        {
            bool created;
            string name = "friday-fixture-" + Me.ToLowerInvariant().Replace('\\', '_').Replace(':', '_');
            var mutex = new Mutex(true, "Local\\" + name, out created);
            var go = new EventWaitHandle(false, EventResetMode.AutoReset, "Local\\" + name + "-go");
            keep[2] = mutex; keep[3] = go;
            if (!created) { go.Set(); return; }
            var first = Show("first");
            ThreadPool.RegisterWaitForSingleObject(go, delegate
            {
                first.BeginInvoke(new Action(delegate
                {
                    if (mode == "single-new") { Show("again"); }
                    else { first.Activate(); first.BringToFront(); }
                }));
            }, null, -1, false);
        }
        Application.Run(ctx);
    }
}
'@
$recExe = Join-Path $W 'winapp.exe'
$build = "Add-Type -TypeDefinition ([IO.File]::ReadAllText('$recSrc')) -ReferencedAssemblies System.Windows.Forms,System.Drawing -OutputAssembly '$recExe' -OutputType WindowsApplication"
& powershell.exe -NoProfile -NonInteractive -Command $build 2>&1 | Out-Null
if (-not (Test-Path $recExe)) { Write-Host 'the fixture program could not be built (Windows PowerShell 5.1 Add-Type)'; exit 2 }

# ---- the made-up Start menu: one shortcut per case, each to its own copy of the fixture ----------
$shell = New-Object -ComObject WScript.Shell
function Exe-Of([string]$name) { Join-Path $bins (($name.ToLower() -replace ' ', '-') + '.exe') }
function File-Of([string]$name, [string]$ext) { Join-Path $bins (($name.ToLower() -replace ' ', '-') + $ext) }
function New-Case([string]$name, [string]$mode) {
    Copy-Item $recExe (Exe-Of $name)
    Write-File (File-Of $name '.mode') $mode
    $lnk = $shell.CreateShortcut((Join-Path $menu "$name.lnk"))
    $lnk.TargetPath = (Exe-Of $name)
    $lnk.Save()
}
function Ran-Count([string]$name) { Count-Of (File-Of $name '.ran') }
function Shown-Count([string]$name) { Count-Of (File-Of $name '.shown') }
function Stop-Fixtures {
    foreach ($p in @(Get-Process -ErrorAction SilentlyContinue)) {
        try { if ($p.Path -and $p.Path.StartsWith($bins, [StringComparison]::OrdinalIgnoreCase)) { Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue } } catch { }
    }
}
New-Case 'Seen One' 'window'
New-Case 'Seen None' 'none'
New-Case 'Seen Late' ('gate:' + (Join-Path $bins 'late.gate'))
New-Case 'Seen Flip' ('gate:' + (Join-Path $bins 'flip.gate'))
New-Case 'Seen Splash' 'splash'
New-Case 'Seen Raise' 'single-raise'
New-Case 'Seen Again' 'single-new'
# Another program: it has no menu entry. 'Seen Other' only starts it and has no window of its own.
Copy-Item $recExe (Join-Path $bins 'other-prog.exe'); Write-File (Join-Path $bins 'other-prog.mode') 'window'
New-Case 'Seen Other' ('spawn:' + (Join-Path $bins 'other-prog.exe'))
$menuDirs = $menu
$script:Session = ''

# ---- the stand-in Windows host: records every request, starts nothing -------------------------
# For the cases the real host cannot give: a window list ("switch to"), and an OLD host. One request
# per connection, as the real host does. <dir>\calls has one line per request: the action, with the
# window id of a focus or the name of an openstart. windows.list answers with <dir>\windows.json;
# windows.startapps with <dir>\startapps.json, or "no handler" while <dir>\old exists.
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
        $pl = $req.message.payload
        $line = $action
        if ($action -eq 'windows.openstart') { $line = "$action $([string]$pl.name) watch=$([bool]([string]$pl.watch))" }
        elseif ($action -eq 'windows.focus') { $line = "$action $([string]$pl.window_id)" }
        elseif ($action -eq 'windows.open') { $line = "$action $([string]$pl.path)" }
        Log 'calls' $line
        $output = '{}'; $ok = 'true'; $err = 'null'
        if ($action -eq 'windows.list') {
            $f = Join-Path $Dir 'windows.json'
            $output = if (Test-Path $f) { [IO.File]::ReadAllText($f) } else { '[]' }
        } elseif ($action -eq 'windows.startapps') {
            if (Test-Path (Join-Path $Dir 'old')) { $ok = 'false'; $err = '"Unknown:no handler for windows.startapps"' }
            else { $f = Join-Path $Dir 'startapps.json'; $output = if (Test-Path $f) { [IO.File]::ReadAllText($f) } else { '{"apps":[]}' } }
        } elseif ($action -eq 'windows.openstart') {
            $output = '{"started":"x"}'
        }
        $now = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ')
        $resp = '{"protocol_version":1,"message":{"id":"' + [guid]::NewGuid().ToString() + '","source":"windows-host","target":"windows-adapter","action":"' + $action + '.response","payload":{"ok":' + $ok + ',"output":' + $output + ',"error":' + $err + ',"meta":null},"reply_to":"' + [string]$req.message.id + '","timestamp":"' + $now + '"}}'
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
$dead = 'http://127.0.0.1:9'
$nobin = Join-Path $W 'nobin'; New-Item -ItemType Directory -Force $nobin | Out-Null
foreach ($agent in 'opencode', 'agy', 'codex', 'kiro-cli', 'kilo', 'cline', 'claude', 'gemini') {
    Write-File (Join-Path $nobin "$agent.cmd") ("@echo off`r`necho $agent %*>>`"$W\agent-calls`"`r`nexit /b 1`r`n")
}

# ---- a stack: the fake model, the stand-in host and the daemon, each on a profile of its own ---
# Stack <name> <extra env>: starts them (the environment is set only while they are started) and
# returns what Ctl needs. Several stacks start together.
function Start-Stack([string]$name, [hashtable]$extra = @{}, [switch]$Stub) {
    $P = Join-Path $W $name
    foreach ($d in 'home', 'local', 'roaming', 'tmp', 'host') { New-Item -ItemType Directory -Force (Join-Path $P $d) | Out-Null }
    $port = Get-FreePort
    foreach ($e in @(Get-ChildItem Env:)) {
        if ($e.Name -match '(_API_KEY|_TOKEN|_SECRET|_PASSWORD)$|^(FRIDAY_AGENT_CLIS|FRIDAY_PREFER_ACCOUNTS|COPILOT_CLI_ENABLED|OPENAI_BASE_URL|ANTHROPIC_BASE_URL)$|^XDG_|^FAKE_MODEL_|^OPENCODE_CONFIG|^LLAMACPP_|^OLLAMA_|^FRIDAY_(STATE|CONFIG|MEMORY|LISTEN|SESSION|VOICE|SAY|EGRESS|PRIVATE|AGENTS|GOAL_QUEUE|PROVIDER|MODEL|AUTONOMY|FEATURES|OLLAMA|OPENCODE|TEST)') {
            Set-Env $e.Name $null
        }
    }
    $vars = @{
        FRIDAY_STATE_FILE = (Join-Path $P 'state.json'); FRIDAY_MEMORY_DIR = (Join-Path $P 'memory')
        FRIDAY_LISTEN = '127.0.0.1:0'; FRIDAY_OPENCODE_CLI = 'off'
        LLAMACPP_ENABLED = '1'; LLAMACPP_BASE_URL = "http://127.0.0.1:$port/v1"
        HTTP_PROXY = $dead; HTTPS_PROXY = $dead; ALL_PROXY = $dead; NO_PROXY = '127.0.0.1,localhost'
        HOME = (Join-Path $P 'home'); USERPROFILE = (Join-Path $P 'home')
        LOCALAPPDATA = (Join-Path $P 'local'); APPDATA = (Join-Path $P 'roaming')
        TEMP = (Join-Path $P 'tmp'); TMP = (Join-Path $P 'tmp')
        FRIDAY_SESSION = ('seen-' + $PID + '-' + $name)
        FRIDAY_TEST_APP_DIRS = $menuDirs; FRIDAY_TEST_PLACES = $bins; FRIDAY_LAUNCH_SEEN_SECS = '6'
        FAKE_MODEL_PORT = "$port"; FAKE_MODEL_PAUSE = '0'; FAKE_MODEL_CALL_LOG = (Join-Path $P 'calls')
        PATH = ($nobin + ';' + [Environment]::GetEnvironmentVariable('PATH'))
    }
    foreach ($k in $extra.Keys) { $vars[$k] = [string]$extra[$k] }
    foreach ($k in $vars.Keys) { Set-Env $k $vars[$k] }
    $stack = @{ Name = $name; P = $P; Env = $vars; Host = (Join-Path $P 'host') }
    $pipeName = 'friday-windows-' + $vars.FRIDAY_SESSION
    if ($Stub) {
        $stack.Stub = Start-Proc $psExe @('-NoProfile', '-File', (Q (Join-Path $W 'stubhost.ps1')), '-PipeName', $pipeName, '-Dir', (Q $stack.Host)) (Join-Path $P 'stub')
    } else {
        # The REAL host: its Start menu folders are the two made-up ones (FRIDAY_TEST_APP_DIRS, set in
        # the host's own environment; the machine's own menu is never read).
        $stack.Stub = Start-Proc $hostExe @() (Join-Path $P 'stub')
    }
    $stack.Fake = Start-Proc $py @((Q (Join-Path $repo 'tests/e2e/fake_model.py')), (Q (Join-Path $P 'port')), (Q (Join-Path $P 'model.log'))) (Join-Path $P 'fake')
    if (-not (Wait-Until 90 { (Read-Text (Join-Path $P 'port')).Trim() -eq "$port" })) { Restore-Env; throw "the fake model of $name never started" }
    $up = if ($Stub) { { Test-Path (Join-Path $stack.Host 'listening') } } else { { (Read-Text (Join-Path $P 'stub.out')) -match 'listening on' } }
    if (-not (Wait-Until 60 $up)) { Restore-Env; throw "the host of $name never started" }
    $stack.Daemon = Start-Proc $daemonExe @() (Join-Path $P 'daemon')
    Restore-Env
    return $stack
}
function Wait-Running($stack) {
    $state = Join-Path $stack.P 'state.json'
    if (-not (Wait-Until 90 { (Read-Text $state) -match '"status":\s*"running"' })) {
        Write-Host "---- $($stack.Name): the daemon never reported running"
        foreach ($f in 'daemon.out', 'daemon.err') { Lines-Of (Join-Path $stack.P $f) | Select-Object -Last 12 | ForEach-Object { Write-Host "   $_" } }
        throw "the daemon of $($stack.Name) never reported running"
    }
}
function Calls-Model($stack) { Count-Of (Join-Path $stack.P 'calls') }
function Calls-Host($stack, [string]$prefix) { @(Lines-Of (Join-Path $stack.Host 'calls') | Where-Object { $_ -like "$prefix*" }) }

# The real host's own command line (it reads the same override folders), without the pipe.
function Host-Cli([string]$menu, [string[]]$argv) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $hostExe; $psi.Arguments = (Join-Args $argv)
    $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true
    $psi.Environment['FRIDAY_TEST_APP_DIRS'] = $menu
    $psi.Environment['FRIDAY_TEST_PLACES'] = $bins
    $t = Now
    $p = [Diagnostics.Process]::Start($psi)
    $o = $p.StandardOutput.ReadToEndAsync(); $e = $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit(30000)) { Stop-Tree $p; return [pscustomobject]@{ Rc = -1; Out = 'timed out'; Ms = (Now) - $t } }
    $null = $p.WaitForExit()
    return [pscustomobject]@{ Rc = $p.ExitCode; Out = ($o.Result + $e.Result).Trim(); Ms = (Now) - $t }
}
# The first value of a property called <name> anywhere in a parsed JSON object (null if none).
function Find-Prop($o, [string]$name) {
    if ($null -eq $o -or $o -is [string] -or $o -is [ValueType]) { return $null }
    if ($o -is [System.Collections.IEnumerable]) { foreach ($i in $o) { $r = Find-Prop $i $name; if ($null -ne $r) { return $r } }; return $null }
    foreach ($p in $o.PSObject.Properties) {
        if ($p.Name -eq $name -and $null -ne $p.Value) { return $p.Value }
    }
    foreach ($p in $o.PSObject.Properties) { $r = Find-Prop $p.Value $name; if ($null -ne $r) { return $r } }
    return $null
}
function Ask($stack, [string]$goal, [int]$timeoutMs = 60000) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ctlExe
    $psi.Arguments = (Join-Args @('goal', '--wait', $goal))
    $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true; $psi.RedirectStandardInput = $true
    foreach ($k in $stack.Env.Keys) { $psi.Environment[$k] = [string]$stack.Env[$k] }
    $t = Now
    $p = [Diagnostics.Process]::Start($psi)
    $done = $false
    try {
        $p.StandardInput.Close()
        $o = $p.StandardOutput.ReadToEndAsync(); $e = $p.StandardError.ReadToEndAsync()
        $done = $p.WaitForExit($timeoutMs)
    } finally { if (-not $done) { Stop-Tree $p } }
    $ms = (Now) - $t
    $rc = -1; $out = ''
    if ($done) { $null = $p.WaitForExit(); $rc = $p.ExitCode; $out = $o.Result + $e.Result }
    $result = ''
    $m = [regex]::Matches($out, '(?ms)^\{.*?^\}')
    if ($m.Count -gt 0) { try { $result = [string](($m[$m.Count - 1].Value | ConvertFrom-Json).result) } catch { } }
    $outcome = ''; $effect = ''; $needs = $false; $approval = ''; $rid = ''
    if ($m.Count -gt 0) {
        try {
            $j = $m[$m.Count - 1].Value | ConvertFrom-Json
            $outcome = [string](Find-Prop $j 'outcome'); $effect = [string](Find-Prop $j 'effect'); $rid = [string](Find-Prop $j 'request_id')
            $nc = Find-Prop $j 'needs_confirmation'; if ($nc) { $needs = $true; $approval = [string](Find-Prop $nc 'approval_id') }
        } catch { }
    }
    return [pscustomobject]@{ Rc = $rc; Out = $out; Ms = $ms; Said = $result
        Completed = ($outcome -eq 'completed'); Dispatched = ($effect -eq 'dispatched'); Effect = $effect; NeedsConfirmation = $needs; ApprovalId = $approval; RequestId = $rid }
}

# ---- direct calls to the host's pipe (the daemon's own framing: 4-byte length + JSON) ------------
function Open-Pipe([string]$session) {
    $c = New-Object System.IO.Pipes.NamedPipeClientStream('.', "friday-windows-$session", [System.IO.Pipes.PipeDirection]::InOut, [System.IO.Pipes.PipeOptions]::None)
    $c.Connect(20000)
    return $c
}
function Read-ExactC($s, [int]$n) {
    $buf = New-Object byte[] $n; $off = 0
    while ($off -lt $n) { $r = $s.Read($buf, $off, $n - $off); if ($r -le 0) { throw 'closed' }; $off += $r }
    return ,$buf
}
function Send-Frame($c, [string]$action, $payload) {
    $o = [ordered]@{ protocol_version = 1; message = [ordered]@{ id = [guid]::NewGuid().ToString(); source = 'windows-adapter'; target = 'windows-host'
        action = $action; payload = $payload; reply_to = $null; timestamp = [DateTime]::UtcNow.ToString('yyyy-MM-ddTHH:mm:ss.fffZ') } }
    $b = $utf8.GetBytes(($o | ConvertTo-Json -Depth 8 -Compress))
    $c.Write([BitConverter]::GetBytes([int]$b.Length), 0, 4); $c.Write($b, 0, $b.Length); $c.Flush()
}
function Read-Frame($c) {
    $len = [BitConverter]::ToInt32((Read-ExactC $c 4), 0)
    return ($utf8.GetString((Read-ExactC $c $len)) | ConvertFrom-Json).message.payload
}
function Host-Call([string]$session, [string]$action, $payload) {
    $c = Open-Pipe $session
    try { Send-Frame $c $action $payload; return Read-Frame $c } finally { $c.Dispose() }
}
function Live-Watches([string]$session) { [int](Host-Call $session 'windows.watchwindow' @{ id = ''; live = $true }).output.live }

# ---- the daemon's side: logs, state, cancel ------------------------------------------------------
function Log-Count($stack, [string]$text) {
    $n = 0
    foreach ($f in 'daemon.out', 'daemon.err') { $n += @(Lines-Of (Join-Path $stack.P $f) | Where-Object { $_ -like "*$text*" }).Count }
    return $n
}
function State-Field($stack, [string]$id, [string]$field) {
    try { $d = (Read-Text (Join-Path $stack.P 'state.json')) | ConvertFrom-Json } catch { return '' }
    $all = @(); if ($d.last_goal) { $all += $d.last_goal }; if ($d.recent) { $all += @($d.recent) }
    foreach ($g in $all) { if ([string]$g.id -eq $id) { $v = $g.$field; if ($v) { return [string]$v } } }
    return ''
}
# The stage lines timings.jsonl holds for one request id, in file order.
function Timing-Lines($stack, [string]$id) {
    $out = New-Object System.Collections.Generic.List[object]
    foreach ($l in (Lines-Of (Join-Path $stack.P 'timings.jsonl'))) {
        try { $o = $l | ConvertFrom-Json } catch { continue }
        if ([string]$o.goal_id -eq $id) { $out.Add($o) }
    }
    return $out.ToArray()
}
function Ctl-Cancel($stack, [string]$id) {
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $ctlExe; $psi.Arguments = (Join-Args @('cancel', '--id', $id))
    $psi.UseShellExecute = $false; $psi.CreateNoWindow = $true
    $psi.RedirectStandardOutput = $true; $psi.RedirectStandardError = $true
    foreach ($k in $stack.Env.Keys) { $psi.Environment[$k] = [string]$stack.Env[$k] }
    $p = [Diagnostics.Process]::Start($psi)
    $null = $p.StandardOutput.ReadToEndAsync(); $null = $p.StandardError.ReadToEndAsync()
    if (-not $p.WaitForExit(30000)) { Stop-Tree $p }
}
# The exact open, answered at once as before: completed, 0 model calls, and what `friday-ctl goal --wait`
# printed is the FIRST answer: dispatched, "Requested the launch of X.". It reads state.json when it
# returns, so a watch that was quick may already have updated it: with -MayBeVerified that is accepted
# too ("X opened.", verified) but nothing else is; the exact first wording is proved on the stand-in
# host, where nothing can verify it. The later state is checked separately by the callers.
function Check-Answer($stack, $r, [int]$modelCalls0, [string]$name, [string]$label, [switch]$MayBeVerified) {
    $bad = ''
    if ((Calls-Model $stack) - $modelCalls0 -ne 0) { $bad += ' the model was asked;' }
    if (-not $r.Completed) { $bad += ' not completed;' }
    $first = ($r.Dispatched -and $r.Said -eq "Requested the launch of $name.")
    $later = ($MayBeVerified -and $r.Effect -eq 'verified' -and $r.Said -eq "$name opened.")
    if (-not ($first -or $later)) { $bad += " effect '$($r.Effect)', said '$($r.Said)';" }
    if (-not $r.RequestId) { $bad += ' no request id;' }
    if (-not $bad) { Pass "${label}: answered at once, ""$($r.Said)"" ($($r.Effect), 0 model calls, $($r.Ms) ms)" } else { Fail "${label}:$bad $($r.Out)" }
}

$main = $null; $stub = $null; $priv = $null
try {
    Write-Host 'starting 3 stacks: the real host, a stand-in host (old host, switch off), a stand-in host in private mode'
    $main = Start-Stack 'main'
    $stub = Start-Stack 'stub' @{} -Stub
    $priv = Start-Stack 'priv' @{ FRIDAY_PRIVATE = '1' } -Stub
    foreach ($s in $main, $stub, $priv) { Wait-Running $s; Pass "daemon $($s.Name) running" }
    $session = [string]$main.Env.FRIDAY_SESSION

    # ============ the host, driven directly over its pipe ============
    Write-Host 'the host: a watch opened by openstart, answered by watchwindow'
    $r = Host-Cli $menuDirs @('--start-apps')
    $apps = @(); try { $apps = @($r.Out | ConvertFrom-Json) } catch { }
    if ($apps.Count -ge 8) { Pass "the host lists the $($apps.Count) fixture programs" } else { Fail "the host listed $($apps.Count) programs: $($r.Out)" }
    function Row([string]$n) { $apps | Where-Object { $_.name -eq $n } | Select-Object -First 1 }
    function Host-Watch([string]$name, [int]$boundMs) {
        $a = Row $name; $id = [guid]::NewGuid().ToString()
        $o = Host-Call $session 'windows.openstart' @{ name = $a.name; key = $a.key; target = $a.target; watch = $id; bound_ms = $boundMs }
        $w = Host-Call $session 'windows.watchwindow' @{ id = $id }
        return [pscustomobject]@{ Open = $o; Watch = $w; Id = $id }
    }
    function Host-Case([string]$label, [string]$name, [int]$boundMs, [bool]$expectSeen) {
        $x = Host-Watch $name $boundMs
        if (-not $x.Open.ok -or -not $x.Open.output.watching) { Fail "${label}: the host did not take the watch: $($x.Open | ConvertTo-Json -Compress -Depth 4)"; return $x }
        if (-not $x.Watch.ok) { Fail "${label}: watchwindow failed: $($x.Watch.error)"; return $x }
        $seen = [bool]$x.Watch.output.seen
        if ($seen -eq $expectSeen) { Pass "${label}: seen=$seen as required$(if ($seen) { " (host time $($x.Watch.output.ms) ms)" })" } else { Fail "${label}: seen=$seen, wanted $expectSeen" }
        return $x
    }
    $x = Host-Case 'a new normal window of the started program' 'Seen One' 8000 $true
    if ($x.Watch.output.seen -and [int]$x.Watch.output.ms -gt 0 -and [int]$x.Watch.output.ms -lt 8000) { Pass 'its time is the host''s own, inside the bound' } else { Fail "no sane time: $($x.Watch.output.ms)" }
    $x = Host-Case 'no window at all' 'Seen None' 1500 $false
    $lateGate = Join-Path $bins 'late.gate'
    Remove-Item $lateGate -Force -ErrorAction SilentlyContinue
    $s0 = Shown-Count 'Seen Late'
    $x = Host-Case 'a window that opens after the bound' 'Seen Late' 1500 $false
    Write-File $lateGate 'go'     # only now (the bound is over) may the program show its window
    if (Wait-Until 25 { (Shown-Count 'Seen Late') -gt $s0 }) { Pass '(the late window did open, after the answer: it is not vacuous)' } else { Fail 'the late window never opened' }
    $x = Host-Case 'a splash (a captionless popup with no taskbar button)' 'Seen Splash' 3000 $false
    if (Wait-Until 20 { (Shown-Count 'Seen Splash') -ge 1 }) { Pass '(the splash was shown: it is not vacuous)' } else { Fail 'the splash was never shown' }
    $other = Join-Path $bins 'other-prog'
    $x = Host-Case 'a window of ANOTHER program (the target starts a different one and has none)' 'Seen Other' 4000 $false
    if (Wait-Until 20 { (Count-Of ($other + '.shown')) -ge 1 }) { Pass '(the other program did open a window: it is not vacuous)' } else { Fail 'the other program never opened a window' }

    Write-Host 'a single-instance app that is already running'
    $p1 = Start-Process -FilePath (Exe-Of 'Seen Raise') -PassThru
    if (Wait-Until 30 { (Shown-Count 'Seen Raise') -ge 1 }) { Pass 'the running copy shows its window' } else { Fail 'the running copy never showed a window' }
    $x = Host-Case 'it only raises its old window: not a new window' 'Seen Raise' 3000 $false
    if (Wait-Until 15 { (Ran-Count 'Seen Raise') -ge 2 }) { Pass '(the open did start a second copy, which handed over and exited)' } else { Fail 'no second copy was started' }
    if ((Shown-Count 'Seen Raise') -eq 1) { Pass '(and it made no window of its own)' } else { Fail "windows shown: $(Shown-Count 'Seen Raise')" }
    $p2 = Start-Process -FilePath (Exe-Of 'Seen Again') -PassThru
    if (Wait-Until 30 { (Shown-Count 'Seen Again') -ge 1 }) { Pass 'the second running copy shows its window' } else { Fail 'it never showed a window' }
    $x = Host-Case 'it opens a NEW window through its running process' 'Seen Again' 6000 $true

    Write-Host 'a cancel is the connection closing; other calls are served while a watch waits; nothing listens at rest'
    $a = Row 'Seen None'; $id = [guid]::NewGuid().ToString()
    $o = Host-Call $session 'windows.openstart' @{ name = $a.name; key = $a.key; target = $a.target; watch = $id; bound_ms = 10000 }
    $waiter = Open-Pipe $session
    Send-Frame $waiter 'windows.watchwindow' @{ id = $id }
    $live = -1; $null = Wait-Until 10 { $script:live = Live-Watches $session; $script:live -eq 1 }
    if ($live -eq 1) { Pass 'a watch is open while it waits (and the host answered another call meanwhile)' } else { Fail "open watches while waiting: $live" }
    $waiter.Dispose()
    if (Wait-Until 5 { (Live-Watches $session) -eq 0 }) { Pass 'the connection closing ended the watch at once (within 5 s, its bound is 10 s)' } else { Fail 'the watch stayed open after its connection closed' }
    # At most 4 watch connections are open at once; a fifth is refused with a plain answer, and the host goes on serving.
    $a = Row 'Seen None'; $id = [guid]::NewGuid().ToString()
    $o = Host-Call $session 'windows.openstart' @{ name = $a.name; key = $a.key; target = $a.target; watch = $id; bound_ms = 10000 }
    $waiters = @(1..4 | ForEach-Object { $c = Open-Pipe $session; Send-Frame $c 'windows.watchwindow' @{ id = $id }; $c })
    $fifth = Host-Call $session 'windows.watchwindow' @{ id = $id }
    if (-not $fifth.ok -and $fifth.error -eq 'Busy') { Pass 'a fifth watch connection is refused with a plain answer (Busy)' } else { Fail "the fifth watch connection: $($fifth | ConvertTo-Json -Compress -Depth 3)" }
    if ((Live-Watches $session) -eq 1) { Pass '(the host still answered another call, and the watch is still the one)' } else { Fail 'the host did not serve a call while four watches waited' }
    # A cancel never waits, so it takes no slot: with all four taken it still ends the watch, well before its bound.
    $cx = Host-Call $session 'windows.watchwindow' @{ id = $id; cancel = $true }
    if ($cx.ok) { Pass 'a cancel was served while all four slots were taken' } else { Fail "the cancel with four waits open: $($cx | ConvertTo-Json -Compress -Depth 3)" }
    if (Wait-Until 5 { (Live-Watches $session) -eq 0 }) { Pass 'and it ended the watch (within 5 s, its bound is 10 s)' } else { Fail 'the cancel did not end the watch while four waits were open' }
    foreach ($c in $waiters) { $c.Dispose() }
    if (Wait-Until 5 { (Live-Watches $session) -eq 0 }) { Pass 'all closed: the hook is removed and the watch thread has ended (0 open)' } else { Fail 'a watch is still open after every connection closed' }
    # A slot is given back when the host has finished with its closed connection, a moment after the watch
    # has ended. Until then a real wait is answered Busy (an unknown id is a real wait, answered at once).
    if (Wait-Until 5 { (Host-Call $session 'windows.watchwindow' @{ id = 'no-such-watch' }).ok }) { Pass 'and the slots are free again' } else { Fail 'the watch slots were not given back' }
    $a = Row 'Seen One'; $id = [guid]::NewGuid().ToString()
    $o = Host-Call $session 'windows.openstart' @{ name = $a.name; key = $a.key; target = $a.target; watch = $id; bound_ms = 100 }
    $w = Host-Call $session 'windows.watchwindow' @{ id = $id }
    if (-not $w.ok) { Fail "the wait was refused: $($w.error)" }
    if ((Live-Watches $session) -eq 0) { Pass 'at rest after a watch ended by its bound: none open' } else { Fail 'a watch is still open after its bound' }
    $o = Host-Call $session 'windows.openstart' @{ name = $a.name; key = $a.key; target = $a.target }
    if ($o.ok -and -not $o.output.watching -and (Live-Watches $session) -eq 0) { Pass 'an openstart with no watch id opens no watch' } else { Fail 'a watch was opened without being asked' }
    $o = Host-Call $session 'windows.watchwindow' @{ id = 'no-such-watch' }
    if ($o.ok -and -not $o.output.seen -and -not $o.output.watching) { Pass 'an unknown watch id is answered "not seen", at once' } else { Fail 'an unknown watch id was not answered' }
    Stop-Fixtures

    # ============ the daemon on the real host (the bound is 6 s) ============
    Write-Host 'the daemon: an exact open is answered at once, then verified by the window'
    $c0 = Calls-Model $main; $v0 = Log-Count $main 'launch watch: verified'
    $r = Ask $main 'open Seen One'; $one = $r.RequestId
    Check-Answer $main $r $c0 'Seen One' 'open Seen One' -MayBeVerified
    if (Wait-Until 40 { (State-Field $main $one 'effect') -eq 'verified' }) { Pass 'then the same request is verified' } else { Fail "never verified: effect=$(State-Field $main $one 'effect')" }
    if ((State-Field $main $one 'result') -eq 'Seen One opened.') { Pass 'and says: Seen One opened.' } else { Fail "said: $(State-Field $main $one 'result')" }
    if ((State-Field $main $one 'evidence') -like 'checked:*') { Pass "with evidence: $(State-Field $main $one 'evidence')" } else { Fail "evidence: $(State-Field $main $one 'evidence')" }
    if ((Log-Count $main 'launch watch: verified') -gt $v0) { Pass '(the log names no window, only the effect)' } else { Fail 'no "verified" log line' }
    if (Wait-Until 20 { (Read-Text (Join-Path $main.P 'timings.jsonl')) -match '"verification"' }) { Pass 'the I0 verification stage was written from the window seen' } else { Fail 'no verification line in timings.jsonl' }
    # The answer did not wait for the window: its own request's lines say the dispatch stage was written
    # first, and the wait for the window began (verification: at minus the time it waited) only after it.
    $lines = @(Timing-Lines $main $one)
    $di = -1; $vi = -1
    for ($i = 0; $i -lt $lines.Count; $i++) { if ($lines[$i].stage -eq 'dispatch' -and $di -lt 0) { $di = $i }; if ($lines[$i].stage -eq 'verification') { $vi = $i } }
    if ($di -ge 0 -and $vi -gt $di -and ([int64]$lines[$vi].at - [int64]$lines[$vi].ms) -ge ([int64]$lines[$di].at - 2)) {
        Pass "the answer did not wait for the window: dispatched at $($lines[$di].at) ms, the wait began at $([int64]$lines[$vi].at - [int64]$lines[$vi].ms) ms"
    } else { Fail "the dispatch stage did not come before the wait for the window: $(($lines | ForEach-Object { "$($_.stage)@$($_.at)/$($_.ms)" }) -join ' ')" }
    $leak = (Read-Text (Join-Path $main.P 'state.json')) + (Read-Text (Join-Path $main.P 'daemon.out')) + (Read-Text (Join-Path $main.P 'daemon.err'))
    if ($leak -notmatch 'friday fixture') { Pass 'no window title in the log or state.json' } else { Fail 'a window title reached the log or state' }
    if ((Live-Watches $session) -eq 0) { Pass 'at rest: the host has no watch open' } else { Fail 'the host still has a watch open' }

    Write-Host 'no window, a window after the bound, a window after private mode began during the wait'
    $n0 = Log-Count $main 'launch watch: nothing seen'; $c0 = Calls-Model $main
    $r = Ask $main 'open Seen None'; $none = $r.RequestId
    $nAtAnswer = Log-Count $main 'launch watch: nothing seen'
    Check-Answer $main $r $c0 'Seen None' 'open Seen None'
    # The answer (dispatched) was in hand while the watch was still waiting: its end is logged only later.
    if ($nAtAnswer -eq $n0 -and (State-Field $main $none 'effect') -eq 'dispatched') { Pass 'the answer came first: the watch had not ended when it was given' } else { Fail "the watch had already ended ($nAtAnswer vs $n0) or effect=$(State-Field $main $none 'effect')" }
    if (Wait-Until 40 { (Log-Count $main 'launch watch: nothing seen') -gt $n0 }) { Pass 'no window within the bound: nothing seen' } else { Fail 'the watch never ended' }
    if ((State-Field $main $none 'effect') -eq 'dispatched') { Pass 'the answer stays dispatched' } else { Fail "effect=$(State-Field $main $none 'effect')" }
    $n0 = Log-Count $main 'launch watch: nothing seen'
    Remove-Item $lateGate -Force -ErrorAction SilentlyContinue
    $s0 = Shown-Count 'Seen Late'
    $r = Ask $main 'open Seen Late'; $late = $r.RequestId
    if (Wait-Until 40 { (Log-Count $main 'launch watch: nothing seen') -gt $n0 }) { Pass 'no window within the bound: nothing seen' } else { Fail 'the watch never ended' }
    Write-File $lateGate 'go'     # the bound is over: only now may the window open
    $null = Wait-Until 30 { (Shown-Count 'Seen Late') -gt $s0 }
    if ((Shown-Count 'Seen Late') -gt $s0 -and (State-Field $main $late 'effect') -eq 'dispatched') { Pass '(the late window opened, and changed nothing)' } else { Fail "late: shown $(Shown-Count 'Seen Late'), effect=$(State-Field $main $late 'effect')" }
    $cfg = Join-Path (Join-Path $main.P 'roaming') 'friday'
    New-Item -ItemType Directory -Force $cfg | Out-Null
    $flipGate = Join-Path $bins 'flip.gate'
    Remove-Item $flipGate -Force -ErrorAction SilentlyContinue
    $s0 = Shown-Count 'Seen Flip'
    $n0 = Log-Count $main 'private mode began'
    $r = Ask $main 'open Seen Flip'; $flip = $r.RequestId
    Write-File (Join-Path $cfg 'friday.env') "FRIDAY_PRIVATE=1`n"     # private mode begins DURING the wait ...
    Write-File $flipGate 'go'                                          # ... and only then may the window open
    # The log line says the host DID see the window and the daemon kept quiet because of private mode
    # (not that nothing came before the bound).
    if (Wait-Until 40 { (Log-Count $main 'private mode began') -gt $n0 }) { Pass 'private mode began during the wait: the window that came after was seen by the host and not reported' } else { Fail 'the window was never seen, or was reported' }
    Remove-Item (Join-Path $cfg 'friday.env') -Force
    $null = Wait-Until 30 { (Shown-Count 'Seen Flip') -gt $s0 }     # the program notes its window just after the host has seen it
    if ((Shown-Count 'Seen Flip') -gt $s0 -and (State-Field $main $flip 'effect') -eq 'dispatched') { Pass '(the window did open, and the answer stays dispatched)' } else { Fail "flip: shown $(Shown-Count 'Seen Flip'), effect=$(State-Field $main $flip 'effect')" }

    Write-Host 'a cancel by id ends the wait and the host''s watch'
    $k0 = Log-Count $main 'ended by a cancel'
    $r = Ask $main 'open Seen None'; $cid = $r.RequestId
    Ctl-Cancel $main $cid
    if (Wait-Until 4 { (Log-Count $main 'ended by a cancel') -gt $k0 }) { Pass 'the cancel ended the watch (within 4 s, its bound is 6 s)' } else { Fail 'no end after the cancel' }
    if (Wait-Until 4 { (Live-Watches $session) -eq 0 }) { Pass 'and the host closed its watch' } else { Fail 'the host still has the watch open after the cancel' }
    if ((State-Field $main $cid 'effect') -eq 'dispatched') { Pass 'the answer stays dispatched' } else { Fail "effect=$(State-Field $main $cid 'effect')" }

    Write-Host 'the host killed during the wait'
    $n0 = Log-Count $main 'launch watch: nothing seen'
    $r = Ask $main 'open Seen None'; $dead1 = $r.RequestId
    Stop-Tree $main.Stub
    if (Wait-Until 40 { (Log-Count $main 'launch watch: nothing seen') -gt $n0 }) { Pass 'the host went away: nothing seen, and the daemon is still up' } else { Fail 'the watch never ended' }
    if ((State-Field $main $dead1 'effect') -eq 'dispatched') { Pass 'the answer stays dispatched' } else { Fail "effect=$(State-Field $main $dead1 'effect')" }

    # ============ stand-in hosts: what the daemon asks for ============
    Write-Host 'an old host (it starts the program but takes no watch): nothing is waited for'
    Write-File (Join-Path $stub.Host 'startapps.json') '{"apps":[{"name":"Seen One","key":"00aa00aa00aa00aa","target":"C:\\Apps\\seen-one.exe"}]}'
    $c0 = Calls-Model $stub
    $r = Ask $stub 'open Seen One'; $old = $r.RequestId
    Check-Answer $stub $r $c0 'Seen One' 'old host'
    if ((Calls-Host $stub 'windows.openstart Seen One watch=True').Count -eq 1) { Pass 'the daemon did ask the host to watch' } else { Fail "openstart calls: $((Calls-Host $stub 'windows.openstart') -join ' | ')" }
    $r = Ask $stub 'open Seen One'      # a second ask: when it has ended, the first one's watch would long be waiting
    if ((Calls-Host $stub 'windows.watchwindow').Count -eq 0) { Pass 'but it never waited for a window (the host did not say it was watching)' } else { Fail 'watchwindow was called on a host that took no watch' }
    if ((State-Field $stub $old 'effect') -eq 'dispatched') { Pass 'the answer stays dispatched' } else { Fail "effect=$(State-Field $stub $old 'effect')" }

    Write-Host 'evidence-labels off: the host is not asked to watch'
    $cfg = Join-Path (Join-Path $stub.P 'roaming') 'friday'
    New-Item -ItemType Directory -Force $cfg | Out-Null
    Write-File (Join-Path $cfg 'features-off') "evidence-labels`n"
    $c0 = Calls-Model $stub; $n = (Calls-Host $stub 'windows.openstart Seen One watch=False').Count
    $r = Ask $stub 'open Seen One'
    Check-Answer $stub $r $c0 'Seen One' 'switch off'
    if ((Calls-Host $stub 'windows.openstart Seen One watch=False').Count -eq $n + 1) { Pass 'switch off: the open went out with no watch id' } else { Fail "openstart calls: $((Calls-Host $stub 'windows.openstart') -join ' | ')" }
    Remove-Item (Join-Path $cfg 'features-off') -Force

    Write-Host 'private mode: the host is not asked to watch'
    Write-File (Join-Path $priv.Host 'startapps.json') '{"apps":[{"name":"Seen One","key":"00aa00aa00aa00aa","target":"C:\\Apps\\seen-one.exe"}]}'
    $c0 = Calls-Model $priv
    $r = Ask $priv 'open Seen One'
    Check-Answer $priv $r $c0 'Seen One' 'private'
    if ((Calls-Host $priv 'windows.openstart Seen One watch=False').Count -eq 1) { Pass 'private: the open went out with no watch id' } else { Fail "openstart calls: $((Calls-Host $priv 'windows.openstart') -join ' | ')" }
} catch {
    Fail "the run broke: $($_.Exception.Message)"
} finally {
    Restore-Env
    foreach ($s in $main, $stub, $priv) {
        if ($s) {
            if ($script:Fails -gt 0) {
                Write-Host "---- diagnostics: $($s.Name)"
                foreach ($f in 'daemon.out', 'daemon.err', 'fake.err', 'stub.err', 'stub.out') { $p2 = Join-Path $s.P $f; if (Test-Path $p2) { Write-Host "-- $f"; Lines-Of $p2 | Select-Object -Last 10 | ForEach-Object { Write-Host "   $_" } } }
                $e = Join-Path $s.Host 'errors'; if (Test-Path $e) { Write-Host '-- host errors'; Lines-Of $e | Select-Object -Last 5 | ForEach-Object { Write-Host "   $_" } }
            }
            foreach ($proc in $s.Daemon, $s.Fake, $s.Stub) { Stop-Tree $proc }
        }
    }
    try { Stop-Fixtures } catch { Write-Host "cleanup (fixtures): $($_.Exception.Message)" }
    foreach ($left in @($script:Procs.ToArray())) { try { Stop-Tree $left } catch { Write-Host "cleanup (process): $($_.Exception.Message)" } }
    try { $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($shell) } catch { Write-Host "cleanup (com): $($_.Exception.Message)" }
    try { Remove-Item $W -Recurse -Force -ErrorAction SilentlyContinue } catch { }
}
Write-Host ''
if ($script:Fails -eq 0) { Write-Host "launch-seen.ps1: all passed ($([int]($script:Clock.ElapsedMilliseconds / 1000)) s)"; exit 0 }
Write-Host "launch-seen.ps1: $($script:Fails) failed"; exit 1
