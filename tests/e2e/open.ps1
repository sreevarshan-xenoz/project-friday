# End-to-end exact open and switch on Windows (switch find-launch; I2 in docs/roadmap/friday-live.md,
# the Windows twin of tests/e2e/open.sh), hermetic like responsive.ps1: the real daemon and
# friday-ctl on a private profile, the fake model counting every call it gets, a stand-in Windows
# host on the daemon's named pipe that RECORDS what it is asked and starts nothing, a Start menu
# made up in a temp folder (FRIDAY_TEST_APP_DIRS: the machine's own menu is never read) whose
# shortcuts point at empty files, and a proxy that only counts the connections made to it (so any web
# lookup shows). It requires, for EACH case and not just the last:
#   - "open <name>" for each of the 18 names that exactly one program has, "launch <name>", a polite
#     ask: 0 model calls, the host was asked to start that one shortcut once (and asked nothing else
#     about apps), the goal ended completed and dispatched, and the answer is
#     "Requested the launch of <name>." (never opened/open/checked),
#   - the same program under one name in the all-users and the per-user menu is one program (opens),
#   - "open Weather" (an app, though the word is a weather question's) makes no web connection,
#   - two shortcuts with the same name for two programs, a prefix, a part of a name, an unknown
#     name, "open Paint?", "open the door", an uninstaller, a help shortcut, a command-interpreter
#     shortcut and a shortcut with arguments: the host is NOT asked to start anything and the
#     normal path (the model) is used,
#   - a shortcut deleted after the daemon read the menu: nothing is started,
#   - "switch to <app>" focuses the one open window of the app with 0 model calls, and never
#     picks between two windows,
#   - find-launch off: the same ask goes to the model as before,
#   - ask-all: it asks first and nothing is started,
#   - private mode: the same exact open, 0 model calls.
# On a CI runner (CI is set) it also checks the real Windows host's exact resolver
# (`friday-windows-host.exe --resolve-shortcut`) against shortcuts made in the runner's own
# per-user Start menu under a unique folder, removed again.
# What it cannot drive: starting a real program (nothing here may), so "the host starts the shortcut"
# is the host's own resolver check above plus the stand-in's record of the request.
# Prints the exact-open ask times (ms) and the daemon's own "found in N us" lines for LiveBench.
#
# Usage (Windows, PowerShell 7; needs Python for the fake model and the counting proxy):
#   pwsh tests/e2e/open.ps1 [-Bin <folder with friday-daemon.exe and friday-ctl.exe>]  (default: the MSI's folder)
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
if (-not $daemonExe -or -not $ctlExe) { Write-Host "no daemon/friday-ctl in $Bin"; exit 2 }
$pyCmd = Get-Command python, python3 -CommandType Application -ErrorAction SilentlyContinue |
    Where-Object { $_.Source -notmatch 'WindowsApps' } | Select-Object -First 1
if (-not $pyCmd) { Write-Host 'open.ps1 needs Python (for the fake model and the counting proxy)'; exit 2 }
$py = $pyCmd.Source
$psExe = (Get-Process -Id $PID).Path
$utf8 = New-Object System.Text.UTF8Encoding $false

$W = Join-Path ([IO.Path]::GetTempPath()) ('friday-open-' + [guid]::NewGuid().ToString('N').Substring(0, 8))
New-Item -ItemType Directory -Force $W | Out-Null
$W = (Resolve-Path $W).Path
$script:Clock = [Diagnostics.Stopwatch]::StartNew()
function Now { [int]$script:Clock.ElapsedMilliseconds }
$script:Procs = New-Object 'System.Collections.Generic.List[object]'
$script:Fails = 0
$script:RealMenu = $null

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

