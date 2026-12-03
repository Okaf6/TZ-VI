# Copies finished release programs into BUILDS\ at the repository root.
# Cargo's own files stay in its target directory.
$ErrorActionPreference = "Stop"
$root = Split-Path $PSScriptRoot -Parent
$dest = Join-Path $root "BUILDS"
New-Item -ItemType Directory -Force -Path $dest | Out-Null

$places = @()
if ($env:CARGO_TARGET_DIR) { $places += (Join-Path $env:CARGO_TARGET_DIR "release") }
$places += (Join-Path $root "target\release")
$places += (Join-Path $root "BUILDS\release")
$places += (Join-Path $root "launcher\src-tauri\target\release")
$places += (Join-Path $root "launcher\target\release")

$names = @("TZ-VI.exe", "TZ-VI Launcher.exe")
foreach ($name in $names) {
    $found = $null
    foreach ($dir in $places) {
        $candidate = Join-Path $dir $name
        if (Test-Path -LiteralPath $candidate) {
            if (-not $found -or (Get-Item -LiteralPath $candidate).LastWriteTime -gt (Get-Item -LiteralPath $found).LastWriteTime) {
                $found = $candidate
            }
        }
    }
    if ($found) {
        $to = Join-Path $dest $name
        if ((Resolve-Path -LiteralPath $found).Path -ne (Join-Path $dest $name)) {
            Copy-Item -LiteralPath $found -Destination $to -Force
        }
        Write-Output $to
    }
}

$setup = Get-ChildItem -Path ($places | Where-Object { Test-Path -LiteralPath $_ }) -Filter "TZ-VI Launcher_*_x64-setup.exe" -Recurse -ErrorAction SilentlyContinue |
    Sort-Object LastWriteTime -Descending |
    Select-Object -First 1
if ($setup) {
    $to = Join-Path $dest $setup.Name
    Copy-Item -LiteralPath $setup.FullName -Destination $to -Force
    Write-Output $to
}
