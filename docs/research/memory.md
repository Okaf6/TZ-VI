# Memory

Research for the memory rewrite. No code follows from this file until it has been read.

The console has one memory. This PC has two: the Ryzen's RAM, and an RTX 2080 SUPER (Turing, TU104, 8 GB GDDR6, 256-bit, PCIe 3.0 x16, no resizable BAR). A title written for the console keeps one copy and lets the CPU and the GPU see it. VIctory, which TZ-VI still runs, keeps two or three, finds the CPU's writes by changing page protection, and recopies before every submission. The frame rate is lost in that split.

## What was measured

These numbers are from VIctory's `CLAUDE.md` and from TZ-VI's, on this machine. They are the baseline. A later run replaces them; nothing below is a prediction.

PIX, one street frame, `EOP to EOP`, NVIDIA counters (`VIctory-NVIDIA-main/CLAUDE.md`, "Where it stands"):

- `ExecuteIndirect` 55% of the frame, `Dispatch` 21%, `DispatchMesh` 12%, copies 5%.
- Indirect executions that read system memory: 4,080 calls, 47.6 ms, 11.7 µs each. Those that do not: 2,151 calls, 1.4 ms, 0.6 µs each. 207 executions of 50 µs or more made 35.8 of the 49 ms.
- During the system-memory ones the SMs were about 10% busy and the bus about 2.6 GB/s. The card was waiting on the latency of a chain of reads (meshlet, then index, then vertex), not on the bus's bandwidth and not on shading.

Cutting the card's copies of title buffers to 9% of the budget (run 235455) moved the card from 7,557 to 7,256 MB in use and moved the bytes it reads into the PC's memory, from 6,199 to 6,751 MB. The card's time went from 111 to 188–241 ms a frame (F3: 4 to 6 fps). That change was taken back. Whatever the card reads every frame, in the PC's memory, costs more than the paging it was meant to spare.

The same file, run 221045 and the night of 2026-12-01, on the protection path:

- One mapped heap, `0xb10000+0xae00000` (174 MB), refreshed about 14 times a frame, 3.5 to 4.5 ms of an 8 to 11 ms copy.
- The kernel was asked about 1.1 to 1.2 GB a frame to find 1,800 to 2,500 written 4 KiB pages.
- 530 to 600 blocks of 64 KiB were made read-only a frame. Changing those protections was 12 to 18 ms, and waiting on the guards' lock was 16 to 20 ms, later stated as 13 to 35 ms waiting and 7 to 18 ms changing protections, all threads.
- `VirtualProtect` takes the process's address-space lock in the kernel, exclusively, and flushes the translation caches on every core. Moving the calls out of VIctory's own lock was tried twice and taken back: writes were lost, and the kernel lock would still serialize the calls.
- Bytes actually read on a refresh of the big spans were 13 to 23 MB, copied at about 7 GB/s. The copy is the smaller part. The protection changes are the large part.

The ledger, run 091752, a minute after the world loaded: host copies of title memory 6,147 MB, texture copies in the PC's memory 1,412 MB, the card 7,077 of a 6,988 MB budget. Run 093002, ray tracing off: host copies 6,082 MB, texture copies 1,000 MB, the card 7,035 of 7,002. The same bytes exist as the title's pages, as a host copy, and sometimes as a card copy.

TZ-VI in the same street on 2026-12-02 (`CLAUDE.md`, pid 26532, Series S, 960×540 to 1920×1080, DLSS performance, ray tracing off, textures low; F1 was not changed):

- The overlay read 24 fps (42.1 ms) and 22 fps (46.1 ms), GPU 100%, VRAM 6.5–6.6 of 6.8 GB.
- The log at 22:51–22:53: 17.0 fps, 58.9 ms, 4,261 draws; then 12.6 fps, 79.2 ms, 9,988 draws. The card's clock was 95–100% busy. The submit thread prepared 34–43 ms (copies 15.7–21.4 ms, 63–99 MB).
- Host copies on the card: 3,661 copies, about 2,675 MB. Per frame 32–39 MB went up in 532 to 8,472 ranges. Textures picked by index: 11,222 waiting, 44,589 passed over unmapped.
- Thirty fps is 33 ms. This spot is the card executing the draws, with about 2.6 GB of those buffer copies inside a 6.6 GB budget and the textures waiting for what is left.

