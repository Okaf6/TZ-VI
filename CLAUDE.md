@AGENTS.md

# Required settings (2026-12-02)

Every start, and anyone helping on this fork, uses these settings. They are the F1 file
`%LOCALAPPDATA%\victory\victory-settings.txt`. An empty value unsets that switch, so the empty
lines below have to be there too. Copy them in before a run. Do not change them to chase a
frame rate or a picture bug unless the note you are working on says that one line is the one
to change. `VICTORY_ADAPTER` is this machine's card: on another card, set that one line to
that card and leave the rest.

```
VICTORY_MOUSE_CAPTURE=1
VICTORY_IME_ENGLISH=1
VICTORY_PROBE_NEUTRAL=0.3
VICTORY_ADAPTER=NVIDIA GeForce RTX 2080 SUPER
VICTORY_MNK=
VICTORY_CONTROLS=
VICTORY_MOVIE_GATE=1
VICTORY_VEHICLE_AUTO_CENTER=
VICTORY_DLSS_PRESET=default
VICTORY_SHADOW_LIFT=0
VICTORY_CARD_STEPS=2
VICTORY_MENU_FG_TYPE=fsr
VICTORY_FORCE_MFG_RTX40=
VICTORY_ASYNC_SUBMIT=1
VICTORY_MFG_UNLOCKER=
VICTORY_PANEL=1
VICTORY_FPS_LINE=1
VICTORY_MENU_FPS=1000
VICTORY_FULLSCREEN=
VICTORY_ADVISOR=0
VICTORY_GROUP_WAITS=all
VICTORY_MENU_SETTINGS_VERSION=1
VICTORY_VRAM_BUDGET_MB=
VICTORY_MENU_FRAMEGEN=0
VICTORY_LOD_SCALE=0
VICTORY_SMALL_CULL=0
VICTORY_VEHICLE_LOD_BIAS=0
VICTORY_PAINTED_EVERY=
VICTORY_MENU_RES=1080to1440
VICTORY_TITLE_USED=own
VICTORY_MENU_CONSOLE=series-s
VICTORY_TEXTURE_QUALITY=low
VICTORY_AMBIENT=0.8
VICTORY_AMBIENT_SPECULAR=1
VICTORY_AMBIENT_AIR=1
VICTORY_PRESET=
VICTORY_MENU_DLSS=quality
VICTORY_MENU_S_RES=720
VICTORY_HW_RT=
VICTORY_BVH_BUILDER=
```

**Ray tracing is broken and is not a priority.** `VICTORY_HW_RT` and `VICTORY_BVH_BUILDER` stay
empty. Do not turn either on to hide a bad shadow or a bad reflection. Hardware ray tracing
removed the device on this card (run 085522). The game's own ray tracing is off on purpose.
The picture work below is the look with ray tracing off.

**Still to fix, in this order, after the settings above:**

1. Some surfaces are far too bright (the round window in the hall is a solid white disc) and
   some rooms go almost black. Light also flickers.
2. Shadows and reflections are still wrong with ray tracing off. The gold sculpture is still a
   black lace, and door sills and some walls still speckle. The reflection stand-in and leaving
   out the ray-traced shadow traces did not finish this.
3. More frames. The bright hall was 22 fps, the card 45 ms and full. A dark room held 30 fps.
   The street is still short of a steady 30.

# Performance work on 8 GB cards (2026-11-30 to 2026-12-01)

`AGENTS.md` (above) is the guide to the repository. This file records the performance work done on top of it:
what was measured, what was changed and why, what was tried and taken back, and what comes next. Read it
before changing memory placement, barriers, the texture queue or the translator's loops.

## The test machine

RTX 2080 SUPER 8 GB (PCIe 3.0, a VRAM budget of 6.8 to 7.2 GB as Windows reports it), Ryzen 7 7800X3D,
32 GB of RAM (DDR5 at 5600 MT/s), Windows 11 Insider. Series S profile, scene
1280x720 (DLSS Quality) to a 1920x1080 window, frame generation off. The goal: a steady 30 fps.

**Worry about 4K only after Series S is a steady 30 fps.** The settings until then: Series S, 1280x720
rendered to 1920x1080, DLSS Quality, frame generation off, TEXTURE QUALITY HALF. One frame there
(2026-12-02): 21 fps, the card 48.6 ms and 100 % busy, VRAM 5.9 of 6.7 GB, free RAM 3.5 GB, RAM + page
file left 12.3 GB, waits 13.7 ms. 30 fps needs the card under 33 ms. Code stays the same on every console
and resolution. The Series X 2560x1440 to 3840x2160 run stays the later goal (9 to 11 fps, the card 91 to
108 ms, VRAM 7.3 of 7.0).

