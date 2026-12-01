@AGENTS.md

# Performance work on 8 GB cards (2026-11-30 to 2026-12-01)

`AGENTS.md` (above) is the guide to the repository. This file records the performance work done on top of it:
what was measured, what was changed and why, what was tried and taken back, and what comes next. Read it
before changing memory placement, barriers, the texture queue or the translator's loops.

## The test machine

RTX 2080 SUPER 8 GB (PCIe 3.0, a VRAM budget of 6.8 to 7.2 GB as Windows reports it), Ryzen 7 7800X3D,
32 GB of RAM (running at 3600 MT/s; the sticks are rated 6000), Windows 11 Insider. Series S profile, scene
1280x720 (DLSS Quality) to a 1920x1080 window, frame generation off. The goal: a steady 30 fps.

## Where it stands

| | at the start | now |
|---|---|---|
| fps in a busy street | 3 to 12 | 16 to 21 (25 to 33 in lighter views) |
| card's time a frame | 50 to 250 ms (paging) | 47 to 53 ms |
| longest wait for new memory | 501 ms | 8 ms |
| dropped draws a frame | up to 2,700 (RAM exhausted) | 70 to 1,400, by scene |

The card is the limit (95 to 100 % busy). PIX (one frame of the street, `EOP to EOP` timing with NVIDIA's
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

## Plans

1. **Dropped draws.** Read `drop_line` in a busy street (no pipeline, another kind, binding refused, else)
   and fix the largest reason; dropped draws are missing objects for a frame, much of the flicker seen.
2. **The rest of the hot windows.** About 3.7 GB still asked for every frame stays in system memory.
   Candidates: windows moved in parts (only the pages draws read), a smaller texture share once the hot
   windows are on the card, and the copies of title buffers (not windows) by use as well.
3. **Measure each step with PIX**, not by fps alone: the scene changes the draw count from 3,000 to 10,000.
   `pixtool save-event-list` with `--counters=EOP*to*EOP* --counters=PCIe*Read*Bytes` needs Developer Mode
   and an administrator shell.
4. **The CPU side** once the card is under 33 ms: the submitting thread spends 20 to 45 ms a frame (refreshes
   of title memory 6 to 16 ms, the write watch 4 to 5 ms, card copies 4 to 8 ms). Faster RAM (XMP/EXPO) helps
   it directly.
5. **More translator patterns** like the waterfall loop: look at the heaviest shaders' DXIL (`dump.rs`); the
   heaviest seen so far were heavy in the title's own work (selects 10 to 15 %).
6. **Upstream's texture and video memory rework** (release `v2026.12.01.01-test`) once its source is
   published: it touches `resource.rs`'s texture queue, which this work changed for 8 GB cards (`line_for`,
   `window_room_kept`), so merge it by hand and measure the street again.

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
start): `VICTORY_PORT_CONSTANTS=0`, `VICTORY_RESIDENT_LATER=1`, `VICTORY_GROUP_WAITS=all`,
`VICTORY_POOL_SMALL=1`, `VICTORY_CARD_WINDOWS_LATE=1`, `VICTORY_CARD_WINDOWS_MB=2048`,
`VICTORY_TEXTURE_ROOM_PERCENT=65`, `VICTORY_MENU_S_RES=720`, `VICTORY_MENU_FRAMEGEN=0`. The defaults in the
code now give most of these on 8 GB cards without the file.
