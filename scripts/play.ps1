# Starts the title with the settings this fork is played with (README.md, "How to run it").
# It runs as the Series S, at 1280x720.
#   scripts\play.ps1 -Exe <path of your own copy's executable>
# -Safe         without the newer, faster ways (the first thing to try when something is wrong)
# -RayTracing   the title's own ray-traced indirect light: lit interiors, about a third slower
# -Build        target\diag (the default, the build all measurements are of) or target\release
# -More         other settings: -More @{TZVI_PANEL='1'}
# Device-removed data keeps page faults only (TZVI_D3D12_DRED=faults): the runtime's breadcrumbs
# after every command (=light) cost an RTX 2080 Ti about 37 ms of card time a frame. For a device
# loss: -More @{TZVI_D3D12_DRED='light'}
# Run it from a normal window, not as administrator: the driver then keeps its shader cache elsewhere.
# These are the settings docs\findings.md was measured with. scripts\play-nvidia.ps1 and TZ-VI.exe play set
# more since (the heaps' records at the submit, write-combined copies left on the card, the texture pool's): to
# compare with those, pass them with -More.
param(
    [Parameter(Mandatory)][string]$Exe,
    [switch]$Safe,
    [switch]$RayTracing,
    [ValidateSet('diag', 'release')][string]$Build = 'diag',
    [hashtable]$More = @{}
)
$settings = @{
    TZVI_TEXTURE_NO_WAIT = '1'; TZVI_RELAY = '2'; TZVI_WIDE_BACK = '1'; TZVI_CARD_REHASH_RUNS = '1'
    TZVI_JOIN_COPIES = '1'; TZVI_INDIRECT_WINDOW = '1'; TZVI_RELAY_COPY = '1'; TZVI_CARD_STEPS = '2'
    TZVI_INDIRECT_BATCH = '2'; TZVI_MAP_THREADS = '1'; TZVI_TITLE_PRIORITIES = '0'; TZVI_CARD_AWAKE = '0'
    TZVI_SHOW_AFTER = '1'; TZVI_AMBIENT = '0.8'; TZVI_D3D12_DRED = 'faults'; TZVI_SKIP_PIPELINES = 'none'
    TZVI_DISPLAY_MODE = '1280x720'
}
if ($Safe) {
    $settings.TZVI_UNDER_WIDE = '0'; $settings.TZVI_LAND_ECHO = '0'
} else {
    $settings.TZVI_THIN = '1'; $settings.TZVI_JOIN_PARTS = '8'; $settings.TZVI_UPLOAD_AHEAD = '1'
}
if ($RayTracing) { $settings.TZVI_BVH_BUILDER = '1' }
foreach ($k in $More.Keys) { $settings[$k] = $More[$k] }

$tzvi = Join-Path $PSScriptRoot "..\target\$Build\TZ-VI.exe"
if (-not (Test-Path $tzvi)) { Write-Host "No $tzvi. Build it first (README.md)."; exit 1 }
if (-not (Test-Path $Exe)) { Write-Host "No $Exe."; exit 1 }
# (Other settings left over in this window go; where your files are, and which card, stay: the launcher's KEPT,
# apps\tzvi\src\play.rs. Without TZVI_HOME here the files went to %LOCALAPPDATA%, #751.)
$paths = 'TZVI_MENU_PAD', 'TZVI_HOME', 'TZVI_ADAPTER', 'TZVI_CONFIG', 'TZVI_GAME_DIR', 'TZVI_CACHE_DIR', 'TZVI_DATA_DIR', 'TZVI_STREAMLINE_DIR', 'TZVI_FIDELITYFX_DIR', 'TZVI_LOG'
Get-ChildItem Env:TZVI_* | Where-Object { $_.Name -notin $paths } | ForEach-Object { Remove-Item "Env:$($_.Name)" }
foreach ($k in $settings.Keys) { Set-Item "Env:$k" $settings[$k] }
$Exe = (Resolve-Path $Exe).Path
Push-Location (Join-Path $PSScriptRoot '..')   # tzvi.toml is looked for here
try { & $tzvi run $Exe --console series-s --execute } finally { Pop-Location }
exit $LASTEXITCODE