**Baseline at the standard (release run 233843, 2026-12-02, TEXTURE QUALITY HALF):** 11 fps in the street
and at the water, the card 82 to 92 ms a frame and 95 to 100 % busy, the CPU waiting for it 47 to 63 ms a
frame. **VRAM over its budget: 7.2 to 7.5 GB of 6.9 to 7.1** (Windows pages the card's memory), and RAM +
page file left **1.2 GB** (the PC 0.5 to 1.1 GB free, the game 24.9 GB). The picture looks white and wrong.
The card: 7,500 MB in use = texture copies 1,787 + copies of title buffers 1,176 + free in texture blocks
442 + windows 6 (of 2,670 allowed: no room at all) + about 4,100 of the title's targets, DLSS's buffers and
the rest at 4K (about 2,200 at Series S 640x360). Why white: the texture queue is over its line ("no room,
new textures wait"), and textures are not made in the PC's memory either while less than 3 GiB of commit
is left (`resource.rs` `pc_room_with`), so new textures wait, shown neutral. Why nothing leaves the card:
slot eviction is on (`VICTORY_SLOT_EVICT=1`) but of 21,191 idle-looking textures 21,182 are "not to be
taken" (a slot shaders pick by index shows them), though the sampled marks found 18,524 of them (1,142 MB)
not sampled within their idle time; letting those go (`VICTORY_SAMPLED_EVICT`) is off in `victory play`
since 2026-11-28 ("textures it let go flickered on foliage in play").

First work at the standard, in order: (1) commit room: a larger page file on the test machine (a setting
of the PC, not of the code), so textures can be made in the PC's memory and the title does not run out of
commit; (2) the card under its budget: TEXTURE QUALITY LOW (about 0.8 to 0.9 GB less), then the copies of
title buffers (1,176 MB) and the free part of the texture blocks (442 MB) given back when the card is past
its budget; (3) then the windows (the card's time over the bus), as at Series S.

**Done at the standard (2026-12-02, built, not measured yet; graphics settings unchanged, HALF):**
- `resource.rs` `make_small` / `free_part_takes`: past the card's line (`small_room` false), a small copy is
  still made while the copies a texture pass promised (`SMALL_FROM_FREE`, reset by `small_pass_begins` in
  `draw.rs`) fit in the free part of the texture blocks, 64 MiB kept, and the widest free range holds one.
  It needs no new block. Before, with the PC copies refused for commit, new textures waited and showed
  white. Check in the run: `SMALL_WHY[8]` ("card past 97 %") should fall, and the white surfaces turn
  blurred, then sharp as room comes.
- `shadow.rs` `default_card_limits_mb_with`: copies of title buffers on the card get 9 % of the budget
  instead of 18 % on budgets of 8 GiB or less when the launcher started Series X at 3840x2160
  (`four_k_output`: `VICTORY_MENU_CONSOLE=series-x`, `VICTORY_MENU_RES=4k`): 643 MB against 1,286 on a
  7,147 MB budget (run 233843 had 1,176 MB on the card). **Taken back** after run 235455: the card went
  from 7,557 to 7,256 MB in use, but the PC memory the card reads from rose from 6,199 to 6,751 MB and the
  card's time went from 111 to 188-241 ms a frame (F3: 4 to 6 fps). Copies read over the bus cost far more
  than the paging they spared. The first change (small copies from the free part) worked: no white
  surfaces in that run. And a rule from the user: speed-ups must work the same on every setting, never
  switched on for Series X 4K only.
- Run 235455 also showed where the card's room goes: texture copies 2,199 MB, nearly all held by slots
  shaders pick by index (never let go: `VICTORY_SAMPLED_EVICT=0` in `victory play`), while 717 windows
  (4,380 MB) that draws read every frame stayed in the PC's memory, 190 turned away for room; the flush for
  the windows found 5 MB to let go. **Changed:** `sampled.rs` `evict_mode`: `VICTORY_SAMPLED_EVICT` is `0`
  never, `1` as before (3 s unmarked past the budget: foliage flickered), and by default / `long` only
  while the card is past its budget and only textures no shader marked for `LONG_IDLE_MS` (`resource.rs`
  `frame_ms_ago`, `SlotJob::indexed_cutoff`, `descriptor.rs` `evictable_slots` / `slots_still_evictable`).
  For every card and setting; under the budget nothing changes. Run 001447 measured 30 s (see Continue
  here first): copies fell from 2,193 to 849 MB but stayed inside the blocks, and the shore plants went
  white. `LONG_IDLE_MS` is 120 s in the build now installed (sha256 80ad689b).

## Where it stands

| | at the start | 2026-12-01 morning | 2026-12-01 evening |
|---|---|---|---|
| fps in a busy street | 3 to 12 | 16 to 21 | 16 to 19 (25 to 33 in lighter views) |
| card's time a frame | 50 to 250 ms (paging) | 47 to 53 ms | 36 to 39 ms in the diagnostics runs; 46 to 53 in play |
| submitting thread a frame | | 20 to 45 ms | 40 to 44 ms |
| longest wait for new memory | 501 ms | 8 ms | 8 ms |
| freezes when a shader is new | | up to 1 s | none (SHADER WAIT SMOOTH) |
| dropped draws a frame | up to 2,700 (RAM exhausted) | 70 to 1,400, by scene | 95 to 1,700 (SMOOTH leaves new pipelines' draws out) |

The last F3 of the day (release build, HALF, Series S 640x360 DLSS Ultra Performance, 7,243 draws): 19 fps,
the card 52.7 ms and 100 % busy, the CPU 62 %, VRAM 6.4 of 7.0 GB, RAM 30.8 of 31 GB with 0.4 GB free, 1,943
textures in PC memory (0.1 GB), 1,032 draws dropped. The diagnostics runs that measured each step were in the
same street but a minute each; a release run's frame rate moves with the scene's draw count (6,300 to 8,000)
and with the PC's free RAM, so the next work starts with measuring that properly (Next steps, 1).

The card was the limit (95 to 100 % busy); since the window work both sides are near 40 ms. PIX (one frame of the street, `EOP to EOP` timing with NVIDIA's
counters) showed where its time goes:

- `ExecuteIndirect` 55 % of the frame, `Dispatch` 21 %, `DispatchMesh` 12 %, copies 5 %.
- Indirect executions that read system memory: 4,080 calls, 47.6 ms, 11.7 µs each. Those that do not:
  2,151 calls, 1.4 ms, 0.6 µs each. 207 executions of 50 µs or more made 35.8 of the 49 ms.
- During them the SMs were about 10 % busy and the bus about 2.6 GB/s: the card waits on the latency of
  reads over PCIe (meshlet, index, vertex fetched one after another), not on bandwidth or shading.

So the GPU-side work is to keep what draws read every frame in the card's memory. On an 8 GB card it does not
all fit: the windows (the title's allocator memory: vertices, indices, constants) asked for every frame come to
about 5.5 GB.

## What was changed (all with their reasons in the code's comments)

Memory and placement:

- `resource.rs` `line_for`: on budgets of 8 GiB or less the texture line keeps 1.25 GiB free (82 % on a
  7.2 GB budget) instead of 90 %; never under 70 %.
- `resource.rs` `room_line_for`: `victory play`'s 80 % texture share with frame generation is capped so that
  frame generation's own memory fits beside it on small cards.
- `shadow.rs` `default_window_card_mb`: windows get card room on 8 GB cards (the threshold was 8 GiB of
  budget, which no 8 GB card reaches); a quarter of the budget there.
- `shadow.rs` `window_room_kept` / `window_fits_with`: the texture queue keeps room for windows not made yet;
  windows may go to the card up to 90 % of the budget whatever the texture line says (tied to it, a lower
  texture line shut the windows out too).
- `shadow.rs` `card_late_windows`: windows go to the card most-asked-for first, also while lists hold them.
  The old copy's later refreshes go to the new one (`Shadow::successor`, delegated in `Shadow::update`), so
  only one copy ever writes the shared CPU side and the card side hears of every change. Before, 720 windows
  (4.4 GB) were never idle and 7 moved in a run; now about 300 (1.8 GB) move in two minutes.
- `shadow.rs` `small_card`: on 8 GB cards, most-asked-first is the default, and a window on the card idle
  10 s hands its room on (`card_windows_idle_ms`).
- `shadow.rs` `card_for`: `VICTORY_CARD_ALL`'s second side in system memory is not made while the PC is
  short of memory (`residency::host_room_low`); it had taken commit to 0.6 GB left.
- `host.rs` `resident_later`: new memory is made resident with `EnqueueMakeResident` by default; waiting for
  it where it was made held frames for 83 s in 13 minutes, up to 501 ms at once.
- `host.rs` `residency_priority_on`: render targets and memory shaders write get high residency priority by
  default on PCs with 24 GiB of RAM or more.
- `port.rs` / `xmem.rs`: renderer port 1 (`VICTORY_PORT_CONSTANTS`) is off unless asked for on both sides; on,
  the card read the title's constants over the bus (2.6 to 3.3 fps measured against 18.5). The F1 menu text
  said the opposite and was corrected.

Translator:

- `ir.rs` `unwaterfall`: the console compiler's waterfall loop around `v_movreld_b32` / `v_movrels_b32`
  (readfirstlane, compare, saveexec, `m0`, move, xor, branch) runs in one pass, each lane using its own index
  (`Instruction::lane_index`), where the registers it leaves behind are proven dead on every path. Tested on
  WARP and the card against the loop's own results (`valu_tests.rs`). In the culling shader `7b2c3c1db2298f44`
  the DXIL shrank 13 % and 7 of 15 loops went; the card's time went from about 54 to 45 to 49 ms.

Shader cache:

- `apps/victory/src/play.rs` `clear_stale_in`: a cache made by another translator is set aside under
  `cache/by-translator/<id>` and brought back when that build starts again, instead of deleted (two builds
  started in turn threw 25,800 shaders and a 592 MB pipeline library away each time). Two kept at most.

Overlay (`host/ui.rs`, new): the frame-rate counter, the F3 panel and the F1 menu drawn with the system's fonts
(GDI, nothing in the repository), anti-aliased, see-through and coloured, blended over the swap chain by a
pipeline of its own. The menu keeps its grid, so mouse clicks land where they did.

Textures and video memory (2026-12-01, our own version of what upstream's `v2026.12.01.01-test` release notes
describe; its source is not published):

- `resource.rs` `full_in_pc` (`VICTORY_FULL_IN_PC`, on): a texture the card has no room for is made whole, at
  full detail, in the PC's memory (a custom heap in the L0 pool, `try_host_texture_in_pc`) instead of from its
  small levels (`make_small`), which showed blurred and sharpened seconds later: the pop-in. `grow_small` moves
  it to the card when there is room, its slots showing the PC copy until the card copy is uploaded. Limits
  (`pc_room_with`): no memory pressure, 3 GiB of commit kept free, at most a fifth of RAM (6 GiB at most;
  `VICTORY_PC_TEXTURE_MB`). Counted out of the card's accounting (`PC_TEXTURES`, `HostTexture::pc_bytes`).
  Slots that waited (shown neutral or as another texture) near the card's limit now have their texture: the
  blinking surfaces. Not measured in a run yet.
- `resource.rs` `Quality` / `quality_base` (`VICTORY_TEXTURE_QUALITY`: full, high, medium, half, low): the
  largest levels left out of host copies (largest side 2048 / 1024, half, quarter and 512), never under 64 texels
  a side; one-level textures (loading screens, menu art) stay whole. `want_level` and `grow_small` keep that
  floor, else a view of level 0 remade the copy at once.
- VIDEO MEMORY LIMIT is `VICTORY_VRAM_BUDGET_MB` (`host.rs` `vram_budget_cap`), which every budget read of the
  texture queue already went through; now an F1 row.
- F1 menu (`host/menu.rs`): pages (a PAGE row drawn as tabs, `tabs` / `tab_at`, never saved), PRESETS
  (`VICTORY_PRESET`, `preset_values`: console, picture, DLSS, ray tracing, light rows, repainted textures,
  texture quality; stops at its ends; a change by hand makes it CUSTOM), TEXTURE QUALITY, VIDEO MEMORY LIMIT.
- `apps/victory/src/play.rs`: safe start (Shift held, or `VICTORY_SAFE_START=1`: `SAFE_START_SKIPS` left out of
  the settings file for one start) and `offer_settings_cleanup` (asks once to take `OLD_MEMORY_SWITCHES` out of
  `victory-settings.txt`, the old file kept as `victory-settings.txt.before-v1`).
- F3 panel: a status pill (STEADY 30 / UNDER 30), a two-minute graph, tiles with graphs for GPU, CPU, VRAM and
  RAM, a SHADERS card (`pipeline::making` / `made`: compiling with a bar, or READY), textures in PC memory,
  "RAM + page file left" (was "Commit left"). The F2 box and the start's notice are cards too; the old dot-letter
  boxes (`Buffers`) are gone.
- Shader stutter (run 180919): a new pipeline held the frame up to 500 ms (a draw) or 10 s (a pass over the
  screen; 573 and 524 ms back to back in play). `pipeline/make.rs` `complete_waits`: SHADER WAIT in F1
  (`VICTORY_SHADER_WAIT`), SMOOTH by default (16 ms a frame, 200 ms once for a screen pass, then left out until
  made), COMPLETE (`full`) as before. The draws left out show in F3's "dropped" while shaders are made.
- `procmem::line` walked 86,000 regions (815 to 991 ms) every 5 s on its own thread while the title maps
  pages; now once a minute (`VICTORY_PROCESS_MEMORY_SECONDS`).
- Run 184630: the card went past its budget (7.4 GB of 7.0; Windows lowered the budget from 7,219 to 6,679 MB
  mid-run) as the PC copies came back. `grow_small(most, card_free)`: they come back only under the line less
  256 MB (`draw.rs` `PC_BACK_MARGIN`), never into the texture pool's free part when the card is short.
- `shadow.rs` `default_window_card_mb_with`: on 8 GB cards TEXTURE QUALITY below FULL gives the windows the
  room it saves (`Quality::window_extra_percent`: 4, 8, 12, 16 % of the budget beyond the quarter; 2,670 MB
  at HALF on a 7,219 MB budget against 1,804).
- Run 185529 (HALF): the window cap was 2,670 MB, 1,034 MB moved in three minutes (254 MB at FULL in run
  184630), but 59 were turned away for room with 4.4 GB more asked for: the textures filled the card to their
  line (82 %) first and the windows had up to 90 %. `resource.rs` `line_for_with`: on small cards the textures'
  line drops by the same share (`window_extra_percent`; 70 % at HALF on a 7,114 MB budget); textures past it
  go to the PC's memory whole.
- Textures make way for windows: on an 8 GB card a window turned away for room asks for the F8 flush
  (`resource::make_room_for_windows`, at most every 5 s; idle 3 s alone or 10 s in slots), so idle texture
  copies leave the card for the windows. A window in the PC's memory costs a chain of dependent reads over the
  bus per draw; a texture there a cached fetch per pixel. Textures that come back while the card is short are
  made whole in the PC's memory. The log line says "texture flush (for the windows)". Not measured yet.
- Seen in F3 on the test machine: RAM 29 to 31 GB of 31 in use (the game 24 GB), 0.2 to 1.7 GB free; paging
  is a stutter of its own. Close other programs.
- Run 192716 (HALF, 640x360): the card 46 ms a frame (51 to 67 before), 89 % busy, 6.0 of 6.7 GB; 1,072 MB of
  windows moved, 4.2 GB more asked for. The card held 2,364 MB of texture copies (all in slots, none idle: the
  flush for the windows let 7 to 39 MB go), 1,993 MB of copies of title memory, about 2.2 GB of targets and the
  rest. The submitting thread 38 to 41 ms a frame: refreshes 12.2, waiting for the heaps' records 5.6, card
  copies 5.0, the heaps' records and the sweep 4.0, the write watch 3.4.
- Diagnostics run 194241 (HALF, same street): refreshes in front of submissions 0.9 ms sifting and 9.9 ms
  copying on the threads; the heaps' records 10.5 ms a frame on their thread (335,097 slots looked at, 368
  changed heap pages; 2.7 asking, 4.6 reading and comparing, 2.8 making); the guards: 602 blocks made read-only
  a frame, 19.4 ms changing protections and 24.3 ms waiting for the guards' lock over all threads. And: "the
  5222 MB of windows lie over 3816 MB of title memory": a window is its 4 MiB cell and `reach` (2 MiB) past it,
  so 772 windows of 6 MB each hold 2 MB of the next cell twice (copied twice, on the card twice).
  `VICTORY_WINDOW_GROW=1` (off; no run recorded) cuts each window to what is asked for in its cell (1,700 of
  3,100 MB in run nv-1127-k): tried in run 195137 (diagnostics, same street): 4,727 MB of windows over 3,968 MB
  (19 % twice, against 37 %), the card's lists 39 to 46 ms against 42 to 52, but 6,975 growths in three
  minutes (a new buffer each, and its slots made again: 769,000 to 935,000 heap slots looked at a frame
  against 335,000) put the submitting thread at 48 to 54 ms against 36. `shadow.rs` `whole_after`
  (`VICTORY_WINDOW_GROW_WHOLE_AFTER`, 2): a cell's window that grows a second time takes its whole cell, so
  a cell grows twice at most. Run 200421 (diagnostics, same street, with it): 4,316 MB of windows over 3,511
  MB, the card's lists 36 to 39 ms, the submitting thread 40 to 44 ms, 474,000 to 548,000 heap slots a frame,
  1,115 MB of windows on the card; both sides near 40 ms against the card's 47 before. `grow()` was made on by
  default on 8 GB cards (pushed in 2f183eb3), and **taken back to off** (2026-12-02): in play (release run
  232042, a hotel lobby) a large dark triangle was drawn across the floor and wall and objects popped,
  flickered and stretched, what `grow`'s own note warns of (a slot showing the shorter window until it is made
  again). `VICTORY_WINDOW_GROW=1` still turns it on. Before trying it again, the slots that show a window taken
  over must be made again before anything draws with them. `VICTORY_GUARD_HOT` was not changed: with
  `VICTORY_FAULT_UNLOCKED=1` it killed the title twice in a minute (`docs/linux-proton.md`).
- Not done: upstream's 0.7 GB less for render targets. The two levers in the tree (`VICTORY_LAZY_TWINS`,
  `VICTORY_ALIAS_TARGETS`) are off because they left block artifacts; it needs a measured run
  (`resource::targets_census`).

Diagnostics added to the release log: why windows are not moved (`late_line`), the title's binding changes by
kind (`binding_changes`), why draws are dropped (`drop_line`), and `crates/victory-shader/tests/dump.rs` to
translate named shaders out of the pipeline book for `dxc -dumpbin`.

Launcher: `scripts/play-rig.ps1` picks Series S, no frame generation and a 70 % texture line on cards of 10 GB
or less (`-SeriesX` overrides).

## Tried and taken back

- `VICTORY_NARROW_BARRIERS=groups`: the card's time unchanged and the submitting thread stalled (the card 60 %
  busy). Off.
- `VICTORY_GROUP_WAITS=ended`: skipping the waits of barrier groups that end no unordered access. Through the
  threads' lists it whitened the world from the first frame: those groups still order render targets read by
  a later pass. The default stays `all`. (Before `list/thin.rs` decided it, the switch had no effect at all:
  the tape replays groups without their contents.)
- Joining indirect executions into one: the title changes descriptor tables about 17,000 times a frame, more
  than it draws; a command signature cannot change tables. Not possible.
- Skipping alias copies whose source did not change: the title writes textures through descriptors picked by
  index, so no cheap signal says a source changed. Not done.
- A lower scene resolution (540, 360): the card's time follows the number of draws, not the pixels.

## Next steps (in this order)

The goal is unchanged: a steady 30 fps, so both the card and the submitting thread under 33 ms a frame.
Continue with the paragraph **Continue here**. The numbered list under it is what was measured and what
is still open. Work one step at a time, build, and measure in the same spot before the next change.
Compare only runs taken standing still there. The diagnostics build is
`cargo build --locked --profile diag -p victory --features diagnostics`, put beside the game as
`victory-diag.exe` (it shares the shader cache). Close other programs first: paging alone makes hitches.
Free RAM in the release F3 below was 1.3 GB.

### Handover (2026-12-02, end of the Claude sessions): read this first

The next agent picks up here. Everything below this section is the record; this is what is left.

**State of the tree.** Nothing since `2f183eb3` is committed or pushed; the user decides when. Uncommitted:
the memory work in `resource.rs`, `pool.rs`, `shadow.rs`, `sampled.rs`, `draw.rs`, `descriptor.rs`, `watch.rs`,
`xmem.rs`, `dxgi.rs`; the scope (`apps/victory/src/scope.rs`, `victory-core/src/scope.rs` and `logging.rs`,
`victory-gpu/src/scope.rs`, `cardmeter.rs`); the detail patches (`victory-loader/src/detail.rs`); the
trainer (`victory-loader/src/game_actions.rs` and `natives.rs`, `victory-hle/src/trainer.rs`,
`victory-gpu/src/trainer.rs` and `host/trainer.rs`, the hooks in `host.rs`, `run.rs`, `gameinput.rs`,
`mnk.rs`). Clippy is clean both ways (`-D warnings`, with and without `--all-features`); the loader,
HLE, app and trainer tests pass. The GPU tests that copy on the card failed on 12-02 with the driver
in a bad state (event 153), so after a reboot run `cargo test -p victory-gpu --lib` before trusting one.

**Installed:** `D:\GTA6\MyGame6\TZ-victory.exe`, sha256 6e656f56 (2026-12-02 11:28). Ray tracing stays off. The reflection stand-in stays on. Ray-traced shadow traces and the planar-reflection trace are left out while the structure builder is off; the sun's raster shadows stay. `VICTORY_RT_SHADOW_TRACES=1` runs those traces again. The previous exe is `TZ-victory.exe.before-shadowrays`, sha256 fa861173. `victory.exe` was not touched. The window bar reads `TZ-Victory | N fps …`. The settings file asks for the title's own distances (`VICTORY_LOD_SCALE=0`, small cull 0, vehicle bias 0), TEXTURE QUALITY LOW, DLSS Quality, Series S 720, frame generation off, hardware ray tracing off, the game's own ray tracing off, `VICTORY_AMBIENT=0.8`, `VICTORY_AMBIENT_AIR=1`, `VICTORY_AMBIENT_SPECULAR=1`, and `VICTORY_TITLE_USED=own`. `VICTORY_SUBMIT_SPLIT` is not in the file. The walk back is in "Settings used on the test machine".

**Rules that hold for any agent here** (the user's, all standing):
- Do not commit, push or open anything on GitHub unless the user says so. Never run `cargo fmt`.
- Install a release only after the user says the game is closed, and only as
  `D:\GTA6\MyGame6\TZ-victory.exe`. Never overwrite `victory.exe` there. Keep the previous build as
  `TZ-victory.exe.before-<what>`, and write the new sha256 here.
- A speed-up must behave the same on every card, console and resolution. Never a Series-X-only or
  4K-only path.
- Never make room by sending windows or title buffers to the PC's memory. Never null index slots.
- Keep `VICTORY_POOL_SMALL`, `VICTORY_LAZY_TWINS`, `VICTORY_ALIAS_TARGETS`
  and `VICTORY_WINDOW_GROW` off. `VICTORY_AMBIENT_SPECULAR` was off after vehicles went green and purple (2026-11-28). The 2026-12-02 pictures with ray tracing off are the trace's misses left in the reflection image, because `CS_RayMiss` is skipped and the stand-in never runs. It is on again for that run (`=1`); an empty line turns it off.
- Do not repeat anything this file says was taken back.
- Do not change `Cargo.lock` (no new crate or dependency): it is hashed into `VICTORY_TRANSLATOR`, so
  every user's shaders would be set aside.
- Nothing from the game goes into the repository.
- Measure in the same street spot (Series S 1280x720 to 1080, DLSS Quality, no frame generation, HALF).
  Compare only runs taken standing still. One change, one build, one run.

**Left to do, in this order:**
1. **The trainer, tried in game (run 064325, sha 5be599c8).** Time, god mode and wanted worked.
   Weather: CLOUDS, OVERCAST, RAIN and THUNDER applied; EXTRASUNNY, CLEAR, FOGGY, SMOG and WINDY
   came back "no weather". Vehicles: cheats 7 through 15 all logged "run by the title"; the user
   saw only the last one, and it was in the air. **Installed in sha c861f08a:** those five weather
   names are gone from the menu. A row whose handler is not `mov rcx, imm64` is hidden. A spawn
   calls `Request::Vehicle` with that cheat's model key and writes the entity's place at `+0x70`
   beside the player only when those 12 bytes already look like a world position. The log will
   say `trainer: vehicle N model KEY` or `is not a spawn`. A row is `Spawn <model key>`. The key
   is the title's model id, not a display name: if a spawn is the wrong thing, write down which
   key gave which vehicle. The night photo (black SUV, white speckled paint, mesh intact) is the
   reflection path; `VICTORY_AMBIENT_SPECULAR` stays off.
   If the title crashes, `VICTORY_TRAINER=0` in the settings file switches it off; then look at
   `frame_hook` / `deferred` in `victory-hle/src/trainer.rs`.
   Known gaps:
   - Not done yet:
     - No pad control.
     - Spawning by model name (`Request::Spawn`, `model_key`) is in the code but not on the menu, because
       no model names of this title are known.
     - No teleport to a place, and no list of places.
   - The Enter or Backspace that closes the menu can still reach the game.
   - mandy found that setting the time while the title still loads crashed it. Here the time is only set
     when asked from the menu, which says "Waiting for the game to load" until the title's update runs.
2. **The frame rate: windows held twice on the card.** Run 16588 (`twice_line` in the log, or `TZ-victory.exe
   scope`) measured 2,268 MB of windows on the card over 1,788 MB of title memory: **480 MB twice**. A
   window is its 4 MiB cell plus 2 MiB of the next. **In the tree, not measured** (2026-12-02):
   `shadow.rs` `window_on_card`. A window moved to the card whose neighbour is still in the PC's memory
   is placed in a heap that covers both, and the neighbour is placed into that heap when it moves, so
   the overlap is one copy. A window with no neighbour stays its own buffer. `grow` stays off. The 10 s
   line ends with "windows joined a shared heap". In the run, that count should climb and the windows
   line should pass the old cap by about the overlap (480 MB in run 16588 was the overlap, not new
   room on top of a full card: the same budget now holds more distinct title bytes). Measure the card's
   ms against that line. An aliasing barrier is recorded on the copy list before those copies.
3. **What the card's time is.** Looked through `victory-shader`, `victory-pipeline`, `victory-pe`,
   `victory-game` and `victory-formats` on 2026-12-02: they run when a pipeline is made or a file is
   read, not once a frame. No single translated shader was over 2 ms (run 050349). Changing the
   translator sets the shader cache aside, so nothing there was changed. The PIX capture of 12-02
   (above, "PIX, 2026-12-02") split the 65.6 ms as:
   - a third bus reads and our copies;
   - a third heavy shading on the card alone;
   - a third small passes with the card mostly idle.

   No single shader is worth more than 2 ms (run 050349). Any big gain is structural: less read over
   the bus, fewer and fuller passes.
4. **The CPU side**, when the card is under 33 ms:
   - The heaps' records (step 3 of "Continue here (2026-12-01 night)").
   - Fewer protection changes (the guards).
   - mandy's `LEONIDA_BATCH_HEAP_READS` (-2.1 ms a frame there). Porting it needs a per-shader store
     analysis that we do not have.

**Tools:**
- `TZ-victory.exe scope [memory|time|all]` shows the newest log lines live beside the game.
- `--set pipelines=1` measures the card's time by pipeline without a restart.
- Builds:
  - release: `cargo build --release --locked -p victory`
  - diagnostics: `cargo build --locked --profile diag -p victory --features diagnostics`
- PIX: `pixtool` with counter patterns (`--counters=*EOP* --counters=PCIe* --counters=*Warp*`). Asking for
  all counters at once fails.

### Continue here first (2026-12-02): at the standard, the card is out of memory

Measure at Series S 1280x720 to 1920x1080, DLSS Quality, no frame generation, TEXTURE QUALITY HALF
(the user's choice, 2026-12-02; the 4K Series X standard stays the goal once the card has room). **Rule
from the user: a speed-up must work the same on every card and setting; never switch behaviour on the
console or the resolution.** Do not commit or push unless the user says so. Install only as
`TZ-victory.exe` (`D:\GTA6\MyGame6\TZ-victory.exe`). Do not overwrite `victory.exe` there. The game
must be closed before a release build.

**Where it stands now (run 025624, sha256 b8721378, 2026-12-02 04:00, the user in game):** 16 fps,
the card 60 ms and 97 % busy, VRAM 7.1 of 6.9, 4,452 draws (title bar 4,930). Detail patches applied
(620 m, cull 2, vehicle bias 0.5) and the draw count fell from the 6,700 to 7,500 street, and the
frame did not. Windows 1,420 MB of 2,670 on the card; 3,596 MB still due in the PC's memory; 714 MB
turned away. Four cold texture blocks left, then every pass refused another cold 64 MB block
(`hot_mb=0 stuck_mb=0 movable_mb=64`) because host memory pressure is on (free RAM fell to 2.9 GB,
and `residency::next_pressure` stays on until 5 GB is free). `pc_room_for` then refuses a second
full copy. Free RAM on the panel was 0.5 GB. **Next big step:** give those cold blocks back without
a copy in the PC's memory (the title's own memory still holds the bytes), so the windows draws read
can take the card. Do not null index slots. Do not send windows or title buffers to the PC's memory.
Do not turn `VICTORY_AMBIENT_SPECULAR` or `VICTORY_POOL_SMALL` on. The full run is under step 2.

Where it stands (release runs 233843 and 235455, standing by the water): 5 to 7 fps, the card 99 to 100 %
busy at 111 ms a frame (150 to 250 in the run with the 9 % cap, taken back). Why: the card is past its
budget (7.1 to 7.5 GB of 6.9 to 7.1), and what draws read every frame is in the PC's memory. The
windows line: 717 windows (4,380 MB) "due while a list or a pass holds them", 110 MB on the card of a
2,670 MB cap, 190 turned away for room. The texture queue's line: 7,353 MB in use, 2,199 MB of it texture
copies, "no room, new textures wait". RAM + page file left 1.1 to 2.9 GB, so no texture is made in the
PC's memory (`pc_room_with` keeps 3 GiB).

Learned the hard way, do not repeat:
- Fewer card copies of title buffers (9 % of the budget, run 235455): the card's time went from 111 to
  188-241 ms. Whatever the card reads, in the PC's memory, costs far more than the card being a little past
  its budget. Never make room by sending buffers or windows to the PC's memory.
- Textures in big 64 MiB pool blocks: letting a few go leaves holes and gives no memory back until a block
  is empty (`pool.rs`). Shrinking cold textures saves little: they average about 62 KB.

Run 001447 is that build (`VICTORY_SAMPLED_EVICT=long`, Series X, DLSS Quality, HALF, no frame
generation). Standing by the water, against 235455 (`VICTORY_SAMPLED_EVICT=0`, the same settings; that
run is the one where the 9 % buffer cap had already made the card 155 to 239 ms, so the card's time
here is not a win over the 111 ms of 233843):

| | 235455 | 001447 |
|---|---|---|
| card's lists | 155 to 239 ms | 117 to 166 ms |
| F3 | | 12 fps, the card 80.6 ms, VRAM 7.3 of 7.0 GB, free RAM 1.0 GB |
| texture copies | 2,193 MB | 846 to 849 MB |
| free inside texture blocks | 235 MB | 1,386 MB |
| card in use | 7.3 to 7.4 GB of 7.0 to 7.1 | 7.6 GB of 7.0 to 7.1 |
| windows on the card | 110 MB of 2,670 | 12 MB of 2,670 |
| windows turned away | 249 (1,496 MB) | 135 (810 MB) |
| flush for the windows | 102 copies, 6 MB | 45 copies, 2 MB |

The bytes left the texture copies and stayed in the blocks: the queue is still "no room, new textures
wait" (6,265 MB against a line of 4,920, with 1,386 MB free inside the blocks). That is step 2, not yet.

The foliage did not flicker. It stayed wrong. Since the start, 50,977 index slots were put back to
null, 16,903 queued again, and 34,032 were still null. The last pass let go of 12 to 23 MB that no
shader had marked in 30 s. Copies made again had been away 29 to 107 s, and 0 to 2 of them within 2 s.
The shore plants in the user's picture are a pile of white shards. `LONG_IDLE_MS` is 120 s in the build
now installed (sha256 80ad689b). Do not go on to step 2 until a run of that build says whether the plants
are whole again and what the card's time and the texture-copy line did.

Next, in this order, one change at a time, built and run by the user, compared in the same spot:

1. **Done.** Run 003220 is the 120 s build (`victory.exe`, `VICTORY_SAMPLED_EVICT=long`). The shore
   plants in the pictures are whole. The card's time did not fall: lists 117 to 150 ms, F3 9 to 11 fps
   with the card at 91 to 108 ms and 100 % busy. Texture copies 784 MB, 1,451 MB free inside the blocks,
   the queue still "no room" (6,139 MB against a line of 5,021). Windows on the card 0 MB of 2,670; 689
   due (4,218 MB), 133 turned away (798 MB). Since the start 23,697 index slots were put back to null
   and 22,709 were still null, with 980 queued again; copies made again had been away 77 to 137 s.
   Step 2 next. If a later picture shows the plants white again, this eviction goes off before that.
2. **Taken back at 90 %.** Run 005719 (sha256 301d89d6, Series S 720 to 1080): the street 15 to 18 fps,
   the card 53 to 56 ms at 5,000 to 7,000 draws; looking down 34 fps at 952 draws and 29.5 ms. 22,314
   index slots were put back to null, 18,995 still null, and surfaces popped and showed white. The card
   stayed at 6,536 MB. Long eviction is only past the whole budget again. `emptiest_covering` stays for
   that case. **Next, in the tree:** windows may use the card up to 97 % of the budget
   (`WINDOW_CEILING`), on every card, so the ones turned away at 90 % (504 MB in that run) can land.
   Installed as `TZ-victory.exe` (sha256 db43e1e4). Run 011138, same spot: windows on the card
   1,580 MB (was 1,014), 17 turned away (102 MB, was 504). The card filled up (6,976 of 6,990 MB)
   and the street stayed 19 fps, the card 53 ms at about 6,000 draws. 3,764 MB of windows were
   still in the PC's memory. The ceiling did what it could; the card has no room left for the rest.
   The same log, read again: the texture queue was 7,140 to 7,172 MB in use of a budget of about
   7,100, with 1,221 to 1,397 MB free inside the blocks and only 1,041 to 1,187 MB of texture
   copies. Those free bytes are holes, so Windows still charges the whole block and the card pages
   (F3 later in that run: 17 fps, the card 55.3 ms, VRAM 7.0 of 6.9, worst 138 ms). Because the
   card was over its budget, long eviction ran again and 22,295 index slots were still null.
   **Next, built, not measured** (sha256 755e7ce2, `TZ-victory.exe`): while the card is past its budget, textures in a block that
   still has 32 MB free move to the PC's memory, emptiest block first, 8 MB a second
   (`pack_sparse_blocks`). A texture the card itself drew stays. Index slots are no longer put
   back to null by the default (`long`). The old card copy stays until the new one is shown.
   Look for "texture blocks packed" and whether "free inside texture blocks" falls as whole
   blocks go back, the card drops under its budget, and the street's frame time falls.
   **Run 013947** (`TZ-victory.exe` sha256 755e7ce2, same Series S spot): no "texture blocks packed"
   line in ten minutes. Free inside the blocks stayed a few hundred MB, smeared, so no block had
   32 MB empty to move. The card's lists were 69 to 75 ms. Windows on the card stayed 1,252 MB of
   2,670; 4.6 GB were due and about 2.1 GB were turned away because the card was already over its
   budget (F3: 18 fps, 56.9 ms, worst 131, VRAM 7.2 of 6.9, 4,689 draws). The log's first minute
   says the title was told the television is 3840x2160 while the picture is 1920x1080. The next
   build reports the host's current mode instead (`dxgi.rs` `display_size`). Installed as
   `TZ-victory.exe` (sha256 7b7ed29f). Run 020157: the log says width=1920 height=1080. VRAM fell to
   6.1 of 6.7 (was 7.2 of 6.9) and the worst frame to 68 ms (was 131). The street stayed 17 fps,
   the card 59 ms and 100 % busy at about 6,700 to 7,500 draws. Windows on the card 1,268 MB of
   2,670, 15 turned away. The steady frame is the draws, not the 4K display report.
   **Next, built, not measured** (sha256 c7f427b2, `TZ-victory.exe`): while the windows' cap is not
   full and they would pass 97 % of the budget, one whole cold texture block a second leaves the
   card for the PC's memory (`pack_sparse_blocks`), and 32 windows move at each sweep
   (`LATE_AT_ONCE`, was 8). A block that is on screen, or that holds a texture the card drew,
   stays. Look for "texture block left the card for the windows" and the windows-on-the-card
   line climbing toward 2,670 MB. If the log says "no cold block can leave", the cold textures
   are mixed into blocks that are still on screen.
   Run 022717 (sha256 c7f427b2, balcony, about 4,200 to 4,700 draws): four blocks left
   (`textures=1024 mb=64 hot_mb=0` each, 256 MB), then every pass "no cold block can leave".
   Windows on the card 1,596 MB (was 1,268), 46 turned away (278 MB). The card was back on its
   line (7,151 of 7,138) with 275 MB free inside the blocks. F3: 21 fps, the card 47.6 ms and
   100 % busy, VRAM 6.8 of 7.0, 8,020 textures in PC memory (0.5 GB). The street's 6,700 to
   7,500 draws are still the heavier case. `host.used` is stamped whenever a copy is asked for,
   so a half-hot block looked "on screen" and nothing else left. A slot holding a copy was
   also treated as stuck, so a block with one texture on screen could never be given back.
   **Run 025624** (`TZ-victory.exe` sha256 b8721378, pid 31996, started 03:56 local).
   The three detail sites patched (`0.6 (620 m)`, cull `2`, vehicle bias `0.5`); the
   title wrote 1.0 back into the scale at 02:56:56Z and it was put back. Display
   1920x1080. Four cold blocks left at 02:57:24Z (`hot_mb=0`, 256 MB), then every pass
   `no block can leave` with `hot_mb=0 stuck_mb=0 movable_mb=64`: the PC was already
   under pressure (free RAM 2,943 MiB at 02:57:25Z, and the flag stays until 5 GiB is
   free), so a full copy in the PC's memory is refused. F3 about 04:00: **16 fps**,
   61.9 ms, worst 133, the card 60.1 ms and 97 % busy, VRAM **7.1 of 6.9**, free RAM
   0.5 GB, 4,452 draws (title bar 4,930), 5,072 textures in PC memory (0.3 GB).
   Lists 59 to 69 ms. Windows on the card **1,420 MB of 2,670**; 253 moved (1,550 MB),
   **119 turned away (714 MB)**; 580 due (3,596 MB) while a list holds them. The queue
   7,267 MB in use against a line of 4,989, 266 MB free inside the blocks, "no room".
   Fewer draws than the 6,700 to 7,500 street, and the frame did not get shorter.
   **Next, not built.** A cold block (`hot_mb=0`, `stuck_mb=0`) must be able to leave while
   `pressured()` is set, without `pc_room_for`: drop the card copies, keep the old one until the
   slot shows the next, and do not allocate a full copy in the PC's memory. The title's memory
   still has the bytes. A block the card drew (`stuck_mb>0`) stays. Then the windows line has to
   climb from 1,420 MB toward 2,670, and the street's card time has to fall with it. One large
   change, then a run in the same spot. The page file is not the limit of this run: commit left
   was about 7 GB, and pressure tripped on physical RAM (2,943 MiB free).
   **Built, not measured** (2026-12-02, `TZ-victory.exe` sha256 759eeadb): `resource.rs` `pack_sparse_blocks` /
   `small_pc_room_for`. A cold block (`block_can_leave`: stuck 0, 8 MB or more movable) whose
   textures can all be cut small (`small_base` > 0, or whole at most `small_copy_most`) now leaves
   when `pc_room_for` refuses a whole copy: each texture is marked `pc` and `small` (its small
   levels, made in the PC's memory from the title's own bytes at the next pass, on the `SMALL` list
   so `grow_small` gives it the rest on the card when there is room). Old copies go to `REPLACED`
   and a slot keeps its own until it flips, so nothing goes white and the block empties once its
   slots show the new copies; the pool gives empty blocks back past `SPARE`. Under pressure the
   copies in the PC's memory are held to 512 MiB in all (`MOST_PRESSURED`; 64 KiB at least each, a
   committed resource), 3 GiB of commit kept free as for any. The block line has `small`, `pc_mb`,
   `blocks_now` and `blocks_given_back` (`pool::texture_blocks`, `texture_blocks_let_go`, which
   counts staging blocks too). The card meter's line now ends with "windows on the card N MB,
   texture blocks K, texture copies in the PC's memory M MB", so each second pairs the card's time
   with what is on it. In the run, look for: blocks leaving with `small=true` past the four of
   025624, `blocks_now` falling, the windows line climbing from 1,420 MB toward 2,670 and turned
   away falling, and the card meter's ms falling with each few hundred MB of windows. Cold
   textures that come back into view show blurred (their small levels) until the card has room;
   say so if it is seen. The windows side (`card_late_windows`, `WINDOW_CEILING` 97,
   `LATE_AT_ONCE` 32) is unchanged: it was refused for room, which this gives it.
   **Run 031700** (that build, Series S street spot, F3: 16 fps, the card 59.2 ms and 95 % busy,
   VRAM 7.2 of 7.0, 4,292 draws, free RAM 0.9 GB): four blocks left at 03:17:59 with
   `small=false` (whole copies, 4,096 textures, 256 MB), then "no block can leave" with
   `movable_mb` 0 to 52 and no `small=true` block. The pool stayed at **38 blocks, given back 0**
   for two minutes, though past the budget it keeps two empty ones at most, and copies in the
   PC's memory fell from 428 to 323 MB: the blocks that left never emptied. Windows on the card
   1,530 MB of 2,670; 716 "due while a list holds them" (4,496 MB) and 71 turned away. Those 716
   are moved by `card_late_windows` all the same; the sweep stops at the first one refused for
   room, so they are waiting for room. The card meter 43 to 56 ms. Render targets (first
   `targets_line`): 913 copies 1,473 MB, 161 of them (214 MB) replaced by a newer target at
   their memory, none idle and held by nothing. The queue: 7,401 MB in use, 367 MB free in the
   blocks, 2,028 MB of texture copies, 756 MB kept for render targets.
   **Next build adds** `left_blocks_line` every 5 s: each block that left, whether it was
   given back, is empty, or how many MB it still holds, and textures marked for the PC's memory
   against copies made there (`PC_MADE`). That says whether the old copies still hold their
   pieces (slots never flipped) or the new copies were never made. Fix that before anything
   else: blocks that leave and are not given back free nothing.
   Also new in release: `resource::targets_line`, every 30 s on a thread of its own: "render
   targets on the card (twins included)" from `targets_census` (was diagnostics-only), with the
   copies unmapped, idle 30 s and held by nothing, placed, and replaced by a newer target. Read it
   before touching targets; `VICTORY_LAZY_TWINS` and `VICTORY_ALIAS_TARGETS` stay off.
   **Installed, not measured** (2026-12-02, `TZ-victory.exe` sha256 dcd03443; at install time
   neither `victory.exe` nor the older `TZ-victory.exe` was in `D:\GTA6\MyGame6`). It holds the
   `left_blocks_line` / `targets_line` build above, plus three CPU-side changes that other forks
   measured. All are general, on every card and setting:
   - `xmem.rs` `section_pages` (`VICTORY_SECTION_MB`, 16 in `victory play`): the title's 6.1 GiB of
     physical pages are 16 MiB sections instead of one, whose view list every map and unmap waits on.
     Their numbers: per call map 53 -> 3 us, unmap 99 -> 11 us (CGBJ); mandy a frame 111.6 -> 91.7 ms.
     From ProjectLeonida/mandy. `runs` already ends at a section; tests
     `a_large_allocation_is_several_sections`, `section_sizes_come_from_the_switch`.
   - `VICTORY_RANGE_LOCK=1` in `victory play` (the code was in the tree, off): a read of title memory
     in place waits only for remaps that meet its range. mandy's `REMAP_SPANS` is the same idea, on
     there: standing 5 to 13 ms a frame held behind one lock, streaming up to 192 ms. Should help
     loading and streaming most. If a crash in `Layout::detile` or a texture refresh comes back
     ("reserved, never committed"), this is the first suspect: `VICTORY_RANGE_LOCK=0`.
   - `watch.rs` `page_ask` (`VICTORY_PAGE_ASK`, on): a fault asks `QueryWorkingSetEx` about its one
     page before `VirtualQuery` walks the region (mandy, after KyleS98/VIctory-Neo 0fb1e38).
   In the run, look at: the submitting thread's ms and its waits, the frame while streaming and
   driving, and load time. The card's time should not change from these. That is still the memory
   step above.

   **Run 034543** (that build, Series S street, F3: 17 to 19 fps, the card 50 ms and 86 to 96 %
   busy, VRAM 6.8 of 7.0, 4,584 to 5,983 draws, free RAM 1.3 to 1.6 GB). Sections and the range
   lock were on, with no crash. `left_blocks_line` answered the question: 7 blocks left and 1 was
   given back. The others went from 1 to 40 MB held back up to 64 MB: new texture copies were cut
   from the room the old ones freed. Windows on the card stayed at 1,550 MB, and the title's lists
   took 46 to 47 ms of the card's frame. Render targets: 673 copies, 1,139 MB.
   **Installed, not measured** (`TZ-victory.exe` sha256 4b5db142; the previous build kept beside
   it as `TZ-victory.exe.before-leaving`, sha256 dcd03443): `pool.rs`
   `block_leaves` / `Block::leaving`. A block that `pack_sparse_blocks` sends away has no piece
   cut from it again, and the pool lets it go as soon as it is empty, spares or not (test
   `a_leaving_block_takes_no_piece_and_goes_once_empty`). In the run, look for: `given back`
   climbing toward the blocks that left, `blocks_now` falling, and the windows on the card climbing
   from 1,550 MB with the card's ms falling.

   **Run 035715** (4b5db142, HALF): blocks that left 12, given back 9 (was 1 of 7). Windows on the
   card 1,838 MB (was 1,550), 3,142 MB still due. F3 20 fps, the card 50.7 ms, worst 72 ms (was 109
   to 119). The title's lists still about 47 ms: 300 MB more windows on the card bought nothing
   measurable. Further blocks were refused because free RAM was 0.7 GB (the PC's copies held to
   512 MiB under pressure).
   **Run 040116** (same build, TEXTURE QUALITY LOW, a test): no gain. Texture blocks stayed at 38,
   because copies already on the card are not remade smaller. Windows on the card 1,580 MB of a
   2,959 MB cap. The card 49 to 61 ms, F3 21 fps. The setting went back to HALF.
   **Conclusion, 2026-12-02:** from 1,268 to 1,838 MB of windows on the card, the card stayed at 47
   to 53 ms a frame. Before more memory work, a new PIX capture of the street has to show what the
   card's 47 ms are now (the one of 2026-12-01 had 47.6 of 49 ms in indirect executions reading
   system memory, with about 1 GB of windows on the card).

   **Run 040403** (640x360 DLSS Ultra Performance, a test by the user): 25 fps, the card 40.7 ms,
   but 1,845 draws dropped ("a grid past the host's limits, left out on purpose", 457 to 560 a
   frame in the log), against 181 to 240 at 720. The texture queue said all the time "6,939 MB in
   use … against a line of 4,987 MB … no room, new textures wait". That line counts all of the card
   (windows, targets, DLSS), so from the first minute every new texture went to the PC's memory:
   16,507 of them (1.1 GB), read over the bus, beside 517 MB free in the card's own blocks.
   `draw.rs` 4371-4377 never brings PC copies back while the card is past its line, not even into
   that free part.
   **Installed, not measured** (`TZ-victory.exe` sha256 73b16229; the previous build kept as
   `TZ-victory.exe.before-freepart`, sha256 4b5db142): in the texture pass, a
   texture refused for the line is made whole on the card when it fits in the free part of the
   texture blocks (`resource::free_part_takes`: 64 MiB kept, the widest free range holds it, the
   pass's promises counted) and its slot was sampled in the last 120 frames, before
   `make_small` sends it to the PC's memory. It takes no more of the card, because Windows charges
   those blocks whole. `pool::texture_room` / `texture_widest_free` leave out blocks that are
   leaving. `block_held` answers only for a block still leaving, so a slot the pool gave a new
   block counts as given back (the [64, 64, 14] of run 035715 were such slots). The 5 s line ends
   with "made whole on the card in the free part of its blocks N", and it prints before any block
   has left. In the run, look for that count rising, "in PC memory" on F3 falling (16,507), and the
   card's ms.
   **Run 042454** (73b16229, after a reboot, Series S 720, HALF, the street): the change did what it
   was built for. 6,458 textures were made on the card in the blocks' free part, the free part fell
   from 517 to 51 MB, 11 of 12 blocks that left were given back, and texture blocks went from 38 to
   31. Textures in PC memory 9,877 (0.7 GB, was 16,507 at 360). Windows on the card 1,864 MB, 3,648
   MB due. **The card did not get faster:** the title's lists 54 to 60 ms, F3 20 fps, the card 50 ms
   and 100 % busy, 6,390 draws. "RAM + page file left" was 1.3 GB after the reboot (7.7 to 9.3 before):
   the page file is system-managed and shrank. Dropped draws 659 on F3; the log's "a grid past the
   host's limits, left out on purpose" was 2,922 a frame (read that line before trusting a light view).
   **Conclusion:** neither more windows on the card (1,268 -> 1,876 MB) nor textures out of the PC's
   memory (16,507 -> 9,877) moved the card's 47 to 60 ms. Stop memory changes until a new PIX
   capture of the street says what the card's time is now.
   **PIX, 2026-12-02** (`capture-street.wpix`, the 73b16229 build, Series S 720, HALF, the street;
   `pixtool … save-event-list --counters=*EOP* --counters=PCIe* --counters=*Warp* …`, all
   counters at once fails in PIX's engine). EOP to EOP over one frame: **65.6 ms in replay**
   (89.2 ms on 12-01). Calls that read the PC's memory over the bus (more than 4 KiB): indirect
   executions 665 calls, **19.6 ms** (12-01: 1,819 calls, 36.9 ms), dispatches 269, 3.3 ms (5.1),
   mesh dispatches 204, 3.2 ms (8.1). Bytes read over the bus a frame **81 MB** (186 MB on 12-01).
   Our copies (`CopyBufferRegion` 714, 6.1 ms, 62 MB over the bus; `CopyTextureRegion` 1.4 ms).
   What reads only the card: indirect 2,756 calls 11.0 ms, dispatches 1,595 14.5 ms, mesh 1.8 ms.
   By idle SMs: 14.0 ms of card-only work ran with 80 % or more of the warp slots on idle SMs
   (small dispatches one after another, waiting on each other), 11.5 ms of the bus reads too.
   Largest single calls: two indirect executions of about 2.0 ms and a dispatch of 1.6 ms with
   almost nothing read over the bus. So the memory work **did** cut the card's time (about 23 ms
   in replay), and what is left is roughly a third bus reads (about 26 ms with the copies), a
   third heavy card-only shading, and a third the card standing mostly idle between small passes.
   Looked at more closely, the "idle" third is not barriers: 3,775 calls under 5 µs with idle SMs
   make 1.45 ms; 71 calls of 20 µs or more make 6.6 ms (a dispatch of 1.6 ms, 96 % idle warp slots).
   **Run 050349** (73b16229, `VICTORY_CARD_METER_PIPELINES=1` in the settings file, the street):
   65 to 67 ms by pipeline in about 1,340 bindings a frame. No hot spot: the largest is 2.0 ms
   (`compute 481d8caa494c661c`, a lighting pass, 8x4 threads, sampleCmp shadows, no loops of the
   waterfall kind; its twin `df3aef23e6df0b24` 2.3 ms in other frames), then `mesh fd08d25a…` 2.0,
   `compute 191ecaed…` 1.5, `vertex e732a8b4…` 1.4, the culling `7b2c3c1d…` 1.4, `34fb51b8…` 1.2.
   The 10 largest are 13.2 ms, the 48 largest 27.5 ms; the other ~37 ms are some 1,290 bindings of
   about 29 µs each. A shader-by-shader fix buys a millisecond or two at most.
   The card in that run (Series S 720, HALF), 6,965 MB in use of 7,023: windows 1,964 MB, copies of
   title buffers 896 MB (of a cap of 1,299; 1,216 turned down), render targets with their twins
   1,115 MB (672 copies; none idle, none unmapped, 4 replaced), texture blocks 32 x 64 MB = 2,048 MB
   (345 MB of it free), and about 940 MB of the rest (DLSS, the swap chain, ours). So at 720p the
   targets are 1.1 GB, not the 3.6 GB guessed at 4K: lazy twins or aliasing could give back some
   hundreds of MB at most. Why lazy twins left block artifacts is written at `resource.rs`
   `has_twin`: a twin made late started from stale content (no first copy from the depth texture).
   Not measured yet: whether windows and copies of title buffers hold the same title memory twice.
   **Installed, not measured** (2026-12-02, `TZ-victory.exe` sha256 85fc4f83, the previous kept as
   `TZ-victory.exe.before-scope`, 73b16229; testing only, not for upstream):
   `victory scope`, a second window beside the game. The game writes its newest log line of each
   kind (tables under their heading) once a second to `%LOCALAPPDATA%\victory\scope\<pid>.txt`
   (`victory_core::scope`, a fmt layer beside the file's, on whenever the log goes to a file,
   `VICTORY_SCOPE=0` off). `TZ-victory.exe scope [memory|time|all] [--find words] [--once]` shows it
   live; `--set pipelines=1` writes `<pid>.cmd`, which `victory_gpu::scope` reads once a second, and
   `cardmeter::pipelines()` measures the card's time by pipeline while it is set (no restart);
   `--save` keeps a copy. A subcommand, not a new crate: a new crate changes `Cargo.lock`, which
   is hashed into `VICTORY_TRANSLATOR` and would set every shader aside. New in the log every 10 s
   (`shadow.rs` `twice_census` / `twice_line`): "title memory on the card twice": card copies of
   buffers and windows, the title memory each lies over, what both hold, and the bytes of windows
   in the PC's memory that a buffer's card copy already holds.
   **Run 16588** (pid, 85fc4f83, the street, 2 minutes, the scope's feed): buffers and windows do
   **not** hold the same memory much: 3,462 card copies of buffers 702 MB, 373 windows on the card
   2,268 MB, **41 MB** both hold, 32 MB of the PC's windows already in a buffer's card copy. But the
   windows hold **480 MB twice among themselves** (2,268 MB over 1,788 MB of title memory: a
   window is its 4 MiB cell and 2 MiB of the next). That is the room to win next, without `grow`
   (taken back for its artifacts): windows on the card placed in shared heaps at their title
   offset, so two windows over the same bytes are the same card memory.
   **Tests, 2026-12-02 05:10 to 05:15:** every GPU test that copies on the card failed and the test
   process crashed (0xc0000409). The NVIDIA driver logged event 153 nine times in those minutes.
   `host::upq::tests::uploads_preserve_bytes_and_reuse_only_after_drawing` fails the same way on
   the committed tree (2f183eb3, a worktree), so the driver is in a bad state, not this change.
   Reboot, then run `cargo test -p victory-gpu --lib` again before trusting a GPU result. Pool,
   HLE and app tests pass; clippy is clean both ways.

   **Installed, not tried in game (2026-12-02, `TZ-victory.exe` sha256 73885c4a; the previous kept as
   `TZ-victory.exe.before-trainer`, 85fc4f83): the INS trainer.**
   Ported from ProjectLeonida/mandy (GPL-3.0, credited in each file). Not a speed-up: the frame is unchanged
   unless the menu is open or something is asked. `victory-loader` `game_actions.rs` (19 byte-pattern sites:
   the cheat update's call, the deferred-call queue, the cheat table, wanted level, clock, weather) and
   `natives.rs` (natives found by their handlers' shape); against the user's executable all 19 sites and the
   natives were found (`the_retail_executable_has_every_site`, `VICTORY_GAME_DIR`). `victory-hle` `trainer.rs`:
   the title's cheat update call goes through `frame_hook`, which hands the title's deferred queue a closure
   when the menu asked something; the work runs on the title's thread (god mode by SET_ENTITY_INVINCIBLE,
   kept up every 60 updates; wanted level by the title's setter; heal and the nine vehicle cheats by the
   title's own cheats; hour, clock stop, weather by the title's functions; lift by SET_ENTITY_COORDS).
   `victory-gpu` `trainer.rs` (the queue and the numbers shared) and `host/trainer.rs` (the menu, top-left,
   drawn after F1's; INS, arrows or numpad, Enter, Backspace). While it is open the title gets no keyboard
   (`gameinput.rs` `keys`, `mnk.rs`). On by default; `VICTORY_TRAINER=0` leaves the title's code untouched.
   mandy kept its own copy off until it was seen to work; this has not been tried in the title yet. If a run
   crashes in the cheat update or the deferred queue, try `VICTORY_TRAINER=0` first. A panic in our work stops
   the trainer (`BROKEN`), not the game.

   **Research (2026-12-02), the forks the user named.** No Windows fork reaches 30 fps on an 8 GB card.
   foxhound: a steady 30 (median 33.3 ms) on a 12 GB RTX 4070 SUPER, the card idle a third of the time
   and the submitting thread the limit. Leila: RTX 2060 SUPER 8 GB, 8 to 15 fps. ReVIctory: 25 to 30 fps
   on a 16 GB RX 9070 XT. mandy: 16 to 18 fps on a 16 GB 4060 Ti. NVIctory: 5 to 6 fps. VIctory-xmem's
   lead is a patched Linux RADV driver mapping title memory straight into the GPU; not portable to
   Windows on Turing. Already in our tree from them: mandy's `INDEX_HEAP_SPANS` (our dense
   `HeapRanges`) and the write-combined copy-back rule (`VICTORY_WC_NO_BACK` / `WC_PIECES`). Not ported
   yet: mandy's `LEONIDA_BATCH_HEAP_READS` (indirect batch level 4; -2.1 ms a frame median, the card
   3.7 % less busy). It needs a per-shader store analysis (`pipeline::stores_bound`,
   `Translated::stores_past_views`) that we lack. All six repositories are GPL-3.0; credit the source in
   the doc comment of anything ported.
3. **Where the rest of the card goes.** About 3.6 GB is neither texture copies nor buffer copies: the
   title's render targets at 4K, DLSS's buffers, depth twins, our staging. Add a release log line that
   sums them by kind (`resource::targets_census` is a start) before changing any of them. Upstream saved
   0.7 GB on targets; our levers for it (`VICTORY_LAZY_TWINS`, `VICTORY_ALIAS_TARGETS`) left block
   artifacts, so understand why first.
4. **Then the windows.** Once there is room, check that the most-asked windows reach the card
   (`card_late_windows`) and that the card's time falls with each 100 MB moved.

The PC side: the test machine's page file is small (RAM + page file left 1.1 to 2.9 GB). A larger page
file (32,768 MB initial, 49,152 MB at most) is a Windows setting the user may still make; it is not a
graphics setting. Say so once, do not depend on it.

### Continue here (2026-12-01 night)

The refresh copy has been measured. Do not spend the next change on sharing overlapping windows, and do
not add another cache in front of `VirtualQuery`. Both were tried against the numbers below.

What the time is: one title heap, `0xb10000+0xae00000` (174 MB, mapped). It is refreshed about **14
times a frame**, and that is **3.5 to 4.5 ms** of the **8 to 11 ms** "copying on the threads"
(`copied from` for that address, runs 212905 and 215425). `copied from`'s "MB/frame" for it is the span
times how often it was asked (about 2.5 GB), not bytes moved. Bytes actually read are the line "refresh
reads of title memory per frame": **40 to 88 MB**, of which about a fifth is the same addresses read
again for another copy in that frame. Sharing that fifth is about **2 ms**. Not the next change.

`watch.rs` `remember_view` remembers a mapped region of 1 MB or more so a later refresh does not
`VirtualQuery` the whole mapping. Run 215425, same spot, after that change: the heap is still **14
times** and **3.5 to 4.5 ms**. The query was not the cost. Leave the remember in; do not build on it.

Next change: find why that one span is refreshed about 14 times a frame (once a submission), and what
inside `Shadow::update` / `watch::writes` / `guard` those 3.5 to 4.5 ms are. The same seconds say the
kernel was asked about **1.1 to 1.2 GB** to find about **1,800 to 2,500** pages of 4 KiB written
("asking about title memory per frame", 2.2 to 3.0 ms), and **530 to 600** blocks were made read-only
(12 to 18 ms changing protections and 16 to 20 ms waiting for the guards' lock, all threads). Those
guards run inside the refresh. `VICTORY_PAGE_PARTS` is already on, and nothing was "copied whole" for
lack of a write watch (0 MB on that line). A finer guard than 64 KiB was already rejected: it cost more
than the copies it saved (`watch.rs`, `PAGE`).

Why 14 times: once a submission. Every submission's lists read the heap, and each must see what the title
wrote before it, so the refresh is not one to skip. The heap is a physical-page view: no write watch, so
`watch::writes` walks its 64 KiB blocks, gives back those a write fault opened and makes them read-only
again; `copy_stale` copies them (`shadow.rs` `update_free`, or `update_free_gaps` around ranges shaders
write). The 530 to 600 blocks made read-only a frame at about 25 to 30 µs each (12 to 18 ms over them) fit
about 40 blocks written and guarded again per refresh, which the title writes again and faults open: a
ping-pong. `VICTORY_GUARD_HOT` (`watch.rs` `hot`) is made for it: a block written again within that time of
its last rest stays open and is copied at every refresh, with no change of protection and no fault (about
40 x 64 KiB = 2.6 MB a refresh, some 2 ms a frame of copying against the protections).

Measuring it (2026-12-01 night): the diagnostics line "refreshes of spans of 64 MB and more per frame"
(`shadow.rs` `BIG_REFRESHES`, both paths) splits those refreshes into asking and guarding again
(`watch::writes`), copying, pages found written and MB copied. The run uses
`VICTORY_AB=20,VICTORY_GUARD_HOT` (in the settings file; diagnostics builds only): 20 s with it off, 20 s on
(50 ms), in turn, standing still, so one run compares both in the same spot. `VICTORY_FAULT_UNLOCKED`
stays off. Compare the phases' frame times, the line above, "asking about title memory per frame" and
the submitting thread; watch for a crash ("writing to a guarded page").

Measured (run 221045, diagnostics, standing in the spot, 10 phases of 20 s): no crash with
`VICTORY_GUARD_HOT=50` alone, and **no gain**: the phases' frame times follow the draw count (4,167 to 8,600
draws, people and cars move even standing still), and in the matched phases 9 (hot, 4,794 draws, 46.8 ms)
and 10 (off, 4,868 draws, 47.3 ms) the lines below were in the same ranges. Left off; the A/B line is out of
the settings file. Inside the refreshes of spans of 64 MB and more (the heap, 3.6 to 11.6 a frame in these
seconds): **1.0 to 2.6 ms asking and guarding again** and **1.6 to 3.4 ms copying** 13 to 23 MB, with 9,000
to 28,000 written 64 KiB pages a frame weighed by their epochs. The copy is `take`: `copy_mapped` reads each
page into a buffer (so pages the title has unmapped read as zeros), then `word_runs_and_update_avx2`
compares and updates 32 bytes at a time in one pass: about 7 GB/s through three streams, near what this
design allows. Not the next change either.

What is left large, all threads: **13 to 35 ms waiting for the guards' lock** and **7 to 18 ms changing
protections** ("asking about title memory per frame"). The refresh workers run in parallel
(`wide_each_scoped`) and each takes the guards' lock (`watch.rs` `guards()`) to make its blocks read-only
again; the fault path does not take it (`settle`). Next: find who holds that lock and for how long (time
spent holding it per caller: `watch::writes`, `guard`, `protect`, the sweep), and whether the re-guarding
can be done outside it (gather the blocks under the lock, change protections after, as faults already
settle later). Then the heaps' records (step 3).

Also from run 221045: with `VICTORY_GUARD_HOT=50` the blocks made read-only went **up** (550 to 890 a second
against 250 to 590 off): blocks kept open longer were guarded again later all the same. Not a lever.

Done (2026-12-01 night, not measured yet): `descriptor.rs` `sync_in_place` (`VICTORY_SYNC_IN_PLACE`) is **on
by default**. The heaps' records were read through the kernel into a copy of each changed page, then compared:
two passes over 420 to 640 pages a frame (10 to 17 ms a frame on the round's thread, which the submitting
thread waits for, up to 5.6 ms). In place, each record is read where it is with the fault-safe copy
(`safecopy`, on by default) and compared as it is read. Ported from Belobug/VIctory-Belobug-AMD 15ab94e, on by
default there since 8822ed4. `VICTORY_SYNC_IN_PLACE=0` goes back. Check in the next run: "the heaps' records
read where they are" line, "descriptor records the title copied" (reading and comparing, was 4.6 ms), and
"waiting for the heaps' records" in the submitting thread's line.

Correction: `victory play` already sets `VICTORY_SYNC_IN_PLACE=1` (`apps/victory/src/play.rs`, with
`VICTORY_JOIN_PARTS=8`, `VICTORY_RELAY=2`, `VICTORY_THIN=1` and the rest; the log's first line, "switches:",
lists every one a start had). The new default only changes starts made another way; on the test machine it
changed nothing, and the lower wait below was the scene. Check that line before taking a default for a gain.
Release run 222612, the spot: the submitting thread's wait for the heaps' records 1.2 to 3.8 ms; 463 pages a
frame read in place, none failed. The card 35 to 44 ms, the
submitting thread 42 to 50 ms (refreshes 14 to 19 ms): the CPU side is now the limit. F3: 20 fps, the card
40.1 ms and 82 % busy, VRAM 6.4 of 7.0 GB, RAM 30.6 of 31 GB with 0.5 GB free.

**Tried and taken back (2026-12-01 night): the guards' protection changes outside the lock.** The design:
`guard` hands each run to a `protect_run` that, under the lock, sets `PROTECTED`, notes the run in
`Guards::protected` (not clean) and marks it in a new `INFLIGHT` bit set; lets the lock go; calls
`VirtualProtect`; clears `INFLIGHT`; takes the lock again and notes clean only the blocks still noted, still
`PROTECTED`, and with no `BESIDE`, `OPENING` or `TOLD`. `unguard` and `title_memory_unmapping` waited for a
block's `INFLIGHT` bit before giving it back, so their change landed after ours; an asker that met an
`INFLIGHT` block in `guard` told it as written and set `BESIDE` on it, so the protecting thread would not note
it clean. Why each part is needed: noted only after, the locked fault path (`open` looks in
`Guards::protected`) would find nothing to open and give the fault to Windows (a crash); without the
`BESIDE` mark, an asker between the protecting thread's asking and its change landing, then a write, then
the change, then "clean", lost that write. Even with all of that, the stress tests
`no_write_is_lost_when_faults_take_no_lock`, `no_write_to_views_is_lost_between_askers` and
`no_write_to_resting_views_is_lost_between_askers` lost a write in about half of eight runs (with
`VICTORY_GUARD_OUTSIDE=0`, the old way, eight of eight passed but for the unrelated, already flaky
`ask_rest_falls_back_per_piece_when_touching_unwatched_neighbour`). At least one more interleaving is not
covered; the change was taken out whole. Start again from those three tests: run them 20 times in a loop
before believing a fix.

**Second session (2026-12-02): dropped for good, and why.** The attempt was put back and the interleavings
traced again. `writes_with` answers from the journal without taking the range (`ahead`, `owned`,
`published`), and `cover` / `protect_alias` take a block in `Guards::protected` for read-only, so a block
noted before its change lands is believed protected on more paths than `guard`'s loop. More to the point:
`VirtualProtect` takes the process's address-space lock in the kernel, exclusively, for every call (and
sends a flush of the translation caches to every core). The refreshes' protection changes are serialized
there whatever our lock does; moving them out of the guards' lock would turn most of those 13 to 35 ms of
waiting for our lock into waiting for the kernel's, at the risk of lost writes. The lever is **fewer
changes of protection** (530 to 600 blocks made read-only a frame, each written again, faulted open and made
read-only again), not where they are made. `VICTORY_GUARD_HOT` (longer rests) made more of them, not fewer
(run 221045). An idea not tried: blocks found written at most refreshes of a span stay open as "always
written" and are copied at every refresh (some 2.6 MB of `take` a refresh against two protection changes
and a fault a block), looked at again a few times a second; it needs the same stress tests.

