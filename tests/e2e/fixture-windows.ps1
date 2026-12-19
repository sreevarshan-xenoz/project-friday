# "Show me where" and a real click through the REAL UI Automation path, on the permanent test window
# (tests/fixtures/friday-fixture-win): the real friday-windows-host over its pipe, a real WinForms fixture.
#
# Runs ONLY inside a Windows test machine (the clean Windows 11 VM), in the desktop session (a scheduled
# task made with /it, like the other proof scripts: SendInput and UI Automation need that session). It moves
# the mouse. It is NOT run in CI and never on a person's own PC.
#
# Expects in $Dir: FridayFixture.cs (tests\fixtures\friday-fixture-win), host\friday-windows-host.exe (a
# published windows-host with its files). Writes $Dir\result.txt: PASS/FAIL/GAP lines and "fixture-windows: ok".
# The tray's ring (and a stub friday-ctl) are proven by their own scenario; this covers what the daemon's
# Windows control source reads: windows.ui_controls, windows.ui_locate, windows.ui_at_point.
param([string]$Dir = 'C:\fixtureproof')
$ErrorActionPreference = 'Stop'
$result = "$Dir\result.txt"; $log = "$Dir\fixture.log"
Remove-Item $result, $log -ErrorAction SilentlyContinue
$fails = 0; $gaps = 0
function Say($t) { Add-Content -Path $result -Value $t }
# A known gap in FRIDAY (not a failure of the run): shown and counted, like tests/e2e/fixture-linux.sh.
function Gap($t) { $script:gaps++; Say "  GAP   $t" }
function Check($what, $ok) { if (-not $ok) { $script:fails++ }; Say ("{0}  {1}" -f $(if ($ok) { 'PASS' } else { 'FAIL' }), $what) }

Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices;
public static class Px {
  [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr v);
  [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
  [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint dx, uint dy, uint d, UIntPtr e);
  [DllImport("kernel32.dll")] public static extern IntPtr GetConsoleWindow();
  [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
}
'@
[void][Px]::SetProcessDpiAwarenessContext([IntPtr](-4))
[void][Px]::ShowWindow([Px]::GetConsoleWindow(), 0)
function Click($x, $y) {
  [void][Px]::SetCursorPos([int]$x, [int]$y); Start-Sleep -Milliseconds 200
  [Px]::mouse_event(2, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 60
  [Px]::mouse_event(4, 0, 0, 0, [UIntPtr]::Zero); Start-Sleep -Milliseconds 500
}
function Mid($r) { @(($r[0] + [int]($r[2] / 2)), ($r[1] + [int]($r[3] / 2))) }

# The host's pipe: one framed request per connection (4-byte length, JSON), as the daemon speaks it.
$session = 'fixtureproof'
function Call([string]$intent, $payload) {
  $frame = @{ protocol_version = 1; message = @{ id = [guid]::NewGuid().ToString(); source = 'windows-adapter'; target = 'windows-host'; action = $intent; payload = $payload; reply_to = $null; timestamp = (Get-Date).ToUniversalTime().ToString('o') } }
  $bytes = [Text.Encoding]::UTF8.GetBytes(($frame | ConvertTo-Json -Depth 8 -Compress))
  $c = New-Object System.IO.Pipes.NamedPipeClientStream('.', "friday-windows-$session", [System.IO.Pipes.PipeDirection]::InOut)
  $c.Connect(8000)
  $c.Write([BitConverter]::GetBytes([int]$bytes.Length), 0, 4); $c.Write($bytes, 0, $bytes.Length); $c.Flush()
  $len = New-Object byte[] 4; [void]$c.Read($len, 0, 4)
  $n = [BitConverter]::ToInt32($len, 0); $buf = New-Object byte[] $n; $got = 0
  while ($got -lt $n) { $got += $c.Read($buf, $got, $n - $got) }
  $c.Dispose()
  ([Text.Encoding]::UTF8.GetString($buf) | ConvertFrom-Json).message.payload
}
function Clicks() { if (Test-Path $log) { @(Get-Content $log | Where-Object { $_ -like 'click *' }).Count } else { 0 } }
function LastClick() { @(Get-Content $log | Where-Object { $_ -like 'click *' }) | Select-Object -Last 1 }
function Controls() { Call 'windows.ui_controls' @{} }
# One match comes back as a single object, not a list: wrap a call in @( ) before .Count (a lone object has no Count in Windows PowerShell).
function Named($reply, $name) { @($reply.output.controls | Where-Object { $_.name -eq $name }) }
function Near($a, $b) { ([Math]::Abs($a - $b) -le 3) }

$fx = $null; $hostProc = $null
try {
  # ---- the stage: build the fixture with the inbox compiler, start the host and the fixture ----
  foreach ($n in 'FridayFixture', 'friday-windows-host') { Get-Process $n -ErrorAction SilentlyContinue | Stop-Process -Force }
  $csc = 'C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe'
  & $csc /nologo /target:winexe /out:"$Dir\FridayFixture.exe" /r:System.Windows.Forms.dll /r:System.Drawing.dll "$Dir\FridayFixture.cs"
  Check 'the fixture builds with the inbox C# compiler' (Test-Path "$Dir\FridayFixture.exe")
  $env:FRIDAY_SESSION = $session
  $hostProc = Start-Process "$Dir\host\friday-windows-host.exe" -PassThru -WindowStyle Hidden
  $env:FIXTURE_LOG = $log
  $fx = Start-Process "$Dir\FridayFixture.exe" -PassThru
  $geo = $null
  for ($i = 0; $i -lt 100 -and -not $geo; $i++) { Start-Sleep -Milliseconds 300; if (Test-Path $log) { $geo = (Get-Content $log | Where-Object { $_ -like 'geometry *' } | Select-Object -First 1) } }
  Check 'the fixture is up and reported its own layout' ($null -ne $geo)
  $g = ($geo -replace '^geometry ', '') | ConvertFrom-Json
  # Bring it to the front with a real click on its empty background (a script may not ask for the focus).
  Click ($g.save[0] + 480) ($g.save[1] + 330)

  # ---- windows.ui_controls ----
  # A host that just started may answer {"ok":false} or a partial list (flagged truncated) on its first reads:
  # read again, bounded, until a whole one (the host retries a little itself; this covers the cold VM).
  $c = $null
  for ($i = 0; $i -lt 20; $i++) {
    try { $c = Controls } catch { $c = $null }
    if ($c -and $c.ok -ne $false -and -not $c.output.truncated -and @(Named $c 'Export as PDF').Count -eq 1) { break }
    Start-Sleep -Milliseconds 500
  }
  Say ('note  the host listed {0} controls, truncated={1}: {2}' -f @($c.output.controls).Count, $c.output.truncated, ((@($c.output.controls) | ForEach-Object { $_.role + ':' + $_.name }) -join ' | '))
  if ($c.output.truncated) { Gap 'windows.ui_controls cut the list short on a window of 13 controls (the walk budget ran out before the end)' }
  Check 'the host lists the fixture window' ($c.ok -ne $false -and $c.output.title -eq 'FRIDAY Fixture')
  foreach ($n in 'Save', 'Open', 'Export as PDF', 'Send', 'Dark mode', 'Show dialog', 'Change title') { Check "lists $n" (@(Named $c $n).Count -eq 1) }
  # A button named like a card field: the host may list it; the exact-label fast path's own filter never matches it.
  Say ('note  Credit card number is listed by the host: {0}' -f (@(Named $c 'Credit card number').Count -eq 1))
  Check 'Save is a Button, Dark mode a CheckBox' ((Named $c 'Save')[0].role -match 'Button' -and (Named $c 'Dark mode')[0].role -match 'Check')
  $apply = Named $c 'Apply'
  Check 'Apply is listed twice, each with the panel it sits in' ($apply.Count -eq 2 -and (@($apply.parent) -contains 'Left panel') -and (@($apply.parent) -contains 'Right panel'))
  Check 'the password box is never listed or named' (@($c.output.controls | Where-Object { $_.name -like '*passphrase*' -or $_.role -match 'asswor' }).Count -eq 0)
  Check 'the nameless button is not listed' (@($c.output.controls | Where-Object { [string]::IsNullOrWhiteSpace($_.name) }).Count -eq 0)
  Check 'the disabled button is not listed' (@(Named $c 'Disabled action').Count -eq 0)
  $edits = @($c.output.controls | Where-Object { $_.role -match 'dit|ext' -and $_.role -notmatch 'utton' })
  if ($edits.Count) { Gap ('a text field is listed by windows.ui_controls (role ' + $edits[0].role + '): the model is meant never to be offered text fields') }
  else { Say 'PASS  text fields are not listed' }
  $win = $c.output.window
  $inside = $true
  foreach ($k in $c.output.controls) { if ($k.bounds[0] -lt $win.x -or $k.bounds[1] -lt $win.y -or $k.bounds[0] + $k.bounds[2] -gt $win.x + $win.width -or $k.bounds[1] + $k.bounds[3] -gt $win.y + $win.height) { $inside = $false } }
  Check 'every control lies inside the window' $inside

  # ---- windows.ui_locate: the host's place agrees with where WinForms put the control ----
  $ex = (Named $c 'Export as PDF')[0]
  $l = Call 'windows.ui_locate' @{ id = $ex.id }
  Check 'Export as PDF is located, inside the window, where the fixture says it is' ($l.ok -ne $false -and (Near $l.output.x $g.export[0]) -and (Near $l.output.y $g.export[1]) -and (Near $l.output.width $g.export[2]) -and (Near $l.output.height $g.export[3]))

  # ---- windows.ui_at_point ----
  $m = Mid $g.save
  $p = Call 'windows.ui_at_point' @{ x = $m[0]; y = $m[1]; focused = $false }
  Check 'a point on Save is the Save button' ($p.output.element.name -eq 'Save')
  $m = Mid $g.'master-passphrase'
  $p = Call 'windows.ui_at_point' @{ x = $m[0]; y = $m[1]; focused = $false }
  Check 'a point on the password box is only {secret: true}' ($p.output.secret -eq $true -and -not ($p | ConvertTo-Json -Depth 6 -Compress).Contains('Master'))

  # ---- a real click where the host says Save is ----
  $s = (Named $c 'Save')[0]
  $l = Call 'windows.ui_locate' @{ id = $s.id }
  $n = Clicks
  Click ($l.output.x + [int]($l.output.width / 2)) ($l.output.y + [int]($l.output.height / 2))
  Check 'a click where the host located Save arrives in the fixture log' ((Clicks) -eq $n + 1 -and (LastClick) -eq 'click save')

  # ---- the modal dialog: what a stale-plan guard needs to see ----
  $sd = (Named $c 'Show dialog')[0]
  $l = Call 'windows.ui_locate' @{ id = $sd.id }
  Click ($l.output.x + [int]($l.output.width / 2)) ($l.output.y + [int]($l.output.height / 2))
  Start-Sleep -Seconds 1
  $d = Controls
  Check 'with the dialog open the window in front is the dialog, with OK and Cancel and no Save' ($d.output.title -eq 'FRIDAY Fixture dialog' -and @(Named $d 'OK').Count -eq 1 -and @(Named $d 'Cancel').Count -eq 1 -and @(Named $d 'Save').Count -eq 0)
  $cancel = (Named $d 'Cancel')[0]
  $l = Call 'windows.ui_locate' @{ id = $cancel.id }
  Click ($l.output.x + [int]($l.output.width / 2)) ($l.output.y + [int]($l.output.height / 2))
  Start-Sleep -Seconds 1
  Check 'Cancel closes the dialog' ((LastClick) -eq 'click cancel' -and (Controls).output.title -eq 'FRIDAY Fixture')

  # ---- the title change: the window-changed rule ----
  $c = Controls
  $ct = (Named $c 'Change title')[0]
  $l = Call 'windows.ui_locate' @{ id = $ct.id }
  Click ($l.output.x + [int]($l.output.width / 2)) ($l.output.y + [int]($l.output.height / 2))
  Start-Sleep -Seconds 1
  Check 'after Change title the host reports the new title' ((Controls).output.title -eq 'FRIDAY Fixture (renamed)')

} catch {
  Check ('the run went on to the end (it stopped at: ' + $_.Exception.Message + ')') $false
} finally {
  foreach ($proc in @($fx, $hostProc)) { if ($proc -and -not $proc.HasExited) { Stop-Process -Id $proc.Id -Force } }
}
if ($fails -eq 0) { Say "fixture-windows: ok ($gaps known gap(s) in FRIDAY, see GAP lines)" } else { Say "fixture-windows: $fails failure(s)" }
