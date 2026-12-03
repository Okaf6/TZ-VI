# TZ-VI Launcher

A small window that starts TZ-VI. It is its own Cargo workspace, so its crates
never enter the main `Cargo.lock` (that file is part of the shader-cache key).

The launcher embeds `TZ-VI.exe` when it is built. The executable is not stored
in the repository. At the first start it is written to
`%LOCALAPPDATA%\tzvi\bin\<sha256>\TZ-VI.exe` if that file is not already there,
and it is run from there. Direct3D 12, DLSS and FSR are fetched by `TZ-VI.exe`
itself, the same way a start from the command line fetches them.

The game folder is only checked for `game_scarlett_master.exe`. Nothing in that
folder is copied or opened. The save folder is passed as `TZVI_DATA_DIR`, which
is the setting `TZ-VI.exe` already uses. The F1 menu file stays
`%LOCALAPPDATA%\tzvi\tzvi-settings.txt`.

While shaders are prepared, `TZ-VI.exe` is started with `TZVI_PROGRESS=1`. It
prints one JSON line per change and does not open its own prepare window. The
launcher draws the same steps. `play` or `quit` on the process's stdin is Play
now and Quit. Without `TZVI_PROGRESS`, TZ-VI keeps its own window.

## Build

From the repository root:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts\build-tzvi.ps1
```

That builds `TZ-VI.exe` and copies it to `BUILDS\TZ-VI.exe`.

Then, in `launcher`:

```powershell
npm install
npm run tauri
```

`npm run tauri` builds the launcher and copies it to `BUILDS\`. Both programs
are always left in `BUILDS\` at the repository root:

```
BUILDS\TZ-VI.exe
BUILDS\TZ-VI Launcher.exe
```

If Cargo is using another target directory, `scripts\to-builds.ps1` still
finds the newest of those two names and copies them there. Point
`TZVI_EMBED_EXE` at a `TZ-VI.exe` when it is not in `target\release` or
`BUILDS`. If `tauri build` stops on `invalid value '1' for '--ci'`, set
`$env:CI = "false"` and run `npm run tauri` again.

Run `TZ-VI Launcher.exe`. The window's footer is the launcher version and the
sha256 of the embedded build.