**Done (2026-12-02): `VICTORY_GUARD_HOT` on by default at 200 ms** (`watch.rs` `hot`; `0` turns it off).
That is the idea above: the keep already existed. Why 50 ms did not help in run 221045: most blocks are
written once a frame, and a frame took 50 to 60 ms, so at 50 ms a block was often guarded again before its
next write. The test `faults_of_blocks_written_again_and_again` (ignored, a measurement: a view of 16 blocks,
asked every 3 ms with the 3 ms rest) gives, for writes once every 50 ms, 464 of 480 faulting with no keep,
320 with 50 ms and **112 with 200 ms**; for writes every millisecond 1,013 of 4,224 and 128 with 50 ms. A
resting block is copied at every refresh instead (the refreshes' copying goes up a little). The stress tests
never set a keep; `writes_to_views_are_not_lost` takes one now, and `no_write_to_hot_views_is_lost_between_askers`
runs the 3 ms rest with 200 ms, one view and three, faults with and without the lock: all eleven
`many_askers_tests` passed 20 runs of 20. (Its first runs failed only the closing count "the bits answered
none", which a hot keep makes true without anything lost; that count is left out when there is a keep.)
**Taken back the same day.** In play (release run 232042) the refreshes went from 14 to 19 ms a frame to 26
to 30 and the submitting thread from 42 to 50 to 63 to 65 ms: a resting block of the title's busiest memory
is copied at every refresh, and the test above (one word written a block) did not show what that costs when
the title rewrites whole blocks. `hot` is off by default again; the A/B phase uses 200 ms. Kept: the test's
`hot` parameter and `no_write_to_hot_views_is_lost_between_askers` (with a keep nothing is lost), and the
measurement. Fewer protections that cost more copying is no gain here.

1. **The fixed spot, measured.** Release log 211541, F3 in that spot: **19 fps**, the card **48.8 ms**
   and 94% busy, the panel **51.8 ms** (worst 118), VRAM 5.9 of 6.5 GB, RAM 29.8 of 31 with **1.3 GB
   free**, 5,997 draws, 159 dropped, shaders ready, HALF, 640x360 DLSS Ultra Performance. The log's
   `cardmeter` was **52.7 ms** and the submitting thread **41.4 ms**, of which refreshes were **16.0 ms**
   (6,976 refreshes, 5,675 of them copying nothing). That build is release, so it has no "copying on the
   threads" split. Diagnostics run 212905, same spot: submitting thread about **39 ms**, card about
   **39 to 41 ms** (one second at 58), copying on the threads **9.3 to 10.8 ms**. Run 215425, after
   `remember_view`: copying **7.6 to 9.7 ms**, card **34 to 44 ms** in the seconds read. Treat the spot
   as this street; do not mix in a walking run.
2. **Refresh copying, measured, as in "Continue here".** The overlap line and `remember_view` are in the
   tree and not committed. The diagnostics exe from 22:53 is the one that was measured in run 215425.
3. **The CPU: the heaps' records, 10 to 17 ms a frame on their thread**, which the submitting thread waits for
   (up to 5.6 ms) ("descriptor records the title copied into its heap", diagnostics: 474,000 to 548,000 slots
   looked at a frame over 420 to 640 changed heap pages; 2.7 ms asking, 4.6 reading and comparing, 2.8 making).
   A changed page makes every slot on it looked at; looking only at the slots whose 32 bytes changed (compare
   the page with the last copy of it first) could cut most of it. `descriptor.rs` `sync_heaps`.
4. **The guards.** Still the line "asking about title memory per frame". Tonight, in the same spot:
   **530 to 600** blocks made read-only a frame, **12 to 18 ms** changing protections and **16 to 20 ms**
   waiting for the guards' lock, all threads. Earlier in the day it was 602 blocks, 19.4 ms and 24.3 ms.
   The fault path is already lock-free (`watch.rs` `settle`). Do not turn on `VICTORY_GUARD_HOT` blindly:
   with `VICTORY_FAULT_UNLOCKED=1` it killed the title (`docs/linux-proton.md`). Try `VICTORY_GUARD_HOT=50`
   alone in a diagnostics run, watch for crashes, and compare protection changes and refresh copying.
   Do this after the heap refresh in "Continue here", not instead of it: the guards run inside that refresh.
5. **The card: the windows still in PC memory.** 1,115 MB of windows on the card of a 2,670 MB cap at HALF;
   the card is full (6.4 of 7.0 GB): texture copies about 2.4 GB, copies of title memory about 2 GB, targets
   and the rest about 2.2 GB. Try TEXTURE QUALITY LOW (gives the windows 41 % of the budget) and see whether the
   card's time falls; then render-target memory (`resource::targets_census`, upstream's 0.7 GB).
6. **Dropped draws.** With SHADER WAIT SMOOTH, draws whose pipeline is still being made are left out (95 to
   1,700 a frame). Read `drop_line` in the street: what is left after the shaders are made is the real
   problem. If brief dark frames show when entering new places, a screen pass waited out its 200 ms
   (`pipeline/make.rs` `default_waits`); raise it before going back to COMPLETE.
7. **When upstream publishes its texture and video memory rework**, compare it with `full_in_pc`,
   `Quality` and `line_for_with` and keep what measures better; merge as "Keeping up with upstream" says.
8. **More translator patterns** like the waterfall loop: the heaviest shaders' DXIL (`tests/dump.rs`).

(Done: `native.rs`'s `loose_metadata_reads_version_0x403` is back, built from synthetic bytes, by upstream.)

## Keeping up with upstream

This repository's history starts at one commit, so git does not know upstream as an ancestor. The base of
that commit is upstream `47f453b3` (2026-11-30). Since then it has been merged up to `5fabb46e`
(2026-12-01). For the next merge, add upstream as a remote, then
`git diff 5fabb46e <new upstream> -- . ':!README.md' ':!CLAUDE.md' > up.patch` and `git apply -3 up.patch`.
Leave out `host/menu.rs`, `host/panel.rs` and `host/font.rs` from any change that is only upstream's look
for the menu (its PR 4634, `3bde4923`): this fork keeps `host/ui.rs`. Then bring each new setting over into
our menu by hand. Upstream's README F1 guide describes its release builds, some of whose code (pages,
PRESETS, VIDEO MEMORY LIMIT, the texture rework) is not in its published source.

## Settings used on the test machine

In `%LOCALAPPDATA%\victory\victory-settings.txt` (the F1 menu's file, applied over the launcher's at every
start), at the end of 2026-12-01: the old memory switches taken out by the first start's question (kept as
`victory-settings.txt.before-v1`); `VICTORY_GROUP_WAITS=all`, `VICTORY_MENU_S_RES=360` (640x360, DLSS Ultra
Performance), `VICTORY_MENU_FRAMEGEN=0`, `VICTORY_TEXTURE_QUALITY=half`. Everything else from the code's
defaults on an 8 GB card: windows to the card late (not sized to what is asked for: `VICTORY_WINDOW_GROW` is
off again), textures whole in PC memory when the card is full, SHADER WAIT SMOOTH, renderer port 1 off,
resident later. **2026-12-02, a looks-off trial:** `play.rs` stays at 0.6 / 2 / 0.5, so deleting
the three detail lines restores the street distances. **Run 073057** (sha c861f08a, 98 m, cull 16,
bias 4, cap off): 18.4 fps, the frame 54 ms, 4,739 draws, the card's lists 40 to 48 ms.
**Installed 08:39, sha256 5bbe643d:** the settings file asks for scale 0.001 (51 m), cull 64 and
vehicle bias 8. The draw cap was tried at 1000 (run 072636), left the world flashing, and stays
unset. Do not set it again. **Run 074124** (sha 5bbe643d, the user in game, F3): 23 fps, 43.4 ms,
worst 53 ms, the card 43.4 ms and 100% busy, 2,317 draws (title bar 2,615), VRAM 6.6 of 6.9.
The log patched 0.001 (51 m), cull 64, bias 8. **Installed 08:49, sha256 56cebf6d.** Run 074955 (15 m, cull 256, bias 16): the card's lists
33.3 to 34.6 ms, the frame 41 to 49 ms, 20 to 24 fps, 2,554 then 4,003 draws. Preparing the
frame was 24 to 25 ms, so the frame stayed over 33 ms while the card sat on the line.
**Run 075611** (same exe, 5 m, cull 256, bias 16, standing after the load): 22 to 24 fps,
the frame 42 to 46 ms, about 2,800 draws. The card's lists stayed in the low 30s and the
submitting thread was 27 to 28 ms (refreshes 8, copies in the card's memory 5, the write
watch 3). Same frame as 15 m, so 5 m is not a step. Do not go below 15 m again.
**Run 081656** (80 m, cull 4, bias 2, `VICTORY_SUBMIT_SPLIT=1`): the street 23 to 27 fps,
the frame 36 to 44 ms, about 2,200 draws. A lighter view in the same minute was 41 fps,
24 ms, 606 draws. The sending thread worked 6 ms and the preparing thread waited 0.1 ms
for it, so the split is doing its job. The settings file asks for 80 m, small-object cull 4 and
vehicle bias 2. One distance covers buildings and cars, so 80 m brings the street back
with the traffic. Cull 256 was hiding people (higher culls small objects sooner). Bias 16
was the cheapest car model; 2 keeps a recognisable one. `0` on the bias line is the
title's own model.
**Same start, `VICTORY_SUBMIT_SPLIT=1`** (already in the installed exe, off until the
line is set). One thread was preparing a submission and then sending it. The send is
the lists that copy up to the card, the wait for the heaps' records and the lists
going to the queue: about 7 ms after the submission was prepared, which the next
submission does not need (`host.rs` `split_send`). A second thread sends while the
next one is prepared. Delete the line, or set it to `0`, and one thread does both
again. If the title crashes or a draw reads the wrong bytes, this line is the first
to take out. The log says "submissions are sent by a thread of their own" when it
is on. This start also has the 80 m driving trial, so a slower frame is that
distance until a run with the split alone says otherwise.

