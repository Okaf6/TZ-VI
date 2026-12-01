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
| dropped draws a frame | up to 2,700 (RAM exhausted) | 70 to 1,400, by scene; **0 lost** (see below) |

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

1. **Dropped draws: done, none are lost.** `drop_line` now keeps drops made on purpose apart from lost ones
   (`draw.rs` `DROP_WHY`). A busy street (2026-12-01, 97 frame lines, 7,900 draws a frame on average, up to
   11,366): 0.1 lost a frame (at most 1), 442 stages of the ray-tracing structure builder (off unless
   `VICTORY_BVH_BUILDER=1`) and 689 indirect ray-tracing resolves left out. The frame line's "dropped" is
   those, not missing objects; flicker seen has another cause. Do not chase the frame line's number.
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

## A second machine: RTX 5070 12 GB, i9-9900K, 32 GB (2026-12-01)

Another person's PC, not the test machine above: its numbers are not to be compared with the 2080 SUPER's.

Series S, DLSS Ultra Performance, frame generation off, `victory play`'s defaults. Here the card is not the
limit (1 to 2 ms a frame waiting for it, idle some 30 ms of each frame behind us): the submitting thread is,
55 to 65 ms a frame, and the most of it the refreshes of copies of title memory (24 to 30 ms).

- The 8 GB card work above does nothing here: `small_card` and the late windows are for budgets of 8 GiB or
  less, and this one is 10.6. Do not start from plan 2 on such a PC.
- "Copying back" on the frame line (18 ms) is the relay's thread, beside the submitting one; nothing waited on
  it ("settles" 0.0). Not the frame's time.
- The refreshes' copying is spread well (the threads' sum against the wall time: 70 %) but slow on every
  thread, 0.8 GB/s: the process had 28 GB private with 4.5 GB of it paged out and 1.5 GB of RAM free. The
  refreshes wait on the pagefile.
- `VICTORY_CARD_ALL` (a `play` default) adds a second side in the PC's memory to every copy. Off on this PC:
  13.0 to 14.6 fps, 78.8 to 70.2 ms a frame, paged out 4.5 to 3.2 GB, refreshes 28.9 to 24.4 ms. `play` now
  sets it only on PCs with 40 GiB of RAM or more (`play.rs` `card_all_for`); a saved value still decides.
  Its own guard (`shadow.rs` `card_for`, `residency::host_room_low`) never acted: the second sides are made
  while the world loads, before the first reading of the PC's memory.
- The release log now has the refreshes' split (`host.rs` `submit_split_line`: sifting, asking ahead, the
  threads' copying, their sum, the longest refresh) and `drop_line` keeps drops made on purpose apart.

- Tried and kept as it is: `VICTORY_CARD_CPU_FILE`'s file-backed CPU sides (1.9 GB) against private ones
  (`VICTORY_CARD_CPU_FILE=` with `VICTORY_CARD_CPU_HEAP=1`): 14.6 to 13.1 fps, paged out 3.2 to 7.4 GB,
  private 26.3 to 29.3 GB. Unchanged file-backed pages leave RAM for their file; private ones go through the
  pagefile. (Off with neither, the sides are D3D12 shared buffers, which cannot be paged at all: not tried.)

- Tried and taken back: `VICTORY_INPLACE=1` with `VICTORY_INPLACE_VIEW=1` (72 windows, 468 MB placed; 3,991
  turned down as not one private allocation committed whole or one section run). The CPU side gained
  (preparing 53 to 47 ms, refreshes 24 to 20, paged out 3.2 to 2.6 GB), but the card's time in the title's
  lists went from 30 to 97 ms a frame: what the placed windows hold is read every frame over the bus from
  the PC's memory. 14.6 to 9.2 fps. **The picture was visibly better, with fewer glitches**: some of the
  glitches seen are copies that do not hold what title memory holds when the card reads them. Which windows
  those are (and which of the two switches did it) is not known yet.

- `VICTORY_REFRESH_CHECK=1` over a busy street: no copy stale after its refresh. The glitches seen (arms
  black in patches, big triangles across the screen from characters, textures going and coming) are not
  refreshes that miss.
- Running the decal heap's relocations (`VICTORY_LEAVE_OUT=731a39171b568298`, as `PLAY_FACES_FIX.cmd`):
  13,807 dispatches in the run, no cost seen (15.3 fps against 14.6), and the glitches the same. Not it.
