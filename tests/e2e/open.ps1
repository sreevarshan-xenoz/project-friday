# End-to-end exact open and switch on Windows (switch find-launch; I2 in docs/roadmap/friday-live.md,
# the Windows twin of tests/e2e/open.sh), hermetic like responsive.ps1: the real daemon and
# friday-ctl on a private profile, the fake model counting every call it gets, and a proxy that only
# counts the connections made to it (so any web lookup shows). The host is the ONLY reader of the
# Start menu: the open checks run against the REAL friday-windows-host.exe, whose menu folders are
# replaced for the test by FRIDAY_TEST_APP_DIRS (two made-up folders, all users and this user; the
# machine's own menu is never read; FRIDAY_TEST_PLACES likewise replaces the folders a program may live in, both test
# only and read by the host alone), and whose targets are copies of a recorder program that only
# appends a line to a file next to itself (so a real start is counted and harmless). It requires, for
# EACH case and not just the last:
#   - "open <name>" for each of the 18 names that exactly one program has, "launch <name>", a polite
#     ask: 0 model calls, that program's recorder ran once and no other did, the goal ended completed
#     and dispatched, and the answer is "Requested the launch of <name>." (never opened/open/checked),
#   - the same program under one name in the all-users and the per-user menu is one program (opens),
#   - "open Weather" (an app, though the word is a weather question's) makes no web connection,
#   - two shortcuts with one name for two programs, a prefix, a part of a name, an unknown name,
#     "open Paint?", an uninstaller, a help shortcut, a command-interpreter shortcut, a shortcut with
#     arguments and a shortcut to a network path: nothing starts and the model is used,
#   - a program outside the allowed places, one called logoff or python3, an advertised shortcut, a junction in
#     the path and (where the volume has 8.3 names) a short name whose long name is a shell: not listed, nothing starts (and a short path to an ordinary program opens),
#   - a shortcut deleted after the host listed the menu: nothing starts,
#   - find-launch off: the same ask goes to the model; ask-all: it asks first and nothing starts;
#     private mode: the same exact open, 0 model calls,
#   - the host's two reads, driven without the daemon (`--start-apps`, `--start-check`): a shortcut
#     changed between the list and the start (retargeted, given arguments, made to run as another
#     program, a forged key) is refused and nothing would start; a shortcut to a network path is not
#     listed and listing it takes no network time (what is PROVEN here is "the listing did not wait
#     on a connection to an unroutable address"; that no connection is ever attempted is proven by the
#     host unit tests, whose spy sees no file access before the text rules refuse the path),
#   - an OLD host (a stand-in that answers "no handler" to the Start menu verb): the ask goes to the
#     model and nothing starts (no opening by name),
#   - "switch to <app>" (a stand-in host with a window list: the real desktop's windows cannot be
#     driven) focuses the one open window of the app with 0 model calls, and never picks between two.
# Prints the exact-open ask times (ms) and the daemon's own "found in N us" lines for LiveBench.
#
# Usage (Windows, PowerShell 7; needs Python for the fake model and the counting proxy, and Windows
# PowerShell 5.1 to build the recorder):
#   pwsh tests/e2e/open.ps1 [-Bin <folder with friday-daemon.exe, friday-ctl.exe, friday-windows-host.exe>]
param([string]$Bin = '')
$ErrorActionPreference = 'Stop'
if ($PSVersionTable.PSVersion.Major -lt 7) { Write-Host 'open.ps1 needs PowerShell 7 (pwsh)'; exit 2 }
if ($env:OS -ne 'Windows_NT') { Write-Host 'open.ps1 needs Windows (it makes .lnk shortcuts and runs a stand-in host on a named pipe)'; exit 2 }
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
if (-not $pyCmd) { Write-Host 'open.ps1 needs Python (for the fake model and the counting proxy)'; exit 2 }
$py = $pyCmd.Source
$psExe = (Get-Process -Id $PID).Path
$utf8 = New-Object System.Text.UTF8Encoding $false