**Run 081656 read again, second by second (2026-12-02 09:25, sha f582a31b, the same settings).**
The 23 to 27 fps above was its first two minutes (08:18 to 08:19Z: the card's lists 22 to 35 ms,
preparing 14 to 26 ms, the frame 25 to 40 ms). From 08:20Z to the end the frame was 46 to 58 ms.
In every one of those seconds the card's lists took 40 to 52 ms, 214 to 320 lists. Preparing was 23 to
33 ms, refreshes 9 to 12 ms of it. "After the sending" was 11 to 24 ms, and that is the submitting thread
waiting for the card: settles for "lists in the air", 12 to 23 ms, the same seconds. So in this
run **the card is the limit, not the CPU.** The frame follows the card's ms plus 3 to 8. A cut in
preparing would only lengthen that wait until the card is under about 28 ms. In the light seconds
(08:18:47Z: the card 23.9 ms, 186 lists) the frame was 26 ms with preparing 15.7 ms, so the CPU side
already allows more than 30 fps there. The log stops at 08:21:52Z with no error line. The card was 60 to
73 ms and the frame 72 to 77 ms in the last three seconds, and the process was gone by 09:23 local.
Nothing was changed after this reading. **Next:** in the same street, standing, run
`TZ-victory.exe scope --set pipelines=1` for 20 s, then `--set pipelines=0`. That gives "card time by
pipeline" for the 40 to 50 ms seconds at about 2,400 indirect executions. Run 050349 was the 6,000-draw
street, so it does not answer this. Pick the card-side cut from that. The CPU work (refreshes, the copy-back)
comes after the card is under 30 ms.