# ---- the made-up Start menu: all users, this user, 20 shortcuts for 18 names + traps ----------
$bins = Join-Path $W 'bin'; $allMenu = Join-Path $W 'menu-all'; $userMenu = Join-Path $W 'menu-user'
foreach ($d in $bins, $allMenu, $userMenu) { New-Item -ItemType Directory -Force $d | Out-Null }
$shell = New-Object -ComObject WScript.Shell
function New-Lnk([string]$dir, [string]$sub, [string]$name, [string]$targetFile, [string]$arguments = '') {
    $folder = if ($sub) { Join-Path $dir $sub } else { $dir }
    New-Item -ItemType Directory -Force $folder | Out-Null
    $target = Join-Path $bins $targetFile
    if (-not (Test-Path $target)) { [IO.File]::WriteAllBytes($target, [byte[]]@()) }   # an empty file: never started
    $lnk = $shell.CreateShortcut((Join-Path $folder "$name.lnk"))
    $lnk.TargetPath = $target
    if ($arguments) { $lnk.Arguments = $arguments }
    $lnk.Save()
}
$UNIQUE = @('Firefox', 'Foot', 'Brave Web Browser', 'Brave Beta', 'Files', 'Calculator', 'Text Editor', 'Music Player', 'Video Player',
            'Image Viewer', 'Settings', 'Calendar', 'Mail', 'Notes', 'Maps', 'Clock', 'Weather', 'Terminal')
foreach ($n in $UNIQUE) { New-Lnk $allMenu '' $n (($n.ToLower() -replace ' ', '-') + '.exe') }
# The same name for two programs (two shortcuts, in two folders): 20 in all.
New-Lnk $allMenu 'Accessories' 'Notepad' 'notepad-a.exe'
New-Lnk $userMenu 'Tools' 'Notepad' 'notepad-b.exe'
# The same program under the same name in the all-users and the per-user menu: ONE program.
New-Lnk $allMenu '' 'Paint' 'paint.exe'
New-Lnk $userMenu '' 'Paint' 'paint.exe'
# Not programs to open: an uninstaller, help, a command interpreter, a shortcut with arguments.
New-Lnk $allMenu 'Acme' 'Uninstall Acme' 'unins.exe'
New-Lnk $allMenu 'Acme' 'Acme Help' 'acmehelp.exe'
New-Lnk $allMenu '' 'Command Thing' 'cmd.exe'
New-Lnk $allMenu '' 'Editor Safe Mode' 'editor.exe' '--safe-mode'
$menuDirs = "$allMenu;$userMenu"

# ---- the stand-in Windows host: records every request, starts nothing -------------------------
# One request per connection, as the real host does. <dir>\calls has one line per request:
# "windows.open <path> shortcut=<True|False>", "windows.focus <window_id>", "windows.findapp <query>",
# or just the action. windows.list answers with <dir>\windows.json when it exists.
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
        if ($action -eq 'windows.open') { $line = "$action $([string]$pl.path) shortcut=$([bool]$pl.shortcut)" }
        elseif ($action -eq 'windows.focus') { $line = "$action $([string]$pl.window_id)" }
        elseif ($action -eq 'windows.findapp') { $line = "$action $([string]$pl.query)" }
        Log 'calls' $line
        $output = '{}'
        if ($action -eq 'windows.list') {
            $f = Join-Path $Dir 'windows.json'
            $output = if (Test-Path $f) { [IO.File]::ReadAllText($f) } else { '[]' }
        } elseif ($action -eq 'windows.open') {
            $output = '{"launched":"x","window":null}'
        } elseif ($action -eq 'windows.findapp') {
            $output = '{"apps":[]}'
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
function Start-Stack([string]$name, [hashtable]$extra = @{}) {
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
        FRIDAY_TEST_APP_DIRS = $menuDirs
        FAKE_MODEL_PORT = "$port"; FAKE_MODEL_PAUSE = '0'; FAKE_MODEL_CALL_LOG = (Join-Path $P 'calls')
        PATH = ($nobin + ';' + [Environment]::GetEnvironmentVariable('PATH'))
    }
    foreach ($k in $extra.Keys) { $vars[$k] = [string]$extra[$k] }
    foreach ($k in $vars.Keys) { Set-Env $k $vars[$k] }
    $stack = @{ Name = $name; P = $P; Env = $vars; Host = (Join-Path $P 'host') }
    $pipeName = 'friday-windows-' + $vars.FRIDAY_SESSION
    $stack.Stub = Start-Proc $psExe @('-NoProfile', '-File', (Q (Join-Path $W 'stubhost.ps1')), '-PipeName', $pipeName, '-Dir', (Q $stack.Host)) (Join-Path $P 'stub')
    $stack.Fake = Start-Proc $py @((Q (Join-Path $repo 'tests/e2e/fake_model.py')), (Q (Join-Path $P 'port')), (Q (Join-Path $P 'model.log'))) (Join-Path $P 'fake')
    if (-not (Wait-Until 90 { (Read-Text (Join-Path $P 'port')).Trim() -eq "$port" })) { Restore-Env; throw "the fake model of $name never started" }
    if (-not (Wait-Until 60 { Test-Path (Join-Path $stack.Host 'listening') })) { Restore-Env; throw "the stand-in host of $name never started" }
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
    return [pscustomobject]@{ Rc = $rc; Out = $out; Ms = $ms; Said = $result
        Completed = ($out -match '"outcome":\s*"completed"'); Dispatched = ($out -match '"effect":\s*"dispatched"') }
}
function Proxy-Hits { Count-Of (Join-Path $W 'proxy-hits') }