# Under the per-user folder from Windows' own list, not the temp folder: a runner's temp path holds a short
# (8.3) user name with a tilde. The name starts with friday-test-: the host honours the test places override
# only inside a folder named like that, next to a test menu folder.
$W = Join-Path ([Environment]::GetFolderPath('LocalApplicationData')) ('friday-test-open-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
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

# ---- the recorder: the only program any shortcut starts -------------------------------------
# A console program that appends a line to a file named like itself (x.exe -> x.ran). It is built with
# Windows PowerShell 5.1 (Add-Type can write an exe there), then copied once per target.
$bins = Join-Path $W 'bin'; $allMenu = Join-Path $W 'menu-all'; $userMenu = Join-Path $W 'menu-user'
foreach ($d in $bins, $allMenu, $userMenu) { New-Item -ItemType Directory -Force $d | Out-Null }
$recSrc = Join-Path $W 'recorder.cs'
Write-File $recSrc 'public static class Recorder { public static void Main() { var me = System.Reflection.Assembly.GetExecutingAssembly().Location; System.IO.File.AppendAllText(System.IO.Path.ChangeExtension(me, ".ran"), "ran\n"); } }'
$recExe = Join-Path $W 'recorder.exe'
$build = "Add-Type -TypeDefinition ([IO.File]::ReadAllText('$recSrc')) -OutputAssembly '$recExe' -OutputType ConsoleApplication"
& powershell.exe -NoProfile -NonInteractive -Command $build 2>&1 | Out-Null
if (-not (Test-Path $recExe)) { Write-Host 'the recorder program could not be built (Windows PowerShell 5.1 Add-Type)'; exit 2 }

# ---- the made-up Start menu: all users, this user; 18 names + duplicates + traps ---------------
$shell = New-Object -ComObject WScript.Shell
function Target-Of([string]$file) {
    $t = Join-Path $bins $file
    if (-not (Test-Path $t)) { Copy-Item $recExe $t }
    return $t
}
function New-Lnk([string]$dir, [string]$sub, [string]$name, [string]$target, [string]$arguments = '') {
    $folder = if ($sub) { Join-Path $dir $sub } else { $dir }
    New-Item -ItemType Directory -Force $folder | Out-Null
    $lnk = $shell.CreateShortcut((Join-Path $folder "$name.lnk"))
    $lnk.TargetPath = $target
    if ($arguments) { $lnk.Arguments = $arguments }
    $lnk.Save()
}
function Ran-File([string]$name) { Join-Path $bins ((($name.ToLower() -replace ' ', '-')) + '.ran') }
function Ran-Count([string]$name) { Count-Of (Ran-File $name) }
function Ran-Total { @(Get-ChildItem $bins -Filter *.ran -ErrorAction SilentlyContinue | ForEach-Object { Count-Of $_.FullName } | Measure-Object -Sum).Sum + 0 }
$UNIQUE = @('Firefox', 'Foot', 'Brave Web Browser', 'Brave Beta', 'Files', 'Calculator', 'Text Editor', 'Music Player', 'Video Player',
            'Image Viewer', 'Settings', 'Calendar', 'Mail', 'Notes', 'Maps', 'Clock', 'Weather', 'Terminal')
foreach ($n in $UNIQUE) { New-Lnk $allMenu '' $n (Target-Of (($n.ToLower() -replace ' ', '-') + '.exe')) }
# The same name for two programs (two shortcuts, in two folders).
New-Lnk $allMenu 'Accessories' 'Notepad' (Target-Of 'notepad-a.exe')
New-Lnk $userMenu 'Tools' 'Notepad' (Target-Of 'notepad-b.exe')
# The same program under the same name in the all-users and the per-user menu: ONE program.
New-Lnk $allMenu '' 'Paint' (Target-Of 'paint.exe')
New-Lnk $userMenu '' 'Paint' (Target-Of 'paint.exe')
# Not programs to open: an uninstaller, help, a command interpreter (a copy named cmd.exe), a shortcut
# with arguments.
New-Lnk $allMenu 'Acme' 'Uninstall Acme' (Target-Of 'unins-acme.exe')
New-Lnk $allMenu 'Acme' 'Acme Help' (Target-Of 'acmehelp.exe')
New-Lnk $allMenu '' 'Command Thing' (Target-Of 'cmd.exe')
New-Lnk $allMenu '' 'Editor Safe Mode' (Target-Of 'editor.exe') '--safe-mode'
# A shortcut to a network path, and one that runs as administrator (the flag set in the file itself).
New-Lnk $allMenu '' 'Remote Tool' '\\192.0.2.1\share\tool.exe'
New-Lnk $allMenu '' 'Admin Tool' (Target-Of 'admin.exe')
$adminLnk = Join-Path $allMenu 'Admin Tool.lnk'; $ab = [IO.File]::ReadAllBytes($adminLnk); $ab[0x15] = $ab[0x15] -bor 0x20; [IO.File]::WriteAllBytes($adminLnk, $ab)
# Programs that are listed nowhere because of WHERE they are or WHAT they are, whatever the shortcut says:
# outside the allowed places, a logoff or python3 name, an advertised (Windows Installer) shortcut, a link
# in the path, and a short (8.3) name in the path.
$outside = Join-Path $W 'outside'; New-Item -ItemType Directory -Force $outside | Out-Null
Copy-Item $recExe (Join-Path $outside 'outside-tool.exe')
New-Lnk $allMenu '' 'Outside Tool' (Join-Path $outside 'outside-tool.exe')
New-Lnk $allMenu '' 'Session Tool' (Target-Of 'logoff.exe')
New-Lnk $allMenu '' 'Script Tool' (Target-Of 'python3.exe')
New-Lnk $allMenu '' 'Advertised Tool' (Target-Of 'advertised.exe')
$advLnk = Join-Path $allMenu 'Advertised Tool.lnk'; $vb = [IO.File]::ReadAllBytes($advLnk); $vb[0x14 + 1] = $vb[0x14 + 1] -bor 0x10; [IO.File]::WriteAllBytes($advLnk, $vb)
$linkReal = Join-Path $bins 'linkreal'; New-Item -ItemType Directory -Force $linkReal | Out-Null
Copy-Item $recExe (Join-Path $linkReal 'junction-tool.exe')
New-Item -ItemType Junction -Path (Join-Path $bins 'junc') -Target $linkReal | Out-Null
New-Lnk $allMenu '' 'Junction Tool' (Join-Path (Join-Path $bins 'junc') 'junction-tool.exe')
$script:ShortCase = $false
try {
    $fso = New-Object -ComObject Scripting.FileSystemObject
    $shortTarget = $fso.GetFile((Target-Of 'short-tool.exe')).ShortPath
    $shortShell = $fso.GetFile((Target-Of 'powershell.exe')).ShortPath
    if ($shortTarget -like '*~*' -and $shortShell -like '*~*') {
        New-Lnk $allMenu '' 'Short Tool' $shortTarget
        New-Lnk $allMenu '' 'Shell Tool' $shortShell
        # Only a case if the shortcuts still hold the short names after they were saved.
        $back1 = $shell.CreateShortcut((Join-Path $allMenu 'Short Tool.lnk')).TargetPath
        $back2 = $shell.CreateShortcut((Join-Path $allMenu 'Shell Tool.lnk')).TargetPath
        $script:ShortCase = ($back1 -like '*~*' -and $back2 -like '*~*')
    }
} catch { }
$menuDirs = "$allMenu;$userMenu"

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
        if ($action -eq 'windows.openstart') { $line = "$action $([string]$pl.name)" }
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

# A proxy that only counts: every connection made to it is a line in <W>\proxy-hits.
$proxyPy = @'
import socket, sys
srv = socket.socket(); srv.bind(("127.0.0.1", 0)); srv.listen(16)
open(sys.argv[1], "w").write(str(srv.getsockname()[1]))
while True:
    c, _ = srv.accept()
    open(sys.argv[2], "a").write("hit\n")
    c.close()
'@
Write-File (Join-Path $W 'proxy.py') $proxyPy
[IO.File]::WriteAllText((Join-Path $W 'proxy-hits'), '')
$script:Proxy = Start-Proc $py @((Q (Join-Path $W 'proxy.py')), (Q (Join-Path $W 'proxy-port')), (Q (Join-Path $W 'proxy-hits'))) (Join-Path $W 'proxy')
if (-not (Wait-Until 60 { (Read-Text (Join-Path $W 'proxy-port')).Trim() -ne '' })) { Write-Host 'the counting proxy never started'; exit 2 }
$dead = 'http://127.0.0.1:' + (Read-Text (Join-Path $W 'proxy-port')).Trim()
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
        FRIDAY_SESSION = ('open-' + $PID + '-' + $name)
        FRIDAY_TEST_APP_DIRS = $menuDirs; FRIDAY_TEST_PLACES = $bins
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
    $outcome = ''; $effect = ''; $needs = $false; $approval = ''
    if ($m.Count -gt 0) {
        try {
            $j = $m[$m.Count - 1].Value | ConvertFrom-Json
            $outcome = [string](Find-Prop $j 'outcome'); $effect = [string](Find-Prop $j 'effect')
            $nc = Find-Prop $j 'needs_confirmation'; if ($nc) { $needs = $true; $approval = [string](Find-Prop $nc 'approval_id') }
        } catch { }
    }
    return [pscustomobject]@{ Rc = $rc; Out = $out; Ms = $ms; Said = $result
        Completed = ($outcome -eq 'completed'); Dispatched = ($effect -eq 'dispatched'); NeedsConfirmation = $needs; ApprovalId = $approval }
}
function Proxy-Hits { Count-Of (Join-Path $W 'proxy-hits') }