Walk the look back one step at a time, in this order, then restart:

| Step | `VICTORY_LOD_SCALE` | `VICTORY_LOD_METRES` | `VICTORY_SMALL_CULL` | `VICTORY_VEHICLE_LOD_BIAS` | What it measured |
|---|---|---|---|---|---|
| now | 0.001 | 80 | 4 | 2 | run 081656, with `VICTORY_SUBMIT_SPLIT=1`: street 23 to 27 fps, frame 36 to 44 ms, about 2,200 draws; a lighter view 41 fps, 24 ms, 606 draws |
| 1 | 0.001 | 15 | 256 | 16 | card 33 to 35 ms, frame 41 to 49 ms, 20 to 24 fps; 5 m was the same |
| 2 | 0.001 | delete the line | 64 | 8 | 51 m: 23 fps, card 43 ms, about 2,300 draws |
| 3 | 0.05 | delete the line | 16 | 4 | 98 m: 18 fps, card 40 to 48 ms, about 4,700 draws |
| launcher | delete all four | | | | `play.rs` puts back 0.6 (620 m), cull 2, bias 0.5 |

`0` or `off` on a line uses the title's own value for that one (1,000 m, cull 1, bias 0).
Do not set `VICTORY_DRAW_CAP`. It left the world flashing (run 072636).