Windows already said the bus is the wrong place for a dependent read. PCIe 3.0 x16 is about 16 GB/s in one direction. The PIX frame used 2.6 GB/s and still spent 47.6 ms, because each indirect execution waits for the one before it. A copy that is in the card's own memory was 0.6 µs; the same shape of call reading system memory was 11.7 µs.

## What this PC allows

Microsoft, [Residency](https://learn.microsoft.com/en-us/windows/win32/direct3d12/residency): the process has a video-memory budget, read with `IDXGIAdapter3::QueryVideoMemoryInfo` for the local segment and the non-local segment. `RegisterVideoMemoryBudgetChangeNotificationEvent` fires when it moves. Going over the budget gets the process frozen, or creation calls failing. `ID3D12Device::MakeResident` and `Evict` are refcounted; an object is resident when it is created, so one `Evict` evicts it. The GPU must be fenced off a non-resident object. `ID3D12Device1::SetResidencyPriority` is a coarse hint for what WDDM demotes first. The high bucket is render-target and depth heaps, plus a size term; everything else starts low. WDDM on this 8 GB card already demotes: VIctory recorded 7.2 to 7.5 GB in use against a 6.9 to 7.1 GB budget, and the picture went white because new textures then waited.

`ID3D12Device3::OpenExistingHeapFromFileMapping` ([docs](https://learn.microsoft.com/en-us/windows/win32/api/d3d12/nf-d3d12-id3d12device3-openexistingheapfromfilemapping)) wraps an existing mapping as a heap in system memory and leaves the CPU able to write it. [Shared heaps](https://learn.microsoft.com/en-us/windows/win32/direct3d12/shared-heaps): a cross-adapter heap lives in `D3D12_MEMORY_POOL_L0`. Microsoft says that pool is not the efficient one on a discrete adapter, and that the GPU's caches may have to be bypassed so other adapters stay coherent. A placed buffer on that heap needs `D3D12_RESOURCE_FLAG_ALLOW_CROSS_ADAPTER`. A texture on it is row-major, one mip. This is a way for the card to read the title's pages. It is not a way to put those pages in VRAM.

VIctory measured the two openings on this PC (`crates/victory-gpu/src/inplace.rs`):

- `OpenExistingHeapFromAddress` takes a whole `VirtualAlloc` and locks every page into the working set. 256 MiB never touched: 70 ms and 256 MB of working set.
- `OpenExistingHeapFromAddress1` takes a committed part.
- `OpenExistingHeapFromFileMapping` takes a `SEC_COMMIT` section and refuses `SEC_RESERVE`. Opening locks nothing: 256 MiB in 0.2 ms, no working set. The heap outlives the view and the section handle.
- The heap that comes back is custom, CPU pages write-back, pool L0, shared and cross-adapter, 64 KiB aligned. `UpdateTileMappings` into it removes the device.
- While a heap opened from an address stands, `VirtualFree` and `VirtualProtect` on those pages fail with error 87.

TZ-VI's probe (`crates/tzvi-mem/src/probe.rs`, `CLAUDE.md` 2026-12-02) did the file-mapping path on the RTX 2080 SUPER: one 16 MiB `SEC_COMMIT` section, a placed buffer, the CPU wrote 1,048,576 bytes, the card copied them, all of them matched, the device stayed, no `UpdateTileMappings`. Commit dropped by 16 MiB for the section and stayed down after the section closed while the device lived. That is the opening that works here. It still leaves the bytes in the PC's memory.

`GetWriteWatch` / `MEM_WRITE_WATCH` is the kernel's dirty bit per 4 KiB page. One call returns the pages written since the last call and clears them. It applies to memory reserved with that flag. A view of physical pages that were not reserved that way has no watch. There is no `D3D12_HEAP_TYPE_GPU_UPLOAD` on this card: that heap needs resizable BAR, and NVIDIA's resizable BAR support starts with the RTX 30 series. CPU writes into VRAM on this machine go through an upload heap or a copy, not through a mapped device-local pointer.

[D3D12 Memory Allocator](https://gpuopen-librariesandsdks.github.io/D3D12MemoryAllocator/html/optimal_allocation.html) (`GPUOpen-LibrariesAndSDKs/D3D12MemoryAllocator`, `D3D12MA::Budget` in `include/D3D12MemAlloc.h`) is the allocation shape, not a guest-memory design. `GetBudget` is `QueryVideoMemoryInfo`. Usage above the budget is how a discrete card demotes resources into system memory or removes the device. The library places small resources in heaps of its own and switches a large one to a committed resource when another heap would cross the budget. `ALLOCATION_FLAG_WITHIN_BUDGET` fails the call instead of crossing it. It does not know which of our copies a draw will read next frame. That choice stays ours; the budget query and the committed-versus-placed split are what we take from it.

## How the other projects do it

### Xenia (Xbox 360)

Xenia's guest has 512 MB of physical memory, and the GPU backend keeps a mirror of that range in one buffer. Shaders fetch vertices from that buffer. The per-draw vertex cache was closed because of the mirror: Triang3l, [xenia-project/xenia#1082](https://github.com/xenia-project/xenia/issues/1082) (2020-06-01), "Physical memory mirroring has been implemented in the Direct3D 12 backend, the cache is not needed anymore."

What decides the upload is the draw. `shared_memory_->RequestRange` is called for each vertex fetch and each memory-export range before the draw (`src/xenia/gpu/d3d12/d3d12_command_processor.cc`, `src/xenia/gpu/vulkan/vulkan_command_processor.cc`). Pages the CPU has written are the ones `PhysicalHeap` marked through access callbacks (`src/xenia/memory.cc`): a watched page is read-only, a write faults, the callback names the physical range, write access comes back. The GPU copy of a page is stale until the next `RequestRange` that covers it. A page nobody draws does not get uploaded.

That is the right granularity for a machine whose GPU cannot see guest RAM. It is a second copy of the whole physical span the GPU might touch, uploaded per dirty page on use. TZ-VI's card can be handed the title's pages directly, so the mirror is only justified for the ranges whose reads are latency-bound. Copying all 10 GB, the way a 512 MB Xbox 360 mirror is cheap, does not fit in 8 GB beside the textures.

### Ryujinx (Switch)

`BufferCache` (`src/Ryujinx.Graphics.Gpu/Memory/BufferCache.cs`, commit `26026d1357`) turns a GPU virtual address into a host buffer and remembers it. `ForceDirty` is how a GPU write, or a constant-buffer update the cache sees, marks guest memory. `CheckModified` is how a later consumer asks whether the GPU changed it. The lookup is cached on the address, because constant buffers are asked about constantly.

The buffer (`src/Ryujinx.Graphics.Gpu/Memory/Buffer.cs`, commit `9839cd56fbab`) tracks the guest range with the CPU's page protection. A buffer larger than one page uses `MultiRegionHandle` (`Ryujinx.Memory/Tracking/MultiRegionHandle.cs`): one handle per granule, inherited across a resize so a game that grows a buffer does not rebuild the watches (commit `12a7a2ead8`, "Inherit buffer tracking handles rather than recreating on resize"). `SynchronizeMemory` asks which granules are dirty and uploads those. A buffer that is dirty on every check becomes volatile (commit `a16682cfd3` on `MultiRegionHandle.cs`): protecting it again would only fault immediately, so the cache assumes it changed and skips the protection. That is the same observation as VIctory's hot blocks, reached by counting checks instead of by a timer.

Ryujinx still has a host GPU buffer per guest range. The protection exists because the Switch GPU's memory is not the PC's. The part to take is the policy: upload on use, granule only, and stop protecting a range that is rewritten every frame.

### yuzu and suyu (Switch)

yuzu's buffer-cache rewrite ([the project's note](https://yuzu-mirror.github.io/entry/yuzu-bcr/)) replaced a stream buffer, which re-uploads on every use, with a page table. Buffers are aligned to 4 KiB. A flat array, 32 MiB of address space wide, maps a CPU page to the buffer that owns it. Each buffer keeps bit arrays of page state (CPU-modified, GPU-modified). A one-byte write uploads one page. Finding the runs is `std::countr_zero` and `std::countr_one` over those bits (`src/video_core/buffer_cache/buffer_cache.h`, commit `f2d3212de97e`).

The Vulkan side creates a device-local `VkBuffer` and copies dirty pages in through a staging buffer, then a barrier (`src/video_core/renderer_vulkan/vk_buffer_cache.cpp`, commit `fcd0925ecff8`). Downloads of GPU writes go the other way and wait. Cached CPU writes (`buffer_base.h`, commit `9d8ca6cc4a`) update the page bits immediately but do not mark the page modified until the command buffer that was using the old bytes has finished. That is how a game can write a page the GPU is still reading without a torn frame.

The stream buffer stayed only for small uploads on non-NVIDIA OpenGL. On NVIDIA the device-local copy won. suyu continues that tree; its public sources do not replace this cache with another design. The lesson for an 8 GB Turing card is the same one PIX already gave: a device-local copy of the pages a draw actually names, dirtied per page, uploaded once per change.

### Dolphin (GameCube and Wii)

Dolphin does not keep the guest's vertex arrays on the GPU. `VertexLoaderManager::RunVertices` (`Source/Core/VideoCommon/VertexLoaderManager.cpp`) reads the arrays the draw names, through `Memory::GetPointerForRange`, and the CPU writes a native interleaved vertex into `VertexManagerBase`'s streaming buffer (`Source/Core/VideoCommon/VertexManagerBase.cpp`). The buffer flushes when it fills or the primitive type changes. The draw command is the list of ranges. There is no protection change on the guest vertex pages, because those pages are read on the CPU at draw time and the GPU never sees them.

Textures are the other tool. `TextureCacheBase::GetTexture` (`Source/Core/VideoCommon/TextureCacheBase.cpp`) hashes the bytes with `Common::GetHash64` (`Source/Core/Common/Hash.cpp`), CRC32 by sampling when the CPU has it, and uses the hash as the cache key. A full protection scheme is not how a texture is invalidated. EFB copies stay on the GPU and are hashed before they are dropped, because a GPU copy cannot be rebuilt from a stale hash.

`MemoryWatcher` in `Source/Core/Core/Core.cpp` is a debugger that steps once a frame. It is not the coherency mechanism.

Dolphin can do the vertex path because it is inside the draw-command decoder and the vertex format is small and known. TZ-VI's title already built GPU addresses and issued indirect draws. Re-decoding those draws on the CPU would add a pass the PIX frame does not have time for. What carries over is the rule: the command that names an address is the signal, and bytes nobody named are not touched.

### RPCS3 (PS3)

RSX cached surfaces are `buffered_section` (`rpcs3/Emu/RSX/Common/texture_cache.cpp`, tree `02eb5492`). A range shorter than 4 KiB is tracked by a hash. A longer range is locked with `rsx::memory_protect` on its page span. Locking one surface at a time undoes the previous lock, so a frame that uploads many textures locks, unlocks, and locks again. kd-11, [rpcs3/rpcs3#16352](https://github.com/RPCS3/rpcs3/pull/16352) (merged `30ca2370ab1d`, 2024-12-16), queues the protection changes and applies them once, when the frame is ready to render. The note on that pull request: id Tech 5 stopped stuttering to single-digit frame rates. The cost was the pattern of the calls, not the amount of data.

`VKDMA.cpp` treats a block just acquired from the DMA pool as dirty, because the host write and the GPU copy cannot be ordered more finely without clobbering an upload that has not landed. GPU writes to host memory go through a DMA mapping and a fence (`VKTextureCache.cpp`, `dma_transfer`).

RPCS3 is the closest measured argument for fewer protection calls. VIctory's 530 to 600 `VirtualProtect`s a frame are the same shape, and the kernel lock makes batching them less useful than not making them.

### vkd3d-proton, DXVK, Proton

These are not guest-memory mirrors. The application already created the Direct3D resource, and the translator's job is to put that resource in Vulkan memory. Proton is the container that runs DXVK (Direct3D 9, 10 and 11) and vkd3d-proton (Direct3D 12). It does not add a third allocator.

vkd3d-proton's heap setup (`libs/vkd3d/heap.c`, tree `f7fcd3b5`) stores a residency priority and turns on dynamic residency only when `VK_EXT_pageable_device_local_memory` is present, the allocation is not a suballocation, and the memory is device-local. A heap created with `D3D12_HEAP_FLAG_DENY_NON_RT_DS_TEXTURES` (a render-target heap) starts at high priority. [PR 1543](https://github.com/HansKristian-Work/vkd3d-proton/pull/1543) (merged `ff665a37352a`, 2023-05-16) is the reason: without pageable device-local memory, a render target that WDDM spills to system memory stays there. With a priority, it can come back when room returns. Their `OpenExistingHeapFromFileMapping` test (`tests/d3d12_win32_exclusive.c`, tree `753e42d0`) checks the shared and cross-adapter flags and then copies out. On this NVIDIA card the TZ-VI probe is the result that counts: the bytes matched.

DXVK's allocator (`src/dxvk/dxvk_memory.cpp`) reads `VK_EXT_memory_budget`, subtracts the driver's own use from the heap budget, and on a discrete GPU keeps a reserve of about one percent of the heap (clamped to a chunk) so a driver allocation can still succeed. Unified-memory devices do not take that path. The reserve is the same idea as VIctory's texture line keeping 1.25 GiB free on an 8 GB budget, except it is a fraction of whatever `QueryVideoMemoryInfo` says, so it is the same code on an 8 GB card and a 32 GB card.

The design these three share, and the one TZ-VI should copy, is that a resource the GPU reads is the GPU's resource. A second copy exists only for a transfer in flight.

### The VIctory forks

Belobug's `inplace.rs` is the file VIctory's comments were taken from (the mirror at the PortWatch tree `3920dc26bf99` matches `VIctory-NVIDIA-main/crates/victory-gpu/src/inplace.rs`). `VICTORY_INPLACE` 1 opens a window of private committed memory as a host heap. 2 does title buffers too, except the big ones already on the card. The page pool is refused while it is a `SEC_RESERVE` section. Belobug's AMD notes (README, 2026-11-26, RX 7900 XTX, 24 GB): the street went from 57–75 ms to about 45 ms after renderer patches, with about 30 GB private and 10.5 GB of VRAM. That card has room for a mirror. This one does not.

Mandy ([SomphHail/Mandy](https://github.com/SomphHail/Mandy)) is built on that AMD line and measured on an RTX 3060 12 GB. After pipelines were warmed, the world was 2.8–3.5 fps, VRAM full (about 10 of 11 GB) with 7–9 GB spilled into the PC's memory, and textures evicted and loaded again. Mandy's own statement of the limit is video memory, not the shader compiler.

foxhound ([readmet3xt-lab/foxhound](https://github.com/readmet3xt-lab/foxhound)) states the current model in the README: "Console memory the GPU reads is mirrored into host resources." That is the host-copy path. Its status notes are about one title on NVIDIA cards; they do not describe an in-place heap.

ReVIctory ([ReTerryDavis/ReVIctory](https://github.com/ReTerryDavis/ReVIctory), README as of 2026-11-29, RX 9070 XT, 16 GB, 64 GB RAM) keeps a software page table as the default for the title's 64 KiB remaps, evicts above 85% of the budget, and leaves a gap so a texture can be created while another is released. Driving was 25–30 fps, the preparing thread 25–35 ms, the card 85–95% busy. Each instance commits about 30 GB. Pull request 3 (open, 2026-11-30) cuts large title allocations into 64 MB sections so a mapping change is not one giant section. That is a loader change, and it matches the `SEC_COMMIT` piece size TZ-VI already uses (16 MiB), for a different reason: a section small enough to open, close, and count.

Leila ([tshadofr/Leila](https://github.com/tshadofr/Leila)) publishes a launcher and a prebuilt executable. Release 1.0.0 says the engine work includes "lighter CPU work per frame (buffer tracking and refreshes)" and "no green or black textures on 8 GB cards." The repository's README does not contain the memory algorithm; the engine is a cloned tree plus patches applied at build time. There is nothing there to cite as a design. An 8 GB card in its table (RTX 2060 SUPER, 16 GB RAM) is listed at 8–15 fps.

## What VIctory does

`crates/victory-gpu/src/watch.rs` is the coherency file. Two mechanisms:

- Memory reserved with `MEM_WRITE_WATCH` (the xmem path) has a kernel dirty bit per 4 KiB page. `GetWriteWatch` returns the written pages and clears the bits. Overlapping host copies share a journal so one ask serves all of them.
- A view of physical pages cannot be write-watched. `MEM_WRITE_WATCH` is a `VirtualAlloc` flag on private memory. A view of a section does not take it, and the title's physical pages have to be section views because one page is mapped at several addresses (`watch.rs`). The copy makes each 64 KiB block read-only. A vectored exception handler notes the block and restores write access. The block is clean only while every view of that page is read-only. `PAGE` is 64 KiB because a finer unit cost more than the copies it saved. `VICTORY_GUARD_HOT` was tried at 200 ms and taken back the same day: release run 232042, the refreshes went from 14–19 ms a frame to 26–30 and the submitting thread from 42–50 ms to 63–65. A resting block of the busiest memory is copied at every refresh, which cost more than the protections it saved. It is off unless `TZVI_GUARD_HOT` is set. The 50 ms trial (run 221045) had not helped either: a frame was 50–60 ms, so the block was guarded again before the next write.

`shadow.rs` makes the host copy on first use of a title buffer or a window, and a device-local side when the card policy allows. `card_late_windows` moves the most-asked windows onto the card and points the old copy's later refreshes at the new one (`Shadow::successor`). On this card, windows idle 10 s hand their card room on. `VICTORY_CARD_ALL` gives a refused copy a second system-memory side. `VICTORY_INPLACE_VIEW` defaults on in the current tree for page-pool windows that would otherwise stay in system memory; the big buffers the card policy keeps are not placed, because "they are read too often to stay in the PC's."

The ledger (`budget.rs` in the plan, the `memory ledger:` line in the runs above) names texture blocks, windows, title-buffer copies, targets, ray tracing, host copies, and the process. It does not yet decide. The plan in that `CLAUDE.md` ("Patching the title for memory") is the one this design keeps: every allocation already comes through our `XMem*` hooks, the title's memory type and protection already say who reads the pages, and a byte patch of the title is the last resort. `XMemGetWorkingSetStatistics` used to answer with the whole process's commit, so the title thought it was over budget before the world loaded (run 091752: limit 7,776 MB, used 7,838 MB). `VICTORY_TITLE_USED=own` answers with the title's own blocks. Whether the streamer behaves differently has not been measured.

TZ-VI today is that host, renamed. `tzvi-mem` records the `XMem` calls and can open a `SEC_COMMIT` section. Placement of the title's pages is not on. A cold-copy change, not yet timed in the street, lets an idle title-buffer copy leave the card and stay in a system-memory buffer. That is a third copy leaving VRAM, which is the 111 to 188 ms direction if the buffer is one a later draw reads. It is not this design. This design does not ship another step of it.

## Design

Three homes, one rule.

| Home | What lives there | Why |
|---|---|---|
| The title's pages, opened with `OpenExistingHeapFromFileMapping` | Pages the CPU writes and the GPU rarely reads, and the source of a texture that will be detiled | No host copy, no guard. The card reads them over PCIe, which is acceptable when the read is not on the indirect chain. |
| One device-local copy | Ranges a draw names on consecutive frames: indirect arguments, indices, vertices, constants on that chain | PIX: 11.7 µs against 0.6 µs. This is the frame rate. |
| Nothing | Pages no draw has named | They stay the title's. A host copy is not made ahead of a bind. |

The card's budget is `QueryVideoMemoryInfo` of the local segment, read when it changes. One owner spends it, in this order, as a fraction of that budget so the same code runs on 8 GB and on 32 GB:

1. The device-local copies of ranges named on consecutive frames, and the render targets. High residency priority. These are not evicted to make room. VIctory already measured that eviction.
2. Textures, up to the line that leaves the reserve DXVK keeps (a small fraction of the budget) and the room for the copies in (1).
3. The rest. Ray tracing stays off, so it has no budget.

In-place pages are on the non-local segment. They count against commit and against the non-local budget, not against the 6.8 GB the textures and the hot copies share.

Finding writes:

The CPU sees the addresses it binds: descriptor-heap slots a draw reads (`draw.rs` `readable`), root CBV/SRV/UAV addresses, and vertex and index buffer views. It does not see the vertex and index addresses inside an indirect argument buffer. The culling pass writes those arguments on the card. The CPU sees the argument buffer's own address, and the count buffer's. Step 1 counts that set and says what fraction of the host-copy bytes it is. If most of the bytes are outside it, the indirect chain is the unexplained part, and reading the argument buffers back a frame later is step 1b.

`GetWriteWatch` stays the tool for private `VirtualAlloc` memory that already has the flag. It is not a tool for a section view. The 174 MB heap that is refreshed about 14 times a frame is a physical-page view, which is why it has no watch and why 530 to 600 blocks are made read-only a frame.

Textures. The title's tiled pages stay in the opened section. A compute detile reads them and writes a device-local texture. TZ-VI already matched a 128×64 RGBA `64KB_D` detile on this card (`tzvi-diff-formats`, 32,768 bytes) when `dxcompiler.dll` and the adapter are present. BCPack stays on the CPU: one stream is one rANS state and one history, so it stays on one thread, and independent blocks are the parallel work. The one-core medians were not faster than `vi-ref-formats`; the 16-core line was the gain. The decoded bytes go to the card and are not kept as a second host copy.

What we will not do: send a range that draws name every frame back to system memory to free VRAM. Run 235455 is the measurement. A range that has not been named for a long time may drop its device-local copy, and the next time a draw names it the copy is made again before that draw's reads. Dropping it with no way back is the spill vkd3d-proton's PR 1543 describes, and it is how an 8 GB card stays slow after the camera turns.

### Steps, each one a run

Each step is one change, one release build, one street run beside `TZ-victory.exe` in the same spot. F1 stays as it is. Ray tracing stays off. The picture is looked at. The log line is the measurement. No number in a later note is from this document.

1. A ledger line only. Of the host copies, the megabytes a CPU-visible bind named in the finished frame, the megabytes of those also named in the frame before or the frame after, and the megabytes never named that way. Nothing moves. The bind is a descriptor a draw reads, a root CBV/SRV/UAV, a vertex or index view, or the indirect argument or count buffer. The line says so, and it says that the vertex and index addresses inside arguments the card wrote are not in the count. If the never-named megabytes are most of the host copies, step 1b is a readback of those argument buffers one frame later. Compared with pid 26532's frame time: this step must not change it.

   The first street minute of that line (pid 12460, `tzvi-play-20261202-234948-12460.log`) counted the whole copy whenever any view named it. At 23:50:56, named 4,190 MB (4,050 on two frames in a row), never 24 MB, alive 5,164 MB, 21.8 fps, 3,767 draws. About 950 MB of the alive copies had been named in an earlier frame and not in that one. The copies average about 3.4 MB, so the whole-copy count is not the hot set. At 23:57, still that process, named about 4,850 MB a frame (about 4,700 on two frames in a row), never 18 MB, 14–15 fps (65–72 ms). The log stopped at 23:57:58. The next line keeps those whole-copy numbers and adds the bytes the views cover: each descriptor's and vertex or index view's start and size, and each root constant buffer capped at 64 KB, merged so an overlap counts once, for the finished frame and for the bytes covered on two frames in a row. A root SRV or UAV has no size, so it is a count of addresses and of the copies those addresses sit on, and it adds no length. The indirect argument and count buffers still name the copy and add no covered bytes. That line is log-only and is not in pid 12460.
2. Compare the ranges a submission's CPU-visible binds name, and stop making those blocks read-only. This is the way that works on a section view. The other two do not, on the numbers already measured. Guarding only the hot set is what the refresh already does: the 530 to 600 blocks a frame are that set, on the 174 MB physical-page heap, and they are the ping-pong (written, faulted open, made read-only again). Cutting the guard to that set does not remove those calls. `GUARD_HOT`, which left the rewritten blocks open and copied them every refresh, was the other form of "guard less" and it moved refreshes from 14–19 ms to 26–30 ms (run 232042). Private `MEM_WRITE_WATCH` memory is the kind the title does not map twice, and the census can say how many megabytes that is, but the heap that costs the 13–35 ms is a section view, so a watch on the private kind does not touch it. The compare is the one that replaces the protection. The refresh already copies 13–23 MB in 1.6–3.4 ms after the kernel was asked about 1.1–1.2 GB. Step 2 compares those bound ranges and does not call `VirtualProtect` on them. The check is the "blocks made read-only" line falling, the copied megabytes staying near 13–23, and the frame time not taking the 26–30 ms path. Ranges the CPU cannot see wait for step 1b.
3. One cold kind, chosen from step 1's never-named megabytes, opened in place. No device-local copy, no guard. The proof is host-copy megabytes down, frame time not up, the picture the same. `UpdateTileMappings` is not called. If `VirtualFree` or a remap fails, the heap is closed and the copy path stays for that kind.
4. Ranges the CPU named on two consecutive frames get one device-local copy, kept. The indirect chain joins them only after step 1b has shown its addresses. The proof is the card's time in that spot against `TZ-victory.exe`, and a count of indirect executions still reading system memory. The PIX split (47.6 ms against 1.4 ms) is the shape to look for. These copies are above textures in the budget. If the budget refuses one, the log says so and the range stays as it was.
5. One texture format detiled on the card from the opened pages, BCPack of independent blocks on the threads already measured. The proof is textures-waiting and the host texture-copy megabytes, and a picture check against the CPU detile. A mismatch is a failed step.

### Risks

- An in-place heap is system memory. Using it for the indirect chain reproduces the 47.6 ms. Step 4 is what prevents that, and step 3 must not pick that set.
- A heap opened from an address rejects `VirtualProtect` and `VirtualFree`. The title remaps 64 KiB pages while it streams. The file-mapping heap survives an unmap of a view; a placed resource over pages the title then replaces is the device-removed case. Step 3 is one kind, and it stops on the first failed remap.
- `UpdateTileMappings` on this heap removed the device when VIctory tried it. It stays uncalled.
- `GetWriteWatch` does not apply to a section view. Step 2 does not use it there. A compare of a range the CPU did not bind misses a write the indirect arguments will read. That range waits for step 1b.
- A GPU write through an unordered view is not a CPU write, so the watch does not see it. The copy path already treats those ranges as written by the card. An in-place UAV has to be ordered with the same barrier, or the CPU will read a half-written page.
- Staying under the local budget is the difference between a texture waiting and WDDM paging the hot copy out. The owner in this file is the thing that enforces it. Until step 4, the current caps stay.

## Credits

The measurements are VIctory's and TZ-VI's, GPL-3.0-or-later. The in-place rules in `inplace.rs` come from Belobug/VIctory-Belobug-AMD. Xenia's shared-memory mirror and `RequestRange` are Triang3l's D3D12 backend. Ryujinx's granular handles and the volatile flag are its `Ryujinx.Memory.Tracking` and `BufferCache`. yuzu's page-table buffer cache is the rewrite described in its buffer-cache note and `src/video_core/buffer_cache`. Dolphin's vertex streaming and texture hash are `VertexManagerBase` and `TextureCacheBase`. RPCS3's batched protection is kd-11's RSX change. vkd3d-proton's residency priorities and DXVK's budget reserve are their allocators. D3D12MA's budget and committed-versus-placed split are GPUOpen's. Mandy, foxhound, ReVIctory and Leila are cited for what their public READMEs and release notes say, and not for code this tree copies.