# Waits for the recorder of <name> to have run <n> times, then a moment more, so a second start would show.
function Wait-Ran([string]$name, [int]$n) {
    $null = Wait-Until 15 { (Ran-Count $name) -ge $n }
    Start-Sleep -Milliseconds 400
}
# check_open <stack> <goal> <Name>: one exact open, every claim asserted.
$script:OpenMs = New-Object 'System.Collections.Generic.List[int]'
function Check-Open($stack, [string]$goal, [string]$name) {
    $c0 = Calls-Model $stack; $r0 = Ran-Count $name; $t0 = Ran-Total
    $r = Ask $stack $goal
    Wait-Ran $name ($r0 + 1)
    $dm = (Calls-Model $stack) - $c0
    $bad = ''
    if ($dm -ne 0) { $bad += " model calls $dm;" }
    if ((Ran-Count $name) - $r0 -ne 1) { $bad += " the program ran $((Ran-Count $name) - $r0) times;" }
    if ((Ran-Total) - $t0 -ne 1) { $bad += " $((Ran-Total) - $t0) programs ran in all;" }
    if (-not $r.Completed) { $bad += ' not completed;' }
    if (-not $r.Dispatched) { $bad += ' effect is not dispatched;' }
    if ($r.Said -ne "Requested the launch of $name.") { $bad += " said '$($r.Said)';" }
    if ($r.Said -match '(^|[^a-z])(opened|is open|checked|verified)([^a-z]|$)') { $bad += ' the answer claims it is open;' }
    if (-not $bad) { Pass "$goal : 0 model calls, that program started once and no other, dispatched, ""$($r.Said)"" ($($r.Ms) ms)"; $script:OpenMs.Add($r.Ms) }
    else { Fail "${goal}:$bad"; $r.Out -split "`n" | Select-Object -Last 8 | ForEach-Object { Write-Host "       $_" } }
}
# check_model <stack> <goal>: nothing is started and the model is asked.
function Check-Model($stack, [string]$goal) {
    $c0 = Calls-Model $stack; $t0 = Ran-Total
    $null = Ask $stack $goal
    Start-Sleep -Milliseconds 400
    if ((Ran-Total) -eq $t0) { Pass "$goal : nothing was started" } else { Fail "$goal : a program was started" }
    if ((Calls-Model $stack) - $c0 -gt 0) { Pass "$goal : the model was asked (the normal path)" } else { Fail "$goal : no model call, so it took a shortcut" }
}

