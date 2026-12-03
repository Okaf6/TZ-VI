# Release build of TZ-VI.exe, then a copy in BUILDS\.
$ErrorActionPreference = "Stop"
Set-Location (Split-Path $PSScriptRoot -Parent)
cargo build -p tzvi --release --locked
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
& (Join-Path $PSScriptRoot "to-builds.ps1")
exit $LASTEXITCODE
