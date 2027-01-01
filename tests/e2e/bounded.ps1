# Runs one bash end-to-end script on Windows CI with a time limit that really ends it:
#   pwsh tests/e2e/bounded.ps1 <seconds> <script.sh> [args...]
# Why: four times in three days the Windows job froze in a bash step (ask.sh, core-eval.sh) until the
# job's 45 minutes were over; the step's own timeout did not fire and no log was kept. The likely cause
# (not proven, there was no log): a background process of the script outlives it and holds the runner's
# output pipe, and the runner waits for that pipe. So the script is started without any handle of
# this process (UseShellExecute), writes to a file, and is ended here with everything it started.
# Paths may be given with backslashes (bash gets slashes). Exit code: the script's own; 124 when the
# time was up (then what still ran is listed); 127 when the script cannot be read.
param([Parameter(Mandatory)][int]$Seconds, [Parameter(Mandatory)][string]$Script, [Parameter(ValueFromRemainingArguments)][string[]]$Rest)
$ErrorActionPreference = 'Stop'
$bash = Join-Path $env:ProgramFiles 'Git\bin\bash.exe'
$log = (Join-Path ([IO.Path]::GetTempPath()) "friday-bounded-$PID.log") -replace '\\', '/'
$psi = [Diagnostics.ProcessStartInfo]::new($bash)
$psi.UseShellExecute = $true
$psi.WindowStyle = 'Hidden'
$psi.WorkingDirectory = (Get-Location).Path
foreach ($a in @('-c', 'log=$1; shift; exec >"$log" 2>&1 </dev/null; [ -r "$1" ] || { echo "bounded: cannot read $1 from $PWD with $BASH ($(uname -sr)); bash on PATH: $(command -v bash)"; ls -la "$(dirname "$1")" | head -20; exit 127; }; exec "$BASH" "$@"', 'bounded', $log, ($Script -replace '\\', '/')) + @($Rest | Where-Object { $_ } | ForEach-Object { $_ -replace '\\', '/' })) { $psi.ArgumentList.Add($a) }
$p = [Diagnostics.Process]::Start($psi)
$ended = $p.WaitForExit($Seconds * 1000)
$rc = if ($ended) { $p.ExitCode } else { 124 }
if (-not $ended) {
    Write-Host "bounded: $Script was still running after $Seconds s; what it started:"
    $all = Get-CimInstance Win32_Process | Select-Object ProcessId, ParentProcessId, Name, CreationDate
    $ids = [Collections.Generic.HashSet[uint32]]::new(); [void]$ids.Add([uint32]$p.Id)
    do { $n = $ids.Count; foreach ($q in $all) { if ($ids.Contains($q.ParentProcessId)) { [void]$ids.Add($q.ProcessId) } } } while ($ids.Count -gt $n)
    foreach ($q in $all) { if ($ids.Contains($q.ProcessId)) { Write-Host "  $($q.ProcessId) (parent $($q.ParentProcessId)) $($q.Name) since $($q.CreationDate)" } }
    taskkill /F /T /PID $p.Id 2>&1 | Out-Null
}
# Said before the log is read: once a step failed with 1 after its script had passed, and nothing told why.
Write-Host "bounded: $Script ended with $rc"
# Read with sharing: a process that outlived the script may still have the file open.
# A log that cannot be read is said, and the script's own exit code still counts.
try {
    $fs = [IO.FileStream]::new($log, 'Open', 'Read', 'ReadWrite, Delete')
    try { [IO.StreamReader]::new($fs).ReadToEnd() | Write-Host } finally { $fs.Dispose() }
} catch { Write-Host "bounded: cannot show $log`: $_" }
exit $rc
