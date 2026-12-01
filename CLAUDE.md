@AGENTS.md

# Performance work on 8 GB cards (2026-11-30 to 2026-12-01)

`AGENTS.md` (above) is the guide to the repository. This file records the performance work done on top of it:
what was measured, what was changed and why, what was tried and taken back, and what comes next. Read it
before changing memory placement, barriers, the texture queue or the translator's loops.

## The test machine

RTX 2080 SUPER 8 GB (PCIe 3.0, a VRAM budget of 6.8 to 7.2 GB as Windows reports it), Ryzen 7 7800X3D,
32 GB of RAM (DDR5 at 5600 MT/s), Windows 11 Insider. Series S profile, scene
1280x720 (DLSS Quality) to a 1920x1080 window, frame generation off. The goal: a steady 30 fps.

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
  1,115 MB of windows on the card; both sides near 40 ms against the card's 47 before. `grow()` is now on by
  default on 8 GB cards (`VICTORY_WINDOW_GROW=0` turns it off). Nothing broken seen on screen. `VICTORY_GUARD_HOT` was not changed: with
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

The goal is unchanged: a steady 30 fps, so both the card and the submitting thread under 33 ms a frame. Both
sit near 40 ms in the measured street. Work one step at a time, build, and measure each in the same place
before the next.

1. **A fixed place and a fixed measure.** Pick one spot in the street (stand still, same time of day, same
   camera) and compare runs there only: F3 for the frame rate, and the log lines `cardmeter` ("the card's time
   per frame by kind of list") and "preparing per frame, the submitting thread" for each side. Close other
   programs first: in the last run the PC had 0.4 GB of RAM free, and paging alone makes hitches. For the
   breakdowns below use the diagnostics build (`cargo build --locked --profile diag -p victory --features
   diagnostics`, put beside the game as `victory-diag.exe`; it shares the shader cache).
2. **The CPU: refresh copying, 11 to 12.5 ms a frame** ("refreshes in front of submissions ... copying on the
   threads", diagnostics). About 1,300 refreshes a frame copy something (of 7,700 to 8,500). Find what they
   copy (`copystat`'s "copied from" lines name the biggest ranges, up to 12 MB a frame each) and whether the
   same bytes are copied for more than one window (the windows still lie 23 % over each other: 4,316 MB over
   3,511 MB). Copying a range once and sharing it, or copying only the pages the write watch found written
   rather than whole ranges, are the leads.
3. **The CPU: the heaps' records, 10 to 17 ms a frame on their thread**, which the submitting thread waits for
   (up to 5.6 ms) ("descriptor records the title copied into its heap", diagnostics: 474,000 to 548,000 slots
   looked at a frame over 420 to 640 changed heap pages; 2.7 ms asking, 4.6 reading and comparing, 2.8 making).
   A changed page makes every slot on it looked at; looking only at the slots whose 32 bytes changed (compare
   the page with the last copy of it first) could cut most of it. `descriptor.rs` `sync_heaps`.
4. **The guards: 602 blocks made read-only a frame, 19.4 ms of protection changes and 24.3 ms waiting for the
   guards' lock over all threads** ("asking about title memory per frame", diagnostics). The fault path is
   already lock-free (`watch.rs` `settle`). Do not turn on `VICTORY_GUARD_HOT` blindly: with
   `VICTORY_FAULT_UNLOCKED=1` it killed the title (`docs/linux-proton.md`). Try `VICTORY_GUARD_HOT=50` alone in a
   diagnostics run, watch for crashes, and compare protection changes and refresh copying.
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
defaults on an 8 GB card: windows to the card late and sized to what is asked for (`VICTORY_WINDOW_GROW`),
textures whole in PC memory when the card is full, SHADER WAIT SMOOTH, renderer port 1 off, resident later.
