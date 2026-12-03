# Darner

Read on 2026-12-03. Source tree `D:\darner` ([TrustNo1/Darner](https://codefloe.com/TrustNo1/Darner)).

The measurement that made Darner the base: Darner was run on this PC (RTX 2080 SUPER, the same machine as the TZ-VI street). It was faster, and the picture looked a lot better. That is the comparison. The README figures below are other machines and are not this measurement.

Darner was then taken whole and renamed (`tzvi` / `TZ-VI` / `TZVI_`). Where both sides did the same thing differently, Darner's version stayed. Ours is listed at the end as one switch to try later, measured on its own.

`D:\darner\CLAUDE.md` is a pointer to `AGENTS.md`. The project notes that carry numbers are `README.md`, `CREDITS.md`, and the docs named below.

Darner is VIctory-NVIDIA, renamed, on the foxhound tree since 2026-11-26 (`02fc18a`), restarted as one commit on 2026-12-01. The history before that restart is credited in `CREDITS.md`. GPL-3.0-or-later. Crates are `darner-core`, `darner-formats`, `darner-game`, `darner-gpu`, `darner-hle`, `darner-loader`, `darner-pe`, `darner-pipeline`, `darner-shader`, and `darner-simd`. TZ-VI has the same set under `tzvi-*`, plus `tzvi-mem`, and no simd crate.

## The speed in the README is not this PC

`README.md`, "Where it stands", one PC (Windows 11, Ryzen 7 9800X3D, 64 GB, RTX 5070 12 GB), Series X, 2560×1440, DLSS Quality, opening rooms: mostly 26–30 fps rendered (33–38 ms). The same rooms on the tree before the foxhound base, Series S, 720p to 1080p by DLSS: 15–17 fps. "Faster frames, measured", native 1440p, RTX 5070, Series X, the recorded test route, v2026.11.30.01: 15.7 to 17.5–18.4 fps, lowest frames 13–16 instead of 9. Ray tracing in play with DLSS, v2026.11.29.01: 9–14 fps to 25+. Series S without DLSS, prologue cell, RTX 3090 Ti: 28.5 to 30.9 fps. 30 fps at native 1440p is stated as not reached (16–18 fps on the test route).

Those cards, profiles, and rooms are not the RTX 2080 SUPER street in `docs/research/memory.md` (Series S, 960×540 to 1920×1080, DLSS performance, 12–24 fps). A matched run is the comparison. This document does not pick a winner.

## What each memory document measured

### `docs/memory-separation.md`

No title run. It describes the placement ledger (`residency::placement_line`) and direct placement (`inplace`, off unless a switch is set). It says the in-place census (`DARNER_INPLACE_PROBE=1`) has not been recorded, and that whether the NVIDIA driver accepts `OpenExistingHeapFromAddress1` on private allocations and on section views, what it pins, and the PCIe cost against the copies it replaces, are not established. The checks it records are `cargo check`, CI, and clippy, not a frame time.

### `docs/memory-separation-window-budget.md`

No title run. It describes the window budget (`DARNER_CARD_WINDOWS_MB`, a share of the local budget, none below 8 GiB, 9 % capped at 1024 MiB up to 12 GiB) and a fix: a window's second system-memory side used to be charged to the device-local window budget. Every exception switch in its table is off by default, including `DARNER_INPLACE_VIEW`. It says the arithmetic was not established on NVIDIA hardware.

### `docs/unified-memory-audit.md`

An audit of tree `32ecacf`, later moved onto `923e38c`. The title was not run for the audit. In-game figures are quoted from other documents. What this audit itself ran, on a Ryzen 9 9950X3D, 32 GB, RTX 5080 16 GB, driver 617.42, Rust 1.98.1:

The bus, one 256 MiB buffer, shaders, median of seven (`host/bus.rs`):

| Where the buffer lies | Shaders read | Shaders store | CPU copies in | CPU copies out |
|---|---|---|---|---|
| The PC's memory (pool L0) | 32.2 GB/s | 2.0 GB/s | 30.8 GB/s | 10.1 GB/s |
| The card's memory | 931.7 GB/s | 300.1 GB/s | | |
| Card memory the CPU maps (`GPU_UPLOAD`) | 940.0 GB/s | 300.1 GB/s | 31.8 GB/s | 0.09 GB/s |

The host said it has a resizable BAR. The card's own figures are called lower bounds. This PC's RTX 2080 SUPER has no resizable BAR (`docs/research/memory.md`), so the `GPU_UPLOAD` row is not a measurement here.

Synthetic, not the title, on that same machine: a modelled frame of refreshes, 14.5 ms mean (3.6 ms for the submission with every copy, 10.9 ms for the other 29). On `923e38c` the 29 small submissions were 10.5–10.9 ms together, of which 117 µs was one write-watch ask and 253 µs the three refresh flushes. Indirect draws, 3,200 of them: clamped one at a time 13.41 ms on the card, windows of 32 0.66 ms, and the same windows with arguments in card memory 0.55 ms. A committed staging buffer 246–380 µs, a texture placed in a 64 MB heap 2–5 µs. Asking whether 16 MB is in the working set: 54 µs when it is, 2,529 µs just after a trim. Waking the helpers: 26.5 µs a pass asleep, 10.6 µs kept awake. Hashing textures once a submission: 576 hashes in 220 ms as it was, 48 in 18 ms as it is. CPU detile of a 5.6 MB texture 0.42 ms, plain copy 0.24 ms, blake3 0.51 ms.

Quoted from other trees, and marked as such: copies in system memory 58–74 ms, title memory in place 43.7 ms, copies in video memory 29–39 ms, one synthetic submission of 200 dispatches over 320 MiB (pull request 3102). On an RX 7900 XTX that change did not help (415 ms a frame against 431). On an RTX 4090 it took card time from about 0.5 s to about 0.15 s once the write-mark bitmap was itself in video memory. Lazy copy-back (pull request 3118) was closed as a null result: 1.7 to 2.0 times the eager cost. One Wine count (issue 2583): the title's code touches 2.5–5.5 % of declared pages a frame, and the layer's own reads touch 30–44 %.

The audit's own proposal (U0–U6) is switches, off until measured. It says no frame rate is promised.

### `docs/unified-memory-classes.md`

One measurement. RTX 5090, Ryzen 9 9950X3D, Windows 10 with the Agility runtime, Series S, 4K, DLSS Performance, frame generation off. Opening, then the scenes after it, 330 s runs. Median frame time:

| | Opening | Later scenes |
|---|---|---|
| Unswitched (4 runs) | 31.3 ms | 23.7 ms |
| `DARNER_UNIFIED_BACK=wc,coherent,cpu-only,unknown`, `DARNER_WC_PIECES=2`, `DARNER_WC_NO_BACK_PC=1`, `DARNER_WC_NO_BACK_MIN_BYTES=1024`, with `DARNER_WC_NO_BACK=1` (2 runs) | 28.9 ms | 22.4 ms |

About 8 % less frame time early and 5 % later. The picture was checked at full resolution against the unswitched runs over the whole opening. A floor of 64 bytes overexposed the opening; 256 or 1024 kept it. The floor alone, without the shared-range rule, left skinning data on the card and pulled face vertices to one point. `gpu-ro` and `noncoherent` were left out of the copy-back with no visible fault in that scene. One scene, one card, one profile. The switches are off unless set.

The same file states the title's classes as about 1.3 GB coherent, 3 GB write-combined, 4 GB non-coherent, and the 16 GB page pool. It does not say which run counted them.

### `docs/windows-memory.md`

Commit and a black picture, not a frame-rate win.

32 GB RAM, RTX 3060 Ti 8 GB, driver 617.14, no page file, commit limit 32,686 MiB: the Series S start reached the menu and exited on event 2004. A retry with two pipeline workers reached 32,647 MiB committed while 7,620 MiB of RAM was still free; the next failure was a 2,228,240-byte allocation. Last in-process GPU figure before the first exit: about 1,380 MiB local of a 7,256 MiB budget. After a 2,048 MiB page file (limit 34,734 MiB) the same build reached the opening cutscene. Highest sampled commit 30,716 MiB. The 3D picture stayed black: over 1,200 pipelines pending, and in one sample 1,815 MiB reserved for future render targets while the driver reported about 4,844 of 4,923 MiB. A later visible street used the internal upscaler, a 1,536 MiB target reserve, `DARNER_THIN=0`, and `DARNER_JOIN_PARTS=1`. The same reserve with DLSS Balanced went black again. Commit peak of the visible run about 32 GiB. The texture queue was still waiting. Later gameplay was not verified.

Laptop RTX 3050 4 GB, 24 GB RAM, driver 621.24, Series S, DLSS Performance, frame generation off, ray tracing off. Targets held 1,170–1,418 MB. The 3,072 MiB default reserve never released (the test is `targets >= most / 2`, and half of 3,072 is 1,536). With `DARNER_CARD_ROOM_FOR_TARGETS_MB=768` and `DARNER_CARD_ROOM_FOR_TARGETS_SETTLE_MS=8000` the reserve read 0 MB and the line moved to textures. About 19,500 slots still waited. In use ran about 500 MB over the DXGI budget (3,516 against 3,015, 143 MB free). The frame took 272 ms on the GPU at 5,060 draws, about 2.3 fps. The two runs were different scenes, so the pictures are not an A/B. While 935 host pipelines were still being made, 400–1,685 draws a frame were dropped and the picture was black with subtitles; at 0 pending the geometry drew.

`DARNER_CARD_CPU_FILE=1` (CPU mirrors of two-sided copies backed by temporary files) is described and not given a frame time. It needs `DARNER_SEND_OWN=1` and the upload checker off.

### `docs/simd.md`

No speed-up is claimed. Nothing in that change was measured on a rig. The tests check that the vector kernels match the scalar ones. `DARNER_SIMD` defaults to `auto`. `DARNER_SIMD_MEMORY` and `DARNER_SIMD_AUDIO` are on unless set to `0`. `DARNER_SIMD_FMA` and `DARNER_SIMD_VERIFY` are off unless set to `1`. The new kernels are byte scans in `shadow::changed_runs`, and the DSP convolution's multiply-accumulate, FFT butterflies, and output gain. AVX2 already in `safecopy`, `host/torn.rs`, `shadow.rs` (`word_runs_avx2`, the streaming snapshot copies), and `indirect.rs` is left in place and is not switched by `DARNER_SIMD`.

### `docs/findings.md`

These are other machines. They are the frame-time record the README points at.

RX 7900 XTX, i9-12900K, 64 GB, 1440p, Series X, 2026-11-23 to 2026-11-25. Median of whole runs, prologue: 280 ms, then 124, 103, 75, then 46–65. On the water, 46–53 ms. Of a 55 ms frame there, preparing 48 ms (refreshes 10, card steps 7, descriptor records 6, write watch 5, copies in card memory 4, title bytes under shader writes 4) and the card about 41 ms busy. The table of what moved a frame (each from its own run, and they overlap): descriptor records left to the draws, 280 ms to about 124; hash passes, card 79 ms to 66; preparing on its own thread, 103 to 75; thin lists, 75 to 68; joined submissions, about 63; shader-write bytes with AVX2 on six threads, 14 ms of that work to 4–7; fewer guards reset, 69 ms of threads' time to about 6. Landing put 16 MB a frame as dwords. Not worth it, on that card: scalar buffer loads (`DARNER_SHADER_OPT=127`), wave sizes, fused multiply-adds, fast reciprocals, raw picked buffers, leaving out barriers (nothing to 0.1 ms), exact RDNA float rules (0.8 ms). Private memory 40–46 GB, of which lists' allocators 9 GB, windows 7, uploads 4.

RTX 5070 Ti Laptop 12 GB, i9-14900HX, 32 GB, Series X, 2026-11-27 to 2026-11-28. In the world, 383–410 ms median. Preparing 161–375 ms, the card 177–290 ms, copying back 57–85 ms. The largest wait was one fill of `0x20` bytes declared over the 174 MB heap `0x11600000+0xae00000`: 226–326 ms. `DARNER_ROOT_UAV_MB` at default / 4 MB / 1 MB: 310.5 / 334.5 / 341.8 ms. `DARNER_FILL_TITLE=1` moved the read-wait 310 to 226 ms and preparing 236 to 117 ms, and the frame median stayed 404 ms. Leaving both shadow masks out: GPU −44 ms, 5.02 to 6.46 fps, interiors and hair went dark. Another pipeline group: GPU 389 to 308 ms, fps stayed 2.40. Four stripes on the mapping lock: GPU −24 %, loading frames 499 to 258 ms, the ordinary frame 2.44 to 2.36 fps. DLSS once the files were complete: 400 ms against 399. The title's upscaler set lower: 406 ms against 400. Lowering what the card renders did not move that frame.

RTX 5080 16 GB, Ryzen 9 9950X3D, 64 GB, driver 621.24, Series X, 2560×1440, DLSS Performance, frame generation off, `df2daaf`. Without the ray builder, median of the run 35.2 fps (28.4 ms), preparing 21.1 ms, the card 71 % busy and idle 8–9 ms behind the submitting thread. Steady on the boat, 34–38 fps, preparing 20–22 ms, 80–90 draws a frame dropped for want of a pipeline. With `DARNER_BVH_BUILDER=1`, steady about 23.5 fps and 42 ms: preparing 31 ms, copies 15.1 ms and 41 MB, copying back 9.1 ms, merging 4.9 ms, landing threads waiting 9.5 ms. The first three minutes were 1–4 fps (frames of 270–930 ms) even after a warm that found nothing left to make. The picture with the builder was blown-out light and black patches.

RTX 5090 D 32 GB, Ryzen 7 9800X3D, 48 GB, driver 621.14, Series X, 3840×2160, DLSS Balanced, frame generation 4x, `a4d05e7`, the same 120 s camera file, three runs. Clean outdoor ticks: 20.15 fps / 51.1 ms, then 21.78 / 47.7 with the views-map change, then 22.07 / 46.8 with the counting allocator gated off and `DARNER_CARD_AWAKE=0`. Heavy scenes at 9,000 draws and up: 18.16, 19.06, 18.93 fps. The views lock in the warm tail: 38.3 ms / 5 s, then 18.4, then 29.9. The texture queue's lock in that tail: 226.4 ms / 5 s and 277.6 ms / 5 s, peaks 666 and 593. Submitting-thread work in the warm tail, 47.6 ms, 46.5 ms, 42.8 ms, of which refreshes were 16.7 ms then 15.0 ms and the write watch 4.7 ms then 4.2 ms. About 85–88 % of refresh flushes were logged as known to copy nothing.

RTX 3080 10 GB, driver 621.14, Series X, 2560×1440, warm cache, frame generation off, the same 115–120 s sequence. `DARNER_GPU_RO_SKIP` clips the 27 MiB `PAGE_GRAPHICS_EXECUTE_READ` prefix of the 174 MiB heap out of a shader UAV. The check (`DARNER_GPU_RO_CHECK=1`) reported 0 warnings. DLSS Performance (1280×720 internal): median 20.80 fps / 48.00 ms with the clip off, 24.15 fps / 41.45 ms with it on. Steady gameplay around 5,050 draws: 21.7 fps (46.0 ms) against 24.6–25.2 fps (39.8–40.6 ms). Waiting for flights 2.90 ms against 0.90 ms. Card-step fills a frame 3,986 against 1,023. Upload ranges a frame 16,383 against 4,855. GPU-read-only UAV bytes clipped, 206.4 MB a frame. Native 1440p, no DLSS: 13.70 fps against 14.50, preparing 75.60 ms against 65.00, waiting for flights 35.70 ms against 20.50. The clip is on unless `DARNER_GPU_RO_SKIP=0`.

`DARNER_WARM_SHARED`, the window icon, the dark title bar, and NIS sharpening are described in the same file as not yet measured in a run. Map-key speed was one player's impression on an RTX 2070 SUPER, Series S, not a frame time.

## What overlaps `docs/research/memory.md`

The plan there is: count the bytes a CPU-visible bind covers, stop guarding those ranges and compare them, open one cold kind in place, keep one device-local copy of what two frames name, and detile one format from the opened pages. Ray tracing stays off. A range the card reads every frame stays in the card's memory. Run 235455 is the measurement that forbids the other way.

Darner's documents are the same split, with different evidence and a different default for one switch.

| Our step | What Darner already wrote | What was measured |
|---|---|---|
| 1. The ledger, then the bytes a view covers | `placement_line`: heap class, why a copy stayed in system memory, direct placements, and, in Darner, the graphics-heap twin. Our line is the named-copy count. Both can be on. Neither replaces the other. | Darner's placement line has no street numbers in these docs. Ours are the 23:50 and 23:57 lines in `memory.md`. |
| 2. Compare bound ranges, stop `VirtualProtect` on them | The audit says the protection changes are the expensive part (5,000 changes, a frame from 105 to 140 ms, quoted from `land.rs`) and that lazy copy-back by fault was a null result. It does not describe our compare-the-bound-range step. | The 105 to 140 ms figure is from a comment the audit quotes, not from a run of this PC. Our 13–35 ms waiting and 7–18 ms changing protections stay the number for this machine. |
| 3. One cold kind in place | `inplace`, `OpenExistingHeapFromAddress1`, a view of the section run, `place_fallback` only where a device-local side was refused. Off in Darner's code and in its window-budget doc. | Not run on a title in `memory-separation.md`. The synthetic in `unified-memory-audit.md` had in place slower than a video-memory copy (43.7 ms against 29–39) and faster than a system-memory copy (58–74). |
| 4. One device-local copy of what two frames name | Card copies are on by default. A window's card side is late until two frames ask. The bus table is the reason: a shader store into pool L0 was 2.0 GB/s and into the card 300 GB/s, on an RTX 5080 with a resizable BAR. | That bus table. The 4070 SUPER comment the audit quotes: too small a card share, passes of 42, 32, 27, 22, 19 and 19 ms and 3 fps; a larger share, 0.19, 0.25 and 0.41 ms and 21–25 fps. Not this PC. |
| 5. Detile on the card from the opened pages | `DARNER_GPU_DETILE` exists, off. The audit says it still asks the watch, still hashes, and uses more memory than the CPU path. | The synthetic CPU costs above. No title picture check in these docs. |
| The 174 MB heap | `DARNER_GPU_RO_SKIP`, on by default, clips the 27 MiB GPU-read-only prefix out of UAV declarations. | The RTX 3080 table above. TZ-VI already has `TZVI_GPU_RO_SKIP` on unless set to `0`. |
| Copy-back of what the title does not read | `DARNER_UNIFIED_BACK` and the write-combined floor. | The RTX 5090 table above, off by default. TZ-VI already has `TZVI_UNIFIED_BACK`. |
| Do not send the hot set back to system memory | The audit's route A is in place, and it says that route is wrong for a discrete NVIDIA card. Route B is a copy in video memory. | Pull request 3102, as quoted. Our run 235455 says the same thing on this PC. |

## What is in Darner and not in this tree

Checked by name, not by a diff. The three-way merge is what says which lines differ.

- `crates/darner-simd`. Six source files and two test files. No equivalent crate here. `shadow::changed_runs` in TZ-VI does not call it. `docs/simd.md` claims no speed-up.
- `crates/darner-gpu/src/heap_twin.rs`. `CREDITS.md` says the graphics-heap twin, the 256-byte constant buffers, and the conditional flag stores come from a contributor's performance fork (the "scarlett" branch, 2026-12-02). Darner's placement line prints the twin's `GPU_UPLOAD` bytes. TZ-VI's `placement_line` does not. There is no `heap_twin.rs` here. `GPU_UPLOAD` is card memory the CPU maps, which wants a resizable BAR. This PC does not have one. The 5080 bus row says the CPU reads that mapping at 0.09 GB/s.
- `DARNER_INPLACE_VIEW` defaults to 0. `TZVI_INPLACE_VIEW` defaults to 1: a window the card refused, lying in one section run, is placed over a view of that run. Darner's window-budget doc and its `view_on` both say off. Our `docs/research/memory.md` has in-place as step 3, one cold kind, after the covered-byte line, and says the indirect chain must not be that kind. The default is a conflict for the merge, and it is decided by a street run, not by this file.
- The product surface in the README that this tree's research order has not taken up: FSR 3 frame generation, the MFG Unlocker option, NIS sharpening, save export and import, the rig launcher, and the F1 pages as Darner ships them. Overlays were the last research area, and they have not been started. Several of these are already named in the brought-in host. The diff says which.

`placement_line`, `place_fallback`, `OpenExistingHeapFromAddress1`, `SectionView`, `host/bus.rs`, `TZVI_UNIFIED_BACK`, `TZVI_GPU_RO_SKIP`, `TZVI_WC_NO_BACK`, and `TZVI_CARD_CPU_FILE` are already in TZ-VI. Bringing them in again would be a copy over our files.

## What stays ours when the merge starts

`tzvi-formats` (byte-identical to `vi-ref-formats` on the runs already recorded), `tzvi-mem` (the `SEC_COMMIT` probe and the census), the named-copies line and the view-byte line that is written and not yet installed, the trainer, the scope, and every gain `CLAUDE.md` has a number for. Anything either tree took back stays taken back. `GUARD_HOT` is one of those. The shader cache resets once if the translator changes, and that was accepted.

Darner's contributors are the names in `CREDITS.md`. They are named in the README and in a doc comment on each file taken from Darner.

## What was taken (2026-12-03)

Every crate and file from `D:\darner`, including `tzvi-simd` (it was `darner-simd`), Darner's defaults, settings, docs, and F1/F3. The executable is `TZ-VI.exe`. Settings, logs and the menu file are under `%LOCALAPPDATA%\tzvi`. The update check still asks `TrustNo1/Darner`, which is where the releases are. GPL-3.0-or-later. Ray tracing stays off.

## What of ours was added

- `crates/tzvi-formats-rewrite`, not linked by the program. `diff/formats` tests it against `vi-ref-formats`. Darner's `crates/tzvi-formats` is what the host calls.
- `crates/tzvi-mem`: the census notes on `XMemVirtualAlloc`, `XMemAllocDefault`, `XMemAllocatePhysicalPages`, `XMemMapPhysicalPages` and `XMemMapPhysicalPagesScatter`. The section maker stays Darner's (`TZVI_XMEM_SEC_COMMIT`, off unless set). The probe (`probe_section`) stays in the crate.
- The ledger (`budget.rs`) and the named-copies line (`note_cpu_named`, `note_root_unsized`, `cpu_named_text`), fitted into Darner's `shadow.rs` and `draw.rs`. A root constant buffer is capped at 64 KB. Root SRV/UAV addresses are a count. The line is log-only.
- The trainer: `tzvi-gpu`'s `trainer.rs` and `host/trainer.rs`, `tzvi-hle`'s `trainer.rs`, and `game_actions` plus `natives` in `tzvi-loader` (from the reference loader; those two modules are mandy and El1xr, credited in the files). On unless `TZVI_TRAINER=0`.
- The scope: `tzvi-core`'s feed, the `scope` subcommand, and `tzvi-gpu`'s switch reader. `TZVI_CARD_METER_PIPELINES` stays a start-up switch; the scope can turn the same measurement on later.
- `host/ui.rs` is the trainer's canvas only. F1 and F3 stay Darner's `menu.rs` and `panel.rs`.

## What could not be fitted, and what stays a later switch

Darner's section creation was not replaced by `tzvi_mem::open_committed`. Both make `SEC_COMMIT` sections; Darner's is off unless `TZVI_XMEM_SEC_COMMIT=1`, and a refusal falls back to `SEC_RESERVE`. Ours makes `SEC_COMMIT` as the pages are asked for. Trying ours later is one switch: call `open_committed` for a pagefile section, measured on its own.

These stay Darner's, and ours is the later try:

- `TZVI_INPLACE_VIEW` stays off. Ours defaulted to on.
- The console stays plain. Ours coloured it.
- F1 and F3 stay Darner's. Ours is `host/ui.rs`, now used only to paint the trainer.
- The linked formats crate stays Darner's. The rewrite is the diff harness.

The ledger's other columns use Darner's counters where the old names are gone (`arena_bytes`, `park_blocks`, `HOST_TEXTURES`, `title_own`). Window bytes and ray-tracing structure bytes are 0 on that line: Darner has no single counter under the old names. The named-copies sentence does not use those columns.

`GUARD_HOT` and the cold-copy demote stay off. Nothing was installed. The previous exe is still `<game folder>\TZ-VI.exe`.