- `VICTORY_WC_NO_BACK` unset (a `play` default, copies of 1 MB and more): **the glitches much fewer**
  (arms, triangles, textures), and no cost seen: 16.4 fps (lowest tenth 14.5) against 15.3 (11.9),
  copied back 9.5 MB a frame against 1.1. Its own comment in `shadow.rs` named the risk: mixed pages lose
  the shaders' bytes, and another copy of the same bytes does not see them. Still seen: the body's
  textures black at times, the body going into the floor at times.
- `VICTORY_GPU_RO_CHECK=1` (clips nothing of the 527 MB a frame of declarations `VICTORY_GPU_RO_SKIP`
  clipped; warns when the card wrote a "GPU-read-only" piece): 131,072 hits and more in 3.5 minutes, all in
  the first 27 MB (noted read-only) of a 174 MB buffer at 0xb10000. The skip drops real writes. The body
  looked the same, so not the cause of what is left; 15.0 fps.
- Now in `play` (and `scripts/play-nvidia.ps1`): no `VICTORY_WC_NO_BACK`, and `VICTORY_GPU_RO_SKIP=0`.
- What was left got worse in climbing and such animations. `VICTORY_RELAY=0` (every submission waited for
  and copied back before the next): **the glitches gone**, at 7.8 fps (lowest tenth 6.8) against about 15,
  the card waited for 43 ms a frame. So it is timing: with submissions in the air the title reads, or
  builds on, something shaders wrote before it has landed in title memory. Not found yet which; the
  relay's settles name what they settle for ("title memory read" and the rest) and are the place to look.
- Resizable BAR turned on in the BIOS (ASUS ROG STRIX Z390-F, UEFI; nvidia-smi BAR1 256 MiB to 16,384 MiB).
  Not tried: `VICTORY_WC_BAR` (leaves shader writes on the card, the `WC_NO_BACK` fault) and
  `VICTORY_SEND_BAR` (a loss where the card waits for the submitting thread, by its own comment).
  `VICTORY_WINDOWS_BAR_MB=2048` (off by default on 12 GB cards): the PC's memory clearly lower (private
  20.0 GB against about 26, shared with the card 2.8 GB against 6.5, paged out 2.4 GB against 3.2), 13.8
  fps over a short run; **the game crashed after 2 min 19 s, driving** (its own crash reporter, no
  exception in our log, no device removal). The first crash in ten runs that day. A plain run with
  Resizable BAR still on: 5 minutes with driving, no crash. So the switch, not Resizable BAR; it stays off.
  (That run: 11.3 fps, the submitting thread 65 ms, the card 26 ms: driving costs the CPU more than the
  street, so its fps is not to be set against the street runs.)
- `VICTORY_LATE_WAIT=2` (stage 2: every present settles everything in the air): bodies right again, but
  10.4 fps and the card hung after 3 minutes (0x887A0006, 40 submissions unfinished, the submitting thread
  standing 6.6 s). Being tried instead: `VICTORY_LAND_FRAME=1` (new, `host.rs` `land_frame`, `queue.rs`
  `land_frame_before`): at the end of the title's present of frame N, wait with the relay's own landing
  wait until what frame N-1 sent has landed. The card keeps one frame beside the CPU.
- `VICTORY_LAND_FRAME=1`: 7 minutes with climbing and driving, no crash, a wait at about every present
  (8.7 ms a frame), 12.3 fps; the bodies still wrong in climbing. The title reads what the frame it just
  presented wrote. Being tried: `VICTORY_LAND_FRAME=2` (wait for this frame's work at its present, through
  the relay's own wait; on the async-submit way after `behind::sent_presents`).
- For 30 fps (33 ms) here: the card already fits (26 to 30 ms a frame); the submitting thread (55 to 70 ms)
  has to come to half. Resizable BAR alone changes nothing in the layer: only the BAR switches use it.

Next here: the glitches above; the 3.2 GB still paged out; the refreshes' 24 ms itself.

## Settings used on the test machine

In `%LOCALAPPDATA%\victory\victory-settings.txt` (the F1 menu's file, applied over the launcher's at every
start): `VICTORY_PORT_CONSTANTS=0`, `VICTORY_RESIDENT_LATER=1`, `VICTORY_GROUP_WAITS=all`,
`VICTORY_POOL_SMALL=1`, `VICTORY_CARD_WINDOWS_LATE=1`, `VICTORY_CARD_WINDOWS_MB=2048`,
`VICTORY_TEXTURE_ROOM_PERCENT=65`, `VICTORY_MENU_S_RES=720`, `VICTORY_MENU_FRAMEGEN=0`. The defaults in the
code now give most of these on 8 GB cards without the file.