**Pass cuts (2026-12-02 09:45, installed `TZ-victory.exe` sha256 13d636ee; the previous kept as
`TZ-victory.exe.before-cuts`, f582a31b; the settings file before them as
`victory-settings.txt.before-cuts`). Not measured yet.** Run 081656 said the card is the limit
(40 to 52 ms a second in the street). `pipeline/make.rs` `CUTS`: whole kinds of the title's passes
left out, each on its own line, matched by the program names in the shaders' containers in any
stage. `=1` cuts it. Deleted, or `0`, runs it again. The same on every card and setting. The
log says "passes cut for frame rate: …" at the first pipeline, and their draws count as "left
out on purpose". The names came from the pipeline book against run 16588's largest pipelines.
At the 6,000-draw street, the vehicles were 3.2 + 2.8 + 1.3 ms and are not cut.

| Line | What it leaves out (by name) | What should show | Largest seen (run 16588) |
|---|---|---|---|
| `VICTORY_CUT_SHADOWS=1` | `*CascadeShadows*` (every shadow caster's draw), `CS_ShadowRenderTiledCascades*` | no sun shadows, or stale ones, or all dark | 1.15 + 0.91 + 0.45 + 0.39 ms, and the casters' draws |
| `VICTORY_CUT_GI=1` | `CS_ScreenProbes_*`, `CS_FinalGather*` | flat or darker bounced light, maybe a colour cast | 1.25 + 0.58 + 0.51 ms |
| `VICTORY_CUT_VOLUMES=1` | `CS_Cloud*`, `*Raymarch*` (volumes, raymarched local lights) | no clouds or light shafts, darker street lights | 0.29 ms and up |
| `VICTORY_CUT_FOLIAGE=1` | `*PropFoliage*` | no trees, bushes or grass props (they still collide) | 1.08 + 0.54 + 0.41 ms |
| `VICTORY_CUT_GATHER=0` | `CS_Gather_Classified*` | off in the file: may be the main lighting and turn the picture dark | 2.0 + 1.18 + 0.85 + 0.61 ms |

In the first run: the card meter's ms, the street's fps and draws against run 081656 (the card
40 to 52 ms, the frame 46 to 58). If the picture is black or unplayable, set `VICTORY_CUT_SHADOWS=0`
first, then `VICTORY_CUT_GI=0`. Walk-back order once 30 holds: `FOLIAGE`, `VOLUMES`, `GI`, `SHADOWS`,
one a restart. Write each line's fps beside it in this table.
**Run 083513** (13d636ee, the four cuts on, `GATHER=0`, the street at night, the user in game): F3 32 fps,
31.6 ms, worst 54, the card 31.3 ms and 99 % busy, 1,541 draws (title bar 1,674), VRAM 6.6 of 6.8,
"STEADY 30". The log's card lists 28 to 31 ms (was 40 to 52 in run 081656), the frame 34 to 35 ms.
**30 was reached, and the picture was almost black:** lit windows, lamps and car lights only. The
first suspect is `CUT_SHADOWS`: `CS_ShadowRenderTiledCascades` likely makes the screen's shadow
mask, and left out it reads as all in shadow. It was night in game, so check at noon (trainer:
INS, Time, Noon) before blaming a cut. Next restart: `VICTORY_CUT_SHADOWS=0`, the others kept.
Write down the fps and whether the picture comes back.
At noon (trainer, logged "Time 12:54") the picture stayed black with the four cuts on. **Run 083814**
was meant to have `CUT_SHADOWS=0`, but the settings file still said `=1` (unchanged since 09:34),
and the log listed all four cuts. So it is the same setup in a heavier view: F3 27 fps, 37.2 ms,
the card 37.2 ms and 100 % busy, 1,862 draws; the log's card lists 21 to 29 ms. Still dark. Edit
the settings file only with the game closed, and check the log's "passes cut for frame rate" line.
**Run 084040** (`CUT_SHADOWS=0`, GI, VOLUMES and FOLIAGE cut; the log listed those three): F3 26 fps,
37.8 ms, worst 61, the card 37.8 ms and 100 % busy, 2,180 draws; the log's card lists 41 to 44 ms
(28 to 31 with shadows cut in run 083513). Still dark at noon (trainer "Time 12:17"), the sky black.
**So the shadow cut is worth about 11 to 13 ms of the card, and it is not what blacks the picture.**
A black sky at noon points at `CUT_VOLUMES` (`CS_Cloud*`, the sky's scattering). Next start:
`CUT_SHADOWS=1` again, `CUT_VOLUMES=0`, GI and FOLIAGE still cut. If still dark, then `CUT_GI=0`.
**Run 084510** (pid 25096; SHADOWS, GI and FOLIAGE cut, `VOLUMES=0`, the street): F3 **30 fps**, STEADY 30,
the card 33.8 ms, worst 39, 1,443 draws. The sky and the light came back, so **`CUT_VOLUMES` was what
blacked the picture**; keep it at 0. The ground and the shade stay dark (likely `CUT_GI`) and foliage left
shows as a dithered pattern. The card meter: 28 to 32 ms in the title's lists. `scope --set pipelines=1`
(08:47:59 to 08:48:29Z): **27.4 to 34.4 ms in about 850 bindings, nothing large left**. The largest are
`VS_TileGridDefaultPass` / `PS_CompositeIndirectDrawBlend` 1.3 ms, `CS_ShadowTileBalanceRTCost` (the
culling `7b2c3c1d`) 1.2, `MS_VS_TransformLit` / `PS_TexturedDeferred` 0.9, `VS_TiledLighting` /
`TL_PS_..._TERRAIN_GLINTS` 0.5, `CS_Gather_Classified_0` 0.45, `CS_WriteRasterClassificationResults`
0.43, `MS_VS_TransformSkinD` (people) 0.43; the rest under 0.35 ms each. Another cut by name buys about
a millisecond; the card's time now follows the number of bindings (the draws), as in run 050349.
Then the user changed the F1 preset to ULTRA PERFORMANCE (Series S 960x540, DLSS Performance, TEXTURE
QUALITY LOW, output 1080 to 1440) and restarted (run 084837, pid 5048): not the standard spot's settings,
so compare it only with itself.
**Look put back (2026-12-02, the user's call after run 084837: "unplayable").** The settings file before it is
`victory-settings.txt.before-lookback`. Deleted: the five `VICTORY_CUT_*` lines, `VICTORY_LOD_METRES` and
`VICTORY_SUBMIT_SPLIT`. `VICTORY_LOD_SCALE`, `VICTORY_SMALL_CULL` and `VICTORY_VEHICLE_LOD_BIAS` are `0`
(the title's own 1,000 m, cull 1, bias 0, as on GitHub main, which had no detail patches; deleting them
would bring back `play.rs`'s 0.6 / 2 / 0.5). Kept as the user set them: Series S 1280x720 to 1080, DLSS
Quality, `VICTORY_HW_RT=1` (hardware ray tracing, new), frame generation off, TEXTURE QUALITY LOW. The
installed exe is unchanged (13d636ee); the cuts and detail switches stay in the code, off.
**Run 085522** (pid 16224, the look put back, `VICTORY_HW_RT=1`, LOW): **8.5 fps**, 117.7 ms a frame, the
card's lists 75 to 101 ms, 6,050 draws. The texture queue: 7,826 MB counted against a budget of about
7,060 (hardware RT's BLAS 385 MB live of a 708 MB budget). Then **the device was removed** at 08:57:08Z
(0x887A0005, "suspended", no breadcrumbs, nothing of ours on the card), about 1.5 minutes in. Run 084837 /
085031 (hardware RT with the cuts on) did not crash and was 27 fps. First suspect: hardware RT on an 8 GB
card with the full look (memory past the budget, frames near 100 ms).

### The memory ledger (2026-12-02, installed, not measured yet)

The user's call after run 085522: our layer, not the hardware, takes the memory (private bytes 8.4 to
24.6 GB in a minute, the PC 16.4 to 1.1 GB free, the card past its budget). Plan: one owner of memory,
`crates/victory-gpu/src/budget.rs`, in steps: (1) the ledger, which changes nothing; (2) one budget from
the card's and the PC's size, split by priority (what draws read every frame, targets, textures, RT, the
rest), the same rule on 8 to 32 GB cards; (3) the old rules (texture line, windows' cap, PC room,
pressure, BLAS budget, packing) move onto it one holder at a time, one settings line each; (4) measure
in-place title memory (`inplace.rs`, `VICTORY_INPLACE_VIEW` / `VICTORY_INPLACE=3`, off and never run in
game) against the 5.2 GB of host copies of title memory.

Step 1's ledger is in `TZ-victory.exe.before-titleused` (sha256 9b6ccd1b; the previous kept as `TZ-victory.exe.before-ledger`, 13d636ee). The live exe is step 2. Every 5 s a `memory ledger:` line names the card's use (texture
blocks and what textures hold in them, windows, copies of title buffers and twins, render targets at the
last 30 s census, RT structures, and what is left without a name), the PC memory the card's driver holds
(host copies of title memory, texture copies, staging, without a name), the process's private bytes (the
title's own at the last minute's walk, the driver's shared memory, shaders, without a name) and the PC's
free memory and commit left. A negative "without a name" means a part is counted twice or a census is
old. `VICTORY_LEDGER=0` leaves it out. New accessors only: `pool::texture_block_bytes`,
`hwrt::structure_bytes`, `shadow::card_copy_bytes`, `resource::TARGET_BYTES`, `procmem::TITLE_BYTES`.
In the first run: read the ledger right after loading and a minute later, and see which part takes the
16 GB of growth.
**Run 091752** (pid 23652, the ledger build, the look back, HW RT on then off by the user). The ledger,
loading and a minute later:

| | 09:18:02 | 09:18:27 | 09:19:25 |
|---|---|---|---|
| the card | 850 of 7,219 | 2,435 | 7,077 of 6,988 (texture blocks 1,792 with 1,050 held, windows 2,278, buffer copies 889, targets 1,132, unnamed 985) |
| PC memory the driver holds | 718 | 885 | 7,599 (host copies of title memory 6,147, texture copies 1,412, staging 40) |
| process private | 8,109 | 10,711 | 25,007 (title's own 3,232, the driver's shared 7,599, shaders 332, **unnamed 13,842**) |
| PC free | 17,697 | 17,316 | 2,072 (commit left 5,743) |

So in 60 s after the world loads: +5.9 GB of host copies of title memory, +1.4 GB texture copies in the
PC's memory, and **+7.5 GB nobody names**, about 13.8 GB in all. The walk at the same time: 20.7 GB
private at host addresses, largest regions 455, 413 and 393 MB private. Next: split the unnamed part.
The diagnostics build's ledger adds "our own Rust blocks" (`copystat::own_bytes`, its counting
allocator); the rest is then the driver, the runtime, mimalloc's kept pages and stacks.

### Patching the title for memory: what can be done, and what next (2026-12-02)

The user asks whether the title's executable can be patched so memory is handled better, less
"unified". It can, but most of the lever does not need a byte patch: **every allocation the title
makes already passes through our code**. Its imports are ours (`victory-hle/src/modules/xmem.rs`:
`XMemAlloc`, `XMemVirtualAlloc`, `XMemAllocatePhysicalPages`, `XMemMapPhysicalPages*`,
`XMemGetWorkingSetStatistics`, `GlobalMemoryStatusEx`), and so are its D3D12.X calls. Where a byte
patch is needed (the title's own constants), the way is the one `victory-loader/src/detail.rs` and
`game_actions.rs` already use: find a short byte pattern in the user's executable at start, check
it, write the change in memory, log it, one settings line that is off when deleted or `0`. **Never
change the executable on disk, never commit bytes, disassembly or dumps of it** (`docs/asset-policy.md`).

Why the memory is "unified": the console has one memory (Series S 10 GB) that both the CPU and the GPU
read. On the PC, what the title writes with the CPU and the card reads (constants, moving vertices,
draw lists) needs a copy the card can reach, kept up to date by guarding and refreshing pages. That
split exists already (windows, copies of title buffers, host copies). The cost is that the same bytes
are held two or three times: the title's own, a host copy in the PC's memory (6.1 GB in run 091752),
and sometimes a card copy. 32 GB of RAM and an 8 GB card hold a 10 GB console game; the duplicates do
not fit.

**What the title tells us and we throw away.** `xmem.rs` `virtual_alloc` says it: "the cache attributes
of the memory types (write-combined, uncached, GPU read-only, non-coherent, executable) are not
applied". `XALLOC_ATTRIBUTES.MemoryType` (4 bits at 29) and the protections the title asks of
`XMemVirtualAlloc` / the page mappings say per allocation whether it is CPU memory, graphics memory the
CPU writes and the GPU reads (write-combined), or GPU read-only. That is the split the console's own
title already made. Using it is the main lever.

**What we tell the title that is wrong.** `XMemGetWorkingSetStatistics` answers "used" with our whole
process's commit (`title_memory()`: `PagefileUsage`), the layer and the driver included. Run 091752's
first answer: limit 7,776 MB, **used 7,838 MB, before the world loaded**. The code's own comment: "A
title that budgets its streaming from these two figures believes it is far over its limit." If the
title's streamer budgets from it, it runs over-budget from the first second: it may let textures go and
ask for them again (churn our copies) or keep its pools at their smallest. Nobody has measured it.

Next, in this order. One change, one build, one run, the ledger read right after loading and a minute
later, compared with run 091752 (Series S 720 to 1080, DLSS Quality, no frame generation, TEXTURE
QUALITY LOW, `VICTORY_HW_RT` off from now; RT left aside, it removed the device in run 085522):

1. **Done, run 093002** (`victory-diag.exe`, sha256 c43c2cdc, pid 1964). The switches line had
   TEXTURE QUALITY LOW, DLSS Quality, Series S 720, frame generation off, LOD scale 0 and small
   cull 0 (the title's own distances), and no `VICTORY_HW_RT`. The header still says
   `build=release` because `play.rs` writes that word for every start; the ledger's "our own
   Rust blocks" is only in this diagnostics exe. Loading and a minute later:

   | | 09:30:40 | 09:31:55 |
   |---|---|---|
   | the card | 1,042 of 7,219 | 7,035 of 7,002 |
   | PC memory the driver holds | 720 (host copies 174) | 7,433 (host copies 6,082, texture copies 1,000) |
   | process private | 8,396 | 24,662 |
   | unnamed in the process | 7,435, of it Rust blocks 757 | 13,660, of it Rust blocks 1,779 |
   | PC free | 16,661 | 809 |

   Of the 13.7 GB nobody had a name for, **1.8 GB is our own Rust blocks** and **11.9 GB is not**.
   That rest is what the ledger's comment leaves: the card's driver, the graphics runtime,
   mimalloc's kept pages and thread stacks. The Rust blocks grew 1.0 GB in that minute; the
   unnamed rest grew about 5.2 GB beside the 5.9 GB of new host copies. Next look, still only
   in the log: pipelines kept, command allocators, descriptor heaps. Not the next change.
2. **Installed, not measured** (`TZ-victory.exe` sha256 8fb6df4f; the ledger build kept as
   `TZ-victory.exe.before-titleused`, sha256 9b6ccd1b, because the live exe was not in the game
   folder). `VICTORY_TITLE_USED=own` in the settings file; delete the line and "used" is the
   process's commit again. `xmem.rs` `title_memory`: the figure is the title's heap blocks plus
   the physical pages it still holds, counted only after the pages are in the table, not
   `PagefileUsage`. The first minute logs one line a second (`mode=own`, how many asks, `which`,
   limit and used); after that every 1,024th as before. **Ray tracing stays off.**
   `VICTORY_BVH_BUILDER` and `VICTORY_HW_RT` are empty. Turning the builder on was tried
   against the user's pictures and taken straight back: those pictures are the look with
   ray tracing off, and that is the look to fix. With the builder off, `VICTORY_BVH_MISS=1`
   makes every ray miss. The settings file had also cleared the stand-in (`VICTORY_AMBIENT=`
   and `VICTORY_AMBIENT_AIR=`), so nothing replaced that light. Put back:
   `VICTORY_AMBIENT=0.8` and `VICTORY_AMBIENT_AIR=1`. Run 095707 (sha 8fb6df4f, ray tracing off,
   those two on) still showed the grain: the log says the reflections' miss program was left
   out, so the stand-in never ran and the trace's misses stayed on glass, metal and mirrors.
   **Installed, not measured** (`TZ-victory.exe` sha256 fa861173; the previous kept as
   `TZ-victory.exe.before-reflections`, sha256 8fb6df4f). `draw.rs` `sky_miss_left_out` runs
   `CS_RayMiss` when `VICTORY_AMBIENT_SPECULAR` is set, and the settings file has `=1`. The
   stand-in replaces that sky before the screen-space resolve writes the hits it found.
   Ray tracing stays off. An empty `VICTORY_AMBIENT_SPECULAR` goes back to leaving the miss
   program out. If vehicles go green or purple, that line is the one to clear. Look for
   `a stand-in for reflections` in the log, and whether the sculptures, glass and the round
   mirror are whole. `mode=own` and a used figure under the limit are still the memory check.
   Run 101413 (sha fa861173): the stand-in did run (opaque and alpha, every ten seconds).
   The pictures were better, and what remained is the ray-traced shadow traces, which still
   run with the builder off and write a miss: white specks, a noisy shadow blob, and the
   black lace on the sculpture. **Installed, not measured** (`TZ-victory.exe` sha256 6e656f56; the
   previous kept as `TZ-victory.exe.before-shadowrays`, sha256 fa861173). Those traces are
   left out while the builder is off (`pipeline/make.rs` `ray_shadows_left_out`). The sun's
   raster cascades stay. `VICTORY_RT_SHADOW_TRACES=1` runs the ray traces again. The log says
   "ray-traced shadows and planar reflections left out". Look at the sculpture, the white
   specks on walls and clothes, and the shadow on the ground.
3. **A census of title memory by kind** (log only). Every `XMemAlloc` / `XMemVirtualAlloc` / physical
   page allocation by memory type, protection, allocator id (`XALLOC_ATTRIBUTES` has one) and size,
   and how much of each kind ends up with a host copy or a card copy (`shadow.rs`). One line every 10 s
   into the ledger. This says which title memory the duplicates come from.
4. **Use the kinds.** Memory the title marks write-combined or GPU read-only, which the CPU writes and
   the card reads, is where a duplicate is waste. Try one kind at a time, one settings line each:
   (a) open it in place (`inplace.rs`, `VICTORY_INPLACE_VIEW` / `VICTORY_INPLACE=3`, written, never run
   in game): the card reads the title's own pages, no host copy, no guard; (b) or allocate it for the
   title from the start as a buffer the card can read (an upload heap; the RTX 2080 SUPER has no
   resizable BAR, so `GPU_UPLOAD` is not there). Cacheable CPU memory gets no copy until a shader binds
   it. Never move what draws read every frame off the card to make room.
5. **The budget owner** (`budget.rs`, step 2 of "The memory ledger" above): one budget from the card's
   and the PC's size, split by priority, the same rule on 8 to 32 GB; the old rules moved onto it one
   holder at a time.
6. **The title's own constants**, only if 2 to 4 leave the title streaming more than it needs: its
   streaming pool sizes, found by pattern like `detail.rs`, one line each.

Rules unchanged: no commit or push unless the user says so; no `cargo fmt`; no `Cargo.lock` change;
install only as `TZ-victory.exe` after the user says the game is closed, the previous kept as
`.before-<what>` with its sha256 here; the same behaviour on every card, console and resolution;
nothing that makes the picture worse; nothing this file says was taken back.
