param(
  [string]$OutputFile = "CHANGELOG.md",
  [string]$Tag = ""
)

$ErrorActionPreference = "Stop"
$cliffUrl = "https://github.com/orhun/git-cliff/releases/download/v2.8.0/git-cliff-2.8.0-x86_64-pc-windows-msvc.zip"
$cliffDir = "$env:TEMP\git-cliff"
$cliffExe = "$cliffDir\git-cliff-2.8.0\git-cliff.exe"

if (-not (Test-Path $cliffExe)) {
  Remove-Item -Force $cliffDir -Recurse -ErrorAction SilentlyContinue
  $zip = "$cliffDir.zip"
  Write-Host "Downloading git-cliff..." -ForegroundColor Cyan
  Remove-Item -Force $zip -ErrorAction SilentlyContinue
  Invoke-WebRequest -Uri $cliffUrl -OutFile $zip -UseBasicParsing
  Expand-Archive $zip -DestinationPath $cliffDir -Force
  Remove-Item $zip -Force
}

if ($Tag) {
  # Release notes for this tag only: range from the previous tag to this one.
  $prev = ""
  try {
    $prev = (& git describe --tags --abbrev=0 "$Tag^" 2>$null | Out-String).Trim()
  } catch {
    $prev = ""
  }
  if ($prev) {
    Write-Host "Changelog range: $prev..$Tag" -ForegroundColor Cyan
    $cliffArgs = @("$prev..$Tag", "--tag", "$Tag", "--output", "$OutputFile")
  } else {
    $cliffArgs = @("--tag", "$Tag", "--output", "$OutputFile")
  }
} else {
  # --unreleased shows commits since the latest tag (for local dev preview)
  $cliffArgs = @("--unreleased", "--output", "$OutputFile")
}

# git-cliff prints progress/version notices to stderr; do not let Windows
# PowerShell turn those into a terminating error.
$prevEap = $ErrorActionPreference
$ErrorActionPreference = "Continue"
& $cliffExe @cliffArgs
$code = $LASTEXITCODE
$ErrorActionPreference = $prevEap
if ($code -ne 0) {
  throw "git-cliff failed with exit code $code"
}

Write-Host "Changelog written to $OutputFile" -ForegroundColor Green