$main = $null; $priv = $null; $askall = $null; $stub = $null
try {
    Write-Host 'starting 4 stacks: the real host (normal, private, ask-all) and a stand-in host (switch, old host)'
    $main = Start-Stack 'main'
    $priv = Start-Stack 'priv' @{ FRIDAY_PRIVATE = '1' }
    $askall = Start-Stack 'askall' @{ FRIDAY_AUTONOMY = 'ask-all' }
    $stub = Start-Stack 'stub' @{} -Stub
    foreach ($s in $main, $priv, $askall, $stub) { Wait-Running $s; Pass "daemon $($s.Name) running" }

    Write-Host 'one exact name: no model, one start, dispatched (the real host reads the menu)'
    foreach ($n in $UNIQUE) { Check-Open $main "open $n" $n }
    if ($script:OpenMs.Count -gt 0) {
        $mean = [int](($script:OpenMs | Measure-Object -Average).Average)
        Write-Host "  exact-open ask, friday-ctl start to answer: mean $mean ms over $($script:OpenMs.Count) asks (LiveBench)"
    }
    Check-Open $main 'launch Calculator' 'Calculator'
    Check-Open $main 'please open the firefox app.' 'Firefox'
    Check-Open $main 'can you open firefox?' 'Firefox'
    Check-Open $main 'Hey Friday, could you launch Text Editor, please' 'Text Editor'
    Write-Host 'the same program in the all-users and the per-user menu is one program'
    Check-Open $main 'open Paint' 'Paint'

    Write-Host 'an app named like a question about the weather: still no web lookup'
    $h0 = Proxy-Hits
    Check-Open $main 'open Weather' 'Weather'
    if ((Proxy-Hits) -eq $h0) { Pass 'open Weather: no connection was made to the proxy (no web search)' } else { Fail "open Weather made $((Proxy-Hits) - $h0) web connection(s)" }
    $h0 = Proxy-Hits; $null = Ask $main 'what is the weather in Paris today'
    if ((Proxy-Hits) -gt $h0) { Pass '(control) a question about the weather does make web connections, so the counter sees them' }
    else { Fail '(control) the weather question made no connection: the proxy counter would not see a search' }

    Write-Host 'not exactly one, or not a program to open: nothing starts, the model path is used'
    foreach ($g in 'open Notepad', 'open Note', 'open Pai', 'open zzz-no-such-app', 'open Paint?', 'open the door', 'open README',
                   'open Paint and then tell me a joke', 'open Uninstall Acme', 'open Acme Help', 'open Command Thing', 'open Editor Safe Mode',
                   'open Remote Tool', 'open Admin Tool', 'open Outside Tool', 'open Session Tool', 'open Script Tool',
                   'open Advertised Tool', 'open Junction Tool') {
        Check-Model $main $g
    }
    if ($script:ShortCase) {
        Check-Model $main 'open Shell Tool'     # POWERS~1.EXE: its long name is powershell.exe
        Check-Open $main 'open Short Tool' 'Short Tool'     # a short path to a program in a known place: started by its long form
    } else { Write-Host '  (no short 8.3 names on this volume: those cases are skipped; the unit tests cover them)' }
    foreach ($ranFile in 'outside-tool', 'logoff', 'python3', 'advertised', 'powershell') {
        if (Test-Path (Join-Path $bins "$ranFile.ran")) { Fail "$ranFile.exe ran" }
    }
    if (Test-Path (Join-Path $linkReal 'junction-tool.ran')) { Fail 'the program behind the junction ran' } else { Pass 'nothing behind a junction, outside the places, called logoff or python3, or advertised ran' }

    Write-Host 'a shortcut deleted just before the ask: nothing is started'
    # Clock was opened once above, so its recorder already holds one line: count what is NEW.
    $t0 = Ran-Total; $k0 = Ran-Count 'Clock'
    Remove-Item (Join-Path $allMenu 'Clock.lnk') -Force
    $r = Ask $main 'open Clock'
    Start-Sleep -Milliseconds 400
    if ((Ran-Total) -eq $t0 -and (Ran-Count 'Clock') -eq $k0) { Pass "open Clock: nothing new started (clock ran $k0 time before)" } else { Fail "open Clock: a program started though its shortcut was gone (total $t0 -> $(Ran-Total), clock $k0 -> $(Ran-Count 'Clock'))" }
    if ($r.Said -ne 'Requested the launch of Clock.') { Pass "and it did not say it asked for the launch (""$($r.Said)"")" } else { Fail 'open Clock: said it asked for the launch' }

    Write-Host 'find-launch off: as before'
    $cfg = Join-Path (Join-Path $main.P 'roaming') 'friday'
    New-Item -ItemType Directory -Force $cfg | Out-Null
    Write-File (Join-Path $cfg 'features-off') "find-launch`n"
    Check-Model $main 'open Calculator'
    Remove-Item (Join-Path $cfg 'features-off') -Force

    Write-Host 'ask-all: it asks first, nothing is started'
    $t0 = Ran-Total; $c0 = Calls-Model $askall
    $r = Ask $askall 'open Calculator'
    Start-Sleep -Milliseconds 400
    if ((Ran-Total) -eq $t0) { Pass 'ask-all: nothing was started' } else { Fail 'ask-all: a program started without a yes' }
    if ((Calls-Model $askall) -eq $c0) { Pass 'ask-all: with no model call (the exact open chose, the gate asked)' } else { Fail 'ask-all: the model was asked' }
    if ($r.NeedsConfirmation -and $r.ApprovalId) { Pass 'ask-all: it asked (needs_confirmation with an approval id)' } else { Fail "ask-all: no approval was asked for: $($r.Out)" }
    if ($r.Rc -eq 3) { Pass 'ask-all: the ask ended waiting for a yes (exit 3)' } else { Fail "ask-all: exit $($r.Rc), not 3: $($r.Out)" }

    Write-Host 'private mode: the same exact open'
    $h0 = Proxy-Hits
    Check-Open $priv 'open Weather' 'Weather'
    if ((Proxy-Hits) -eq $h0) { Pass 'private: no web connection' } else { Fail 'private: open Weather made a web connection' }

    Write-Host 'an old host (no Start menu verbs): the model decides, nothing starts, nothing opens by name'
    Write-File (Join-Path $stub.Host 'old') 'old'
    $c0 = Calls-Model $stub
    $null = Ask $stub 'open Firefox'
    if ((Calls-Model $stub) - $c0 -gt 0) { Pass 'old host: the model was asked' } else { Fail 'old host: no model call' }
    if ((Calls-Host $stub 'windows.startapps').Count -ge 1) { Pass 'old host: the daemon did ask it for the list' } else { Fail 'old host: the list was never asked for, so the case proves nothing' }
    if ((Calls-Host $stub 'windows.openstart').Count -eq 0 -and (Calls-Host $stub 'windows.open').Count -eq 0) { Pass 'old host: nothing was started, by name or otherwise' }
    else { Fail "old host: $((Calls-Host $stub 'windows.open').Count) opens, $((Calls-Host $stub 'windows.openstart').Count) openstarts" }
    Remove-Item (Join-Path $stub.Host 'old') -Force

    Write-Host 'switch to an open window (a stand-in host gives the window list)'
    Write-File (Join-Path $stub.Host 'startapps.json') '{"apps":[{"name":"Firefox","key":"00aa00aa00aa00aa","target":"C:\\Apps\\firefox.exe"},{"name":"Mail","key":"00bb00bb00bb00bb","target":"C:\\Apps\\mail.exe"}]}'
    Write-File (Join-Path $stub.Host 'windows.json') '[{"id":"win-11","title":"one","process":"firefox.exe","state":"Normal"},{"id":"win-12","title":"inbox","process":"mail.exe","state":"Normal"},{"id":"win-13","title":"draft","process":"mail.exe","state":"Normal"}]'
    $c0 = Calls-Model $stub; $o0 = (Calls-Host $stub 'windows.openstart').Count
    $r = Ask $stub 'switch to firefox'
    if ((Calls-Model $stub) - $c0 -eq 0) { Pass 'switch to firefox: 0 model calls' } else { Fail 'switch to firefox: the model was asked' }
    $focus = @(Calls-Host $stub 'windows.focus')
    if ($focus.Count -eq 1 -and $focus[0] -eq 'windows.focus win-11') { Pass 'exactly one focus, of the one firefox window' } else { Fail "firefox window not focused once: $($focus -join ', ')" }
    if ($r.Completed -and $r.Dispatched) { Pass 'and the goal ended completed, dispatched' } else { Fail 'switch to firefox: not completed/dispatched' }
    if ($r.Said -like 'Requested a switch to firefox*') { Pass "and says it requested the switch (""$($r.Said)"")" } else { Fail "switch said: $($r.Said)" }
    if ((Calls-Host $stub 'windows.openstart').Count -eq $o0) { Pass 'and nothing was started' } else { Fail 'a switch started an app' }
    $c0 = Calls-Model $stub
    $null = Ask $stub 'switch to mail'
    if ((Calls-Host $stub 'windows.focus').Count -eq 1) { Pass 'two mail windows: none was picked' } else { Fail 'picked one of two windows' }
    if ((Calls-Model $stub) - $c0 -gt 0) { Pass 'and the model path was used' } else { Fail 'no model call for an ambiguous switch' }

    # The host's own two reads, driven without the daemon: what is listed, and what would still start.
    Write-Host 'the real host: a shortcut changed between the list and the start is refused'
    $cli = Join-Path $W 'menu-cli'
    foreach ($n in 'Alpha', 'Beta', 'Gamma', 'Delta', 'Epsilon') { New-Lnk $cli '' $n (Target-Of ($n.ToLower() + '.exe')) }
    # One odd folder must not switch the menu off: an empty folder 12 levels deep is ignored ...
    $deep = $cli; foreach ($n in 1..12) { $deep = Join-Path $deep "d$n" }
    New-Item -ItemType Directory -Force $deep | Out-Null
    # A network path (a documentation address: nothing is there). It must not be listed, and listing must not wait on it.
    New-Lnk $cli '' 'Remote' '\\192.0.2.1\share\remote.exe'
    $r = Host-Cli $cli @('--start-apps')
    $apps = @(); try { $apps = @($r.Out | ConvertFrom-Json) } catch { }
    $names = @($apps | ForEach-Object { $_.name })
    if ($r.Rc -eq 0 -and ('Alpha', 'Beta', 'Gamma', 'Delta', 'Epsilon' | Where-Object { $names -notcontains $_ }).Count -eq 0) { Pass "host lists the 5 local programs ($($r.Ms) ms)" } else { Fail "host listing: rc $($r.Rc) names '$($names -join ',')'" }
    if ($names -notcontains 'Remote') { Pass 'a shortcut to a network path is not listed' } else { Fail 'a network path was listed' }
    if ($r.Ms -lt 5000) { Pass "the listing did not wait on the unreachable network path ($($r.Ms) ms; the unit tests prove no file access precedes the path rules)" } else { Fail "the listing took $($r.Ms) ms: it may have waited on the network path" }
    function App-Of([string]$n) { $apps | Where-Object { $_.name -eq $n } | Select-Object -First 1 }
    # 'would start' only for exit 0 with the expected line; 'refused' only for exit 1 with exactly StartChanged (a crash, a timeout or any other output is neither).
    function Start-Result($a) { Host-Cli $cli @('--start-check', [string]$a.name, [string]$a.key, [string]$a.target) }
    function Would-Start($r) { $r.Rc -eq 0 -and $r.Out -like 'would start: *' }
    function Refused($r) { $r.Rc -eq 1 -and $r.Out -eq 'StartChanged' }
    $a = App-Of 'Alpha'
    if (Would-Start (Start-Result $a)) { Pass 'unchanged: it would start' } else { Fail 'unchanged shortcut refused' }
    if (Refused (Start-Result @{ name = 'Alpha'; key = 'ffffffffffffffff'; target = $a.target })) { Pass 'a forged key is refused' } else { Fail 'a forged key was accepted' }
    if (Refused (Start-Result @{ name = 'Alpha'; key = $a.key; target = (Join-Path $bins 'beta.exe') })) { Pass 'a different program than listed is refused' } else { Fail 'a different program was accepted' }
    $b = App-Of 'Beta';    New-Lnk $cli '' 'Beta' (Target-Of 'other.exe')
    if (Refused (Start-Result $b)) { Pass 'retargeted after the list: refused' } else { Fail 'a retargeted shortcut was accepted' }
    $g = App-Of 'Gamma';   New-Lnk $cli '' 'Gamma' $g.target '--evil'
    if (Refused (Start-Result $g)) { Pass 'given arguments after the list: refused' } else { Fail 'a shortcut with arguments was accepted' }
    $d = App-Of 'Delta';   $lnk = Join-Path $cli 'Delta.lnk'; $bytes = [IO.File]::ReadAllBytes($lnk); $bytes[0x15] = $bytes[0x15] -bor 0x20; [IO.File]::WriteAllBytes($lnk, $bytes)
    if (Refused (Start-Result $d)) { Pass 'made to run as administrator after the list: refused' } else { Fail 'a run-as-administrator shortcut was accepted' }
    $e = App-Of 'Epsilon'; New-Lnk $cli '' 'Epsilon' (Target-Of 'cmd.exe')
    if (Refused (Start-Result $e)) { Pass 'retargeted to a command interpreter: refused' } else { Fail 'a shortcut to cmd was accepted' }
    # ... while a shortcut that deep makes the whole menu give no rows (a duplicate could hide there).
    New-Lnk $deep '' 'Deep Tool' (Target-Of 'deep-tool.exe')
    $r = Host-Cli $cli @('--start-apps')
    $apps2 = @(); try { $apps2 = @($r.Out | ConvertFrom-Json) } catch { }
    if ($r.Rc -eq 0 -and $apps2.Count -eq 0) { Pass 'a shortcut deeper than the limit: the menu gives no rows' } else { Fail "a too deep shortcut: rc $($r.Rc), $($apps2.Count) rows" }
    Remove-Item (Join-Path $cli 'd1') -Recurse -Force
    Remove-Item (Join-Path $cli 'Alpha.lnk') -Force
    if (Refused (Start-Result $a)) { Pass 'deleted after the list: refused' } else { Fail 'a deleted shortcut was accepted' }

    Write-Host 'cost: what the daemon logged for the exact opens'
    $us = @()
    foreach ($f in 'daemon.out', 'daemon.err') {
        foreach ($l in (Lines-Of (Join-Path $main.P $f))) { if ($l -match 'exact open: one row, found in (\d+) us') { $us += [int]$Matches[1] } }
    }
    if ($us.Count -gt 0) {
        $sorted = $us | Sort-Object
        Write-Host "  exact open, list to row: first $($us[0]) us, median $($sorted[[int]($sorted.Count / 2)]) us, max $($sorted[-1]) us over $($us.Count) asks"
    } else { Write-Host '  (the daemon logged no "found in" line)' }
} catch {
    Fail "the run broke: $($_.Exception.Message)"
} finally {
    Restore-Env
    foreach ($s in $main, $priv, $askall, $stub) {
        if ($s) {
            if ($script:Fails -gt 0) {
                Write-Host "---- diagnostics: $($s.Name)"
                foreach ($f in 'daemon.out', 'daemon.err', 'fake.err', 'stub.err') { $p2 = Join-Path $s.P $f; if (Test-Path $p2) { Write-Host "-- $f"; Lines-Of $p2 | Select-Object -Last 8 | ForEach-Object { Write-Host "   $_" } } }
                $e = Join-Path $s.Host 'errors'; if (Test-Path $e) { Write-Host '-- host errors'; Lines-Of $e | Select-Object -Last 5 | ForEach-Object { Write-Host "   $_" } }
            }
            foreach ($proc in $s.Daemon, $s.Fake, $s.Stub) { Stop-Tree $proc }
        }
    }
    # Cleanup never ends the run by itself (a failed cleanup is shown, not thrown): the checks above decide.
    try { Stop-Tree $script:Proxy } catch { Write-Host "cleanup (proxy): $($_.Exception.Message)" }
    foreach ($left in @($script:Procs.ToArray())) { try { Stop-Tree $left } catch { Write-Host "cleanup (process): $($_.Exception.Message)" } }
    try { $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($shell) } catch { Write-Host "cleanup (com): $($_.Exception.Message)" }
    try { Remove-Item $W -Recurse -Force -ErrorAction SilentlyContinue } catch { }
}
# Nothing may have left the machine or started an agent.
Write-Host ''
if ($script:Fails -eq 0) { Write-Host "open.ps1: all passed ($([int]($script:Clock.ElapsedMilliseconds / 1000)) s)"; exit 0 }
Write-Host "open.ps1: $($script:Fails) failed"; exit 1
