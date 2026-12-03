# Claude Code

Read and follow [AGENTS.md](AGENTS.md) before doing anything in this repository.

NOTE FROM THE OWNER to agents. DO NOT DO THE TESTINGS THAT TAKES SO LONG
"cargo test --workspace --locked --offline --no-fail-fast -- --test-threads=8 2>&1"
unless its absolutily needed. it drains tokens and use unneded time.
Test one crate with `-p <crate>` instead.

# TZ-VI

TZ-VI runs the Xbox Series build of one game on a Windows PC with an NVIDIA card.
The game's own code runs natively; the console's system calls and its graphics are
emulated. The code is **Darner** (TrustNo1's fork of VIctory-NVIDIA), renamed
`darner` / `Darner` / `DARNER_` to `tzvi` / `TZ-VI` / `TZVI_`, with our own work on
top. The branch on GitHub is `TZ-VI` of `Okaf6/TZ-VIctory-NVIDIA`.

## The goal: 30+ fps at all times

The console runs the game at 30 fps. **The goal is 30 fps or more at all times**,
including the busiest street, on a mid-range card, and **without the picture looking
worse** than the console's. Rules that come with the goal:

- The picture must look normal. Ray tracing stays off on 8 GB cards.
- A speed-up must work the same on every card and every setting. No tricks for one PC.
- Every claim of "faster" needs a measurement: same spot in the city, same settings,
  before and after, from the log (`fps`, `ms`, `draws`) or the F3 panel.

Where it stands (test PC: RTX 2080 SUPER 8 GB, 32 GB RAM, Series S picture, 960x540
upscaled to 1920x1080 with DLSS performance, textures low, ray tracing off):
**about 16–25 fps in the city**, 40–62 ms a frame, with 4,000–9,000 draws.

## What we have found

### 1. The card is the limit, not the CPU

- The GPU is 95–100% busy for the whole frame. GPU time equals the frame time
  (41–62 ms). The CPU sits at 57–61%.
- The submit thread prepares a frame in 34–43 ms; 15–21 ms of that is copying
  63–99 MB of the game's buffers up to the card. It then waits 7–16 ms on the GPU.
- The copy-back thread waits 45–48 ms on the card with nothing to bring back.
- So: fewer bytes copied per frame and less work per draw on the card are what will
  raise fps. Faster CPU code alone will not.

### 2. Video memory is full

The Xbox has one 16 GB memory shared by CPU and GPU. A PC has RAM and VRAM apart.
The game assumes everything is in one place, so TZ-VI keeps **copies of the game's
buffers on the card**.

- VRAM in play: 6.0–6.6 GB of the card's 6.1–6.8 GB budget. Free RAM about 1.5 GB.
  The process uses about 24 GB private memory.
- The **ledger line** (`budget.rs`) splits the card's memory. One street run: the card
  7,483 MB of 7,073 MB budget; texture blocks 2,688; windows 1,710; copies of title
  buffers 446; render targets 1,363; host copies of title memory 5,986.
- About **2.6 GB of the 6.6 GB** are copies of the game's buffers. Textures wait for
  what is left (11,222 textures waiting, 44,589 passed over as unmapped).
- The **named-copies line**: nearly every buffer copy is named by a draw every frame
  (3.5–4.9 GB named per frame, only 18–24 MB never named). About 950 MB was alive and
  not named in that frame. So throwing out "cold" buffers saves little; the gain must
  come from copying **only the parts of a buffer a draw reads** (the views' ranges),
  not whole buffers.
- The `cold copies` demote (`demote_cold_card_buffers`) exists and is not called.

### 3. How the game uses memory (the census)

`tzvi-mem` counts every XMem call by type, flags and protection. In the street, 13 s
after start: about 16.7 GB of plain virtual memory (`protect 0x4`), one 16 GB GPU
reservation (`0x801`), 1.6 GB GPU (`0x22004`), 1.3 GB write-combined GPU, 220 MB +
482 MB + 3,977 MB physical pages, and 44,154 map calls (6.9 GB). Later in the scene:
195,747 map calls (16.4 GB) and 1,557 scatter calls (17.6 GB). These are sums of calls,
not distinct pages. A type number is not a placement group (type 0x1 is
write-combined, 0xA GPU uncached, 0x9 physical uncached), so placement must use the
protection and flags, not the type.

The probe proved the idea of shared memory works: one 16 MiB `SEC_COMMIT` section,
opened on the card with `OpenExistingHeapFromFileMapping`, written by the CPU and
copied by the card, matched 1,048,576 of 1,048,576 bytes. **Placement (putting the
game's memory straight into card-visible sections) has not started.**

### 4. Shader compiles cause hitches

New mesh shaders were waited on for up to 200 ms each, giving frames of 150–246 ms.
`TZVI_PIPELINE_WAIT_ALL` made every draw wait, so it is off unless set to `1`. A
pipeline a draw asked for is now built at normal priority. The first start of a new
build prepares all known shaders (the launcher shows this as "Preparing shaders").

### 5. Darner is the base

Darner was tested on this PC: faster, and the picture looked a lot better. So the tree
is Darner with our additions:

- `crates/tzvi-formats-rewrite`: our rewrite of the texture/BCPack/XMA formats crate.
  It matches the reference on every layout and all 1,076 BCPack goldens, but was not
  faster, so the host still calls Darner's `crates/tzvi-formats`.
- `crates/tzvi-mem`: the census and the shared-section probe.
- The ledger and named-copies lines, the trainer (INS menu), and the scope.
- F1 and F3 menus stay Darner's.

**Updating from Darner**: clone the new Darner commit, rename, and three-way merge each
file with `git merge-file` (base = the old Darner commit renamed, ours = TZ-VI, theirs
= the new Darner commit renamed). The last update was `997b7e17` → `de8d4200`
(115 commits: 75 files merged, 10 added, 5 conflicts fixed by hand). **The next update
starts from `de8d4200`.**

### 6. Reflection squares and smeared shadows (not fixed)

Car paint, trucks and puddles show blocky multicoloured or dark squares, and shadows
smear. What was tried, with no change:

- `TZVI_AMBIENT_SPECULAR` cleared (Darner keeps it off; its stand-in reflections took
  wrong colours).
- `TZVI_RAYMISS_KEEP=1`. With ray tracing off, `draw.rs` (`sky_miss_left_out`) skips
  the ray-miss pass for solid surfaces, so reflections keep what the screen-space pass
  found, and per its note water keeps older frames' bytes. Running the pass always did
  not remove the squares.

Next suspects: the shadow trace passes, the reflection resolve / denoiser tiles, and
DLSS at a 540p input. Test one at a time, in the same spot, with screenshots.

### 7. The hidden Graphics tab

The game ships a Graphics section (about 76 rows: decal quality, grass draw distance,
LOD distance, texture streaming quality, hair memory budget...) that is hidden on the
console. Others have shown it by calling the game's own section-registration code once
more after Video. Browsing worked; confirming a change could crash. The text is not
stored as plain strings (a full scan of the running game found none of the menu's
words), so the way in is the registration code. Plan and details:
[docs/research/graphics-menu.md](docs/research/graphics-menu.md). Nothing is built yet.
If it works, the game's own memory and distance settings are the cleanest way to free
VRAM and card time.

## The plan to reach 30+ fps

1. **Copy less.** Copy only the byte ranges draws read (the named-views line already
   measures them), not whole buffers. Target: the 15–21 ms of copying per frame and a
   big part of the 2.6 GB of buffer copies in VRAM.
2. **Placement.** Put the game's GPU memory in shared sections the card reads directly
   (the probe works), so those buffers need no copy at all.
3. **Free VRAM for textures** once copies shrink, so textures stop waiting.
4. **Fix the reflection and shadow artifacts**, without making anything look worse.
5. **The Graphics tab**, read-only first, then lower the rows that only scale work.
6. Measure every step in the same street spot.

## The launcher

`launcher/` is **TZ-VI Launcher**, a Tauri 2 app with its own Cargo workspace (its
crates never touch the main `Cargo.lock`, which is part of the shader-cache key).

- `launcher/ui/index.html`, `launcher/ui/styles.css`: the dark window. Pages: Play
  (game and save folder tiles, Play/Stop, live fps / ms / draws cards with sparklines),
  Console (the log, coloured by level, with a filter box) and Settings (Series X/S,
  resolution, DLSS mode and preset, textures, frame generation, fps cap, full screen,
  ray tracing, VRAM budget).
- `launcher/src/main.ts`: the page logic. It calls the Rust side with `invoke`
  (`launcher_status`, `play`, `stop`, `pace`, `log_tail`, `menu_values`, `set_menu`,
  `choose_game`, `choose_save`, `play_now`, `quit_preload`, `open_logs`,
  `open_settings`) and listens for `preload`, `preload-closed` and `stopped`.
- `launcher/src-tauri`: the Rust side. `TZ-VI.exe` is baked in at build time with
  `include_bytes!(env!("TZVI_EMBEDDED"))`, taken from `BUILDS\TZ-VI.exe`. At first start
  it is written to `%LOCALAPPDATA%\tzvi\bin\<sha256>\TZ-VI.exe`; a `TZ-VI.exe` beside
  the launcher wins if there is one. The save folder is passed as `TZVI_DATA_DIR`.
  Settings are the F1 file `%LOCALAPPDATA%\tzvi\tzvi-settings.txt` (unknown `TZVI_`
  lines are kept when either side saves).
- Shader preparing: the launcher starts the exe with `TZVI_PROGRESS=1`; the exe prints
  one JSON line per change, and `play` / `quit` on its stdin are Play now and Quit.
- Live numbers come from the game's log (`pace`).

Build: `scripts\build-tzvi.ps1` (builds the exe into `BUILDS\`), then in `launcher`
`npm install` and `npm run tauri`. If the shell has `CI=1`, set `CI=true` first, or
the tauri CLI stops on `--ci`. `scripts\to-builds.ps1` copies the newest exe, launcher
and installer into `BUILDS\`.

## Working rules

- No commits or pushes unless the owner says so. Pushes go to the `TZ-VI` branch.
- Nothing from the game (bytes, dumps, logs, screenshots, shaders) is ever committed.
  `cargo xtask policy` checks this.
- No `cargo fmt` over the tree.
- Never overwrite `victory.exe` or `TZ-victory.exe` in the game folder.
- Before replacing an installed exe, keep the old one as `TZ-VI.exe.before-<what>` and
  write down its sha256.
- Edit `tzvi-settings.txt` only while the game is closed.
- No personal paths or names in committed files: write `%LOCALAPPDATA%` and
  `<game folder>`.
- Settings, logs and caches: `%LOCALAPPDATA%\tzvi` (`tzvi-settings.txt`,
  `logs\tzvi-play-*.log`). Saves: `%LOCALAPPDATA%\TZ-VI\data\<title id>`.

## History

- **2026-12-02, step 1**: workspace with the VIctory code kept as the test oracle
  (`reference/vi-ref-*`), xtask and the differential harness `diff/formats`. The
  GPU detile test runs on the card with the x64 `dxcompiler.dll`
  (`scripts/get-dxcompiler.ps1`); a missing compiler or card is a failed test.
- **2026-12-02, step 2**: our formats rewrite matched the reference on every layout and
  all 1,076 BCPack goldens, on AVX2 and scalar. Speed on one pinned core, median of 20:
  no clear winner (e.g. 2048x2048 detile 17,500 vs 17,406 MB/s; BCPack 59.2 vs 58.9
  MB/s). The reference stays in use.
- **2026-12-02, the host**: the emulator was brought in and renamed; the census,
  ledger, shader-wait change and the measurements above.
- **2026-12-03, cold and named copies**: the demote (not called) and the named-copies
  line.
- **2026-12-03, Darner is the base**: the tree became Darner renamed, with our crates on
  top. Then updated `997b7e17` → `de8d4200`.
- **2026-12-03, morning**: the trainer hook re-added in `apps/tzvi/src/run.rs` (it was
  lost in the Darner switch, so the INS menu said "Not hooked"). The launcher redesigned.
  Graphics-tab research written. `TZVI_AMBIENT_SPECULAR` cleared and
  `TZVI_RAYMISS_KEEP=1` tried; the artifacts stayed.
- Builds: `BUILDS\TZ-VI.exe` sha256
  `5c27f8072e0255ace683e44533200adf5d3205fb285419767ce7f1a1bb1963c8`. First public
  release on the `TZ-VI` branch.
