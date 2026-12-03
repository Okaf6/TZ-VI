@echo off
setlocal EnableExtensions DisableDelayedExpansion
if not "%~1"=="" if /i not "%~1"=="pareto-residency" (
  echo Usage: Play-TZ-VI.cmd pareto-residency 1>&2
  exit /b 2
)
if not defined TZVI_GAME_DIR set "TZVI_GAME_DIR=%~dp0..\NVIDIA.Xbox.v1.0.2.1"
if not exist "%TZVI_GAME_DIR%\game_scarlett_master.exe" (
  echo Set TZVI_GAME_DIR to your own dump folder containing game_scarlett_master.exe. 1>&2
  exit /b 2
)
set "runner=%~dp0tzvi-3d-rtx-pareto-residency.exe"
if not exist "%runner%" set "runner=%~dp0target\release\TZ-VI.exe"
if not exist "%runner%" (
  echo Extract the Windows release or run cargo build --release --locked -p tzvi. 1>&2
  exit /b 2
)
if not defined TZVI_AMBIENT_AIR set "TZVI_AMBIENT_AIR=1.5"
if not defined TZVI_CACHE_DIR if defined TZVI_HOME set "TZVI_CACHE_DIR=%TZVI_HOME%\cache-pareto"
if not defined TZVI_CACHE_DIR set "TZVI_CACHE_DIR=%LOCALAPPDATA%\tzvi\cache-pareto"
if not defined TZVI_TEXTURE_NO_WAIT set "TZVI_TEXTURE_NO_WAIT=1"
if not defined TZVI_RELAY set "TZVI_RELAY=2"
if not defined TZVI_WIDE_BACK set "TZVI_WIDE_BACK=1"
if not defined TZVI_CARD_REHASH_RUNS set "TZVI_CARD_REHASH_RUNS=1"
if not defined TZVI_JOIN_COPIES set "TZVI_JOIN_COPIES=1"
if not defined TZVI_INDIRECT_WINDOW set "TZVI_INDIRECT_WINDOW=1"
if not defined TZVI_RELAY_COPY set "TZVI_RELAY_COPY=1"
if not defined TZVI_CARD_STEPS set "TZVI_CARD_STEPS=2"
if not defined TZVI_INDIRECT_BATCH set "TZVI_INDIRECT_BATCH=2"
if not defined TZVI_MAP_THREADS set "TZVI_MAP_THREADS=1"
if not defined TZVI_CARD_AWAKE set "TZVI_CARD_AWAKE=0"
if not defined TZVI_SHOW_AFTER set "TZVI_SHOW_AFTER=1"
if not defined TZVI_AMBIENT set "TZVI_AMBIENT=0.8"
if not defined TZVI_THIN set "TZVI_THIN=1"
if not defined TZVI_JOIN_PARTS set "TZVI_JOIN_PARTS=8"
if not defined TZVI_UPLOAD_AHEAD set "TZVI_UPLOAD_AHEAD=1"
if not defined TZVI_LEVELS_ON_DEMAND set "TZVI_LEVELS_ON_DEMAND=1"
if not defined TZVI_CARD_BUFFERS_MIN_KB set "TZVI_CARD_BUFFERS_MIN_KB=64"
if not defined TZVI_LOG if not defined RUST_LOG set "TZVI_LOG=warn"
"%runner%" run "%TZVI_GAME_DIR%\game_scarlett_master.exe" --console series-s --execute
exit /b %errorlevel%
