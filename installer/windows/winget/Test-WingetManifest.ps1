<#
.SYNOPSIS
  `winget validate` for a generated manifest folder, with one allowance.

.DESCRIPTION
  The winget on a CI runner can be older than the manifest schema Microsoft's own
  validation accepts (we write the schema winget-pkgs asks for), and then it answers
  "The schema header URL does not match the expected pattern" and a non-zero exit even
  though the manifest is fine. That warning alone is allowed; any other error or warning,
  or a failure with no recognisable message, still fails.
#>
[CmdletBinding()]
param([Parameter(Mandatory)] [string]$Dir)
$ErrorActionPreference = 'Stop'
$out = winget validate --manifest $Dir 2>&1 | Out-String
$code = $LASTEXITCODE
Write-Host $out
if ($code -eq 0) { return }
$lines = @($out -split "`r?`n" | Where-Object { $_ -match '^Manifest (Error|Warning)' })
$other = @($lines | Where-Object { $_ -notmatch 'schema header URL does not match' })
if ($lines.Count -eq 0 -or $other.Count -gt 0 -or $out -match 'Manifest validation failed') {
    throw "winget validate failed ($code)"
}
Write-Host "winget validate: only the schema header warning (this runner's winget is older than the schema); accepted"
# winget's own non-zero exit code would otherwise become the exit code of the CI step
$global:LASTEXITCODE = 0