# check_open <stack> <goal> <Name>: one exact open, every claim asserted.
$script:OpenMs = New-Object 'System.Collections.Generic.List[int]'
function Check-Open($stack, [string]$goal, [string]$name) {
    $c0 = Calls-Model $stack; $o0 = (Calls-Host $stack 'windows.open').Count; $f0 = (Calls-Host $stack 'windows.findapp').Count
    $r = Ask $stack $goal
    $dm = (Calls-Model $stack) - $c0
    $opens = @(Calls-Host $stack 'windows.open')
    $bad = ''
    if ($dm -ne 0) { $bad += " model calls $dm;" }
    if ($opens.Count - $o0 -ne 1) { $bad += " host open requests $($opens.Count - $o0);" }
    elseif ($opens[-1] -ne "windows.open $name shortcut=True") { $bad += " host was asked '$($opens[-1])' not '$name' as a shortcut;" }
    if ((Calls-Host $stack 'windows.findapp').Count -ne $f0) { $bad += ' the host was asked to search apps;' }
    if (-not $r.Completed) { $bad += ' not completed;' }
    if (-not $r.Dispatched) { $bad += ' effect is not dispatched;' }
    if ($r.Said -ne "Requested the launch of $name.") { $bad += " said '$($r.Said)';" }
    if ($r.Said -match '(^|[^a-z])(opened|is open|checked|verified)([^a-z]|$)') { $bad += ' the answer claims it is open;' }
    if (-not $bad) { Pass "$goal : 0 model calls, the host was asked for that one shortcut once, dispatched, ""$($r.Said)"" ($($r.Ms) ms)"; $script:OpenMs.Add($r.Ms) }
    else { Fail "${goal}:$bad"; $r.Out -split "`n" | Select-Object -Last 8 | ForEach-Object { Write-Host "       $_" } }
}
# check_not_exact <stack> <goal>: nothing is started and the model is asked.
function Check-Model($stack, [string]$goal) {
    $c0 = Calls-Model $stack; $o0 = (Calls-Host $stack 'windows.open').Count
    $null = Ask $stack $goal
    if ((Calls-Host $stack 'windows.open').Count -eq $o0) { Pass "$goal : the host was not asked to start anything" } else { Fail "$goal : an app was started" }
    if ((Calls-Model $stack) - $c0 -gt 0) { Pass "$goal : the model was asked (the normal path)" } else { Fail "$goal : no model call, so it took a shortcut" }
}

$main = $null; $priv = $null; $askall = $null
try {
    Write-Host 'starting 3 stacks (normal, private, ask-all)'
    $main = Start-Stack 'main'
    $priv = Start-Stack 'priv' @{ FRIDAY_PRIVATE = '1' }
    $askall = Start-Stack 'askall' @{ FRIDAY_AUTONOMY = 'ask-all' }
    foreach ($s in $main, $priv, $askall) { Wait-Running $s; Pass "daemon $($s.Name) running" }

    Write-Host 'one exact name: no model, one launch, dispatched'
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

    Write-Host 'not exactly one: nothing is launched, the model path is used'
    foreach ($g in 'open Notepad', 'open Note', 'open Pai', 'open zzz-no-such-app', 'open Paint?', 'open the door', 'open README',
                   'open Paint and then tell me a joke', 'open Uninstall Acme', 'open Acme Help', 'open Command Thing', 'open Editor Safe Mode') {
        Check-Model $main $g
    }

    Write-Host 'a shortcut deleted after the daemon read the menu: nothing is started'
    Remove-Item (Join-Path $allMenu 'Clock.lnk') -Force
    Check-Model $main 'open Clock'

    Write-Host 'switch to an open window'
    Write-File (Join-Path $main.Host 'windows.json') '[{"id":"win-11","title":"one","process":"firefox.exe","state":"Normal"},{"id":"win-12","title":"inbox","process":"mail.exe","state":"Normal"},{"id":"win-13","title":"draft","process":"mail.exe","state":"Normal"}]'
    $c0 = Calls-Model $main; $o0 = (Calls-Host $main 'windows.open').Count
    $r = Ask $main 'switch to firefox'
    if ((Calls-Model $main) - $c0 -eq 0) { Pass 'switch to firefox: 0 model calls' } else { Fail 'switch to firefox: the model was asked' }
    $focus = @(Calls-Host $main 'windows.focus')
    if ($focus.Count -eq 1 -and $focus[0] -eq 'windows.focus win-11') { Pass 'exactly one focus, of the one firefox window' } else { Fail "firefox window not focused once: $($focus -join ', ')" }
    if ($r.Completed -and $r.Dispatched) { Pass 'and the goal ended completed, dispatched' } else { Fail 'switch to firefox: not completed/dispatched' }
    if ($r.Said -like 'Requested a switch to firefox*') { Pass "and says it requested the switch (""$($r.Said)"")" } else { Fail "switch said: $($r.Said)" }
    if ((Calls-Host $main 'windows.open').Count -eq $o0) { Pass 'and nothing was launched' } else { Fail 'a switch launched an app' }
    $c0 = Calls-Model $main
    $null = Ask $main 'switch to mail'
    if ((Calls-Host $main 'windows.focus').Count -eq 1) { Pass 'two mail windows: none was picked' } else { Fail 'picked one of two windows' }
    if ((Calls-Model $main) - $c0 -gt 0) { Pass 'and the model path was used' } else { Fail 'no model call for an ambiguous switch' }

    Write-Host 'find-launch off: as before'
    $cfg = Join-Path (Join-Path $main.P 'roaming') 'friday'
    New-Item -ItemType Directory -Force $cfg | Out-Null
    Write-File (Join-Path $cfg 'features-off') "find-launch`n"
    Check-Model $main 'open Calculator'
    Remove-Item (Join-Path $cfg 'features-off') -Force

    Write-Host 'ask-all: it asks first, nothing is launched'
    $o0 = (Calls-Host $askall 'windows.open').Count
    $r = Ask $askall 'open Calculator'
    if ((Calls-Host $askall 'windows.open').Count -eq $o0) { Pass 'ask-all: the host was not asked to start anything' } else { Fail 'ask-all: an app was started without a yes' }
    if ($r.Rc -ne 0) { Pass "ask-all: the ask did not end as done (exit $($r.Rc))" } else { Fail "ask-all: the ask ended as done: $($r.Out)" }

    Write-Host 'private mode: the same exact open'
    Check-Open $priv 'open Weather' 'Weather'

    Write-Host 'cost: what the daemon logged for the exact opens'
    $us = @()
    foreach ($f in 'daemon.out', 'daemon.err') {
        foreach ($l in (Lines-Of (Join-Path $main.P $f))) { if ($l -match 'exact open: one row, found in (\d+) us') { $us += [int]$Matches[1] } }
    }
    if ($us.Count -gt 0) {
        $sorted = $us | Sort-Object
        Write-Host "  exact open, menu read to row: first $($us[0]) us, median $($sorted[[int]($sorted.Count / 2)]) us, max $($sorted[-1]) us over $($us.Count) asks"
    } else { Write-Host '  (the daemon logged no "found in" line)' }

    # The real host's exact resolver, against shortcuts made in the runner's own per-user menu.
    if ($hostExe -and $env:CI) {
        Write-Host 'the real host resolves exactly one shortcut (CI only: shortcuts made in the runner''s own Start menu)'
        $real = Join-Path ([Environment]::GetFolderPath('Programs')) ('FridayI2Test-' + [guid]::NewGuid().ToString('N').Substring(0, 6))
        $script:RealMenu = $real
        $a = Join-Path $real 'A'; $b = Join-Path $real 'B'
        New-Item -ItemType Directory -Force $a, $b | Out-Null
        $alpha = Join-Path $bins 'alpha.exe'; $twinA = Join-Path $bins 'twin-a.exe'; $twinB = Join-Path $bins 'twin-b.exe'; $doc = Join-Path $bins 'readme.txt'
        foreach ($f in $alpha, $twinA, $twinB, $doc) { [IO.File]::WriteAllBytes($f, [byte[]]@()) }
        function Make([string]$dir, [string]$name, [string]$target) { $l = $shell.CreateShortcut((Join-Path $dir "$name.lnk")); $l.TargetPath = $target; $l.Save() }
        Make $a 'FridayI2 Alpha' $alpha
        Make $a 'FridayI2 Twin' $twinA
        Make $b 'FridayI2 Twin' $twinB
        Make $b 'FridayI2 Alpha' $alpha     # the same program twice: still one
        Make $a 'FridayI2 Doc' $doc
        $res = @{}
        foreach ($n in 'FridayI2 Alpha', 'fridayi2 alpha', 'FridayI2 Twin', 'FridayI2 Doc', 'FridayI2 Alpha.exe', 'FridayI2') {
            $o = (& $hostExe --resolve-shortcut $n) -join ' '
            $res[$n] = @{ Rc = $LASTEXITCODE; Out = $o }
        }
        if ($res['FridayI2 Alpha'].Rc -eq 0 -and $res['FridayI2 Alpha'].Out -like '*alpha.exe') { Pass 'host: one program under a name (also listed twice) resolves to its program' } else { Fail "host: Alpha -> $($res['FridayI2 Alpha'] | ConvertTo-Json -Compress)" }
        if ($res['fridayi2 alpha'].Rc -eq 0) { Pass 'host: the name matches in any case' } else { Fail 'host: a lower-case name did not resolve' }
        if ($res['FridayI2 Twin'].Rc -ne 0) { Pass 'host: one name for two programs resolves to nothing' } else { Fail "host: Twin resolved to $($res['FridayI2 Twin'].Out)" }
        if ($res['FridayI2 Doc'].Rc -ne 0) { Pass 'host: a shortcut to a document resolves to nothing' } else { Fail "host: Doc resolved to $($res['FridayI2 Doc'].Out)" }
        if ($res['FridayI2 Alpha.exe'].Rc -ne 0 -and $res['FridayI2'].Rc -ne 0) { Pass 'host: a name that is not exactly the shortcut''s resolves to nothing' } else { Fail 'host: a partial name resolved' }
        Remove-Item $real -Recurse -Force -ErrorAction SilentlyContinue
        $script:RealMenu = $null
    } else { Write-Host '  (the real host check runs on CI with the installed host only)' }
} catch {
    Fail "the run broke: $($_.Exception.Message)"
} finally {
    Restore-Env
    foreach ($s in $main, $priv, $askall) {
        if ($s) {
            if ($script:Fails -gt 0) {
                Write-Host "---- diagnostics: $($s.Name)"
                foreach ($f in 'daemon.out', 'daemon.err', 'fake.err', 'stub.err') { $p2 = Join-Path $s.P $f; if (Test-Path $p2) { Write-Host "-- $f"; Lines-Of $p2 | Select-Object -Last 8 | ForEach-Object { Write-Host "   $_" } } }
                $e = Join-Path $s.Host 'errors'; if (Test-Path $e) { Write-Host '-- host errors'; Lines-Of $e | Select-Object -Last 5 | ForEach-Object { Write-Host "   $_" } }
            }
            foreach ($proc in $s.Daemon, $s.Fake, $s.Stub) { Stop-Tree $proc }
        }
    }
    Stop-Tree $script:Proxy
    foreach ($p in @($script:Procs)) { Stop-Tree $p }
    if ($script:RealMenu) { Remove-Item $script:RealMenu -Recurse -Force -ErrorAction SilentlyContinue }
    $null = [Runtime.InteropServices.Marshal]::ReleaseComObject($shell)
    try { Remove-Item $W -Recurse -Force -ErrorAction SilentlyContinue } catch { }
}
# Nothing may have left the machine or started an agent.
Write-Host ''
if ($script:Fails -eq 0) { Write-Host "open.ps1: all passed ($([int]($script:Clock.ElapsedMilliseconds / 1000)) s)"; exit 0 }
Write-Host "open.ps1: $($script:Fails) failed"; exit 1
