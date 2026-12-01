# Building `victory.exe`

How to build the layer from this repository on Windows. Nothing from the game is in the repository and
nothing of it is needed to build: you only need your own dump to *run* it.

## What you need

| | |
|---|---|
| Windows | 10 or 11, x64 |
| Rust | from [rustup.rs](https://rustup.rs). The toolchain is pinned in `rust-toolchain.toml` (1.98.1, `x86_64-pc-windows-msvc`); rustup fetches it on the first build |
| C++ tools | [Visual Studio Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) with **"Desktop development with C++"** (MSVC and a Windows SDK) |
| Disk | about 15 GB free for `target\` |
| RAM | 16 GB or more free while building: the release build is optimised as one unit (`lto = "fat"`, `codegen-units = 1`) and its last step needs several GB. Close the game while building |

## Build

In PowerShell, from the repository's folder:

```powershell
cargo build --release --locked -p victory
```

The result is `target\release\victory.exe`. The first build takes 10 to 20 minutes; later ones about 4
(most of it the final link).

`--locked` matters: `Cargo.lock` is part of the translator's fingerprint (`crates/victory-gpu/build.rs`), so
a changed lock file makes every user's shader cache start over.

### The diagnostics build (optional)

```powershell
cargo build --locked --profile diag -p victory --features diagnostics
```

The result is `target\diag\victory.exe`. It is slower: it counts and times far more (frame timelines, GPU
timing with `VICTORY_GPU_TIMING=1`, captures, replays) and logs below INFO. Use it to measure, not to play.

## Install

Copy `target\release\victory.exe` into **your** dump's folder, beside `game_scarlett_master.exe`, and start
it there (a double click runs `victory.exe play`). Keep the dump outside this repository: the tools refuse
paths inside it.

A changed translator (anything under `crates/victory-shader`, or `Cargo.lock`) gives the shaders a new
fingerprint: the first start after it translates and builds them again (the preload screen). The shader cache
of an earlier build is set aside, not deleted, and comes back if that build is started again.

Vendor files are never in the repository; fetch them once:

```powershell
.\Get-NVIDIA-DLSS.cmd      # Streamline / DLSS
.\Get-AMD-FSR.cmd          # FidelityFX (FSR 3 frame generation)
victory.exe get-d3d12      # the D3D12 Agility runtime, on Windows 10
```

## Check before you commit

What CI runs (`.github/workflows/ci.yml`):

```powershell
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --all-features --locked -- -D warnings
cargo test --workspace --locked
cargo xtask policy
```

Narrower while working: `cargo test -p victory-gpu --lib`, `cargo test -p victory-shader --lib`,
`cargo clippy -p victory-gpu --all-targets -- -D warnings`.

On a PC with a graphics card, victory-gpu's tests use the real card, and many of them at once on one device
can bring the test process down. On an RTX 2080 SUPER two of them fail and break the device for the tests
after them: `host::card_steps::tests::scoped_uav_barriers_sync_multilevel_uav_writes_on_gpu` ends the
process (`0xc0000409`), and `host::upq::tests::uploads_preserve_bytes_and_reuse_only_after_drawing` reads
zeros back. Leave them out there:

```powershell
cargo test -p victory-gpu --lib --locked -- --skip card_steps --skip host::upq
```

On CI (no card) they return early.

Never run `cargo fmt` here: the tree is not rustfmt-clean and there is no format gate (`AGENTS.md`).

## Looking at a shader's translation

`crates/victory-shader/tests/dump.rs` translates shaders named by hash from your run's pipeline book and
writes the DXIL to a folder **outside** the repository:

```powershell
$env:VICTORY_DUMP_BOOK   = "$env:LOCALAPPDATA\victory\cache\pipelines\known-shaders.bin"
$env:VICTORY_DUMP_HASHES = "7b2c3c1db2298f44,8bbcbda6008eaa37"
$env:VICTORY_DUMP_DIR    = "$env:TEMP\victory-shaders"
$env:VICTORY_HOST_WAVE   = "32"
cargo test -p victory-shader --release --test dump -- --ignored --nocapture
& "C:\Program Files (x86)\Windows Kits\10\bin\10.0.26100.0\x64\dxc.exe" -dumpbin "$env:TEMP\victory-shaders\7b2c3c1db2298f44.dxil"
```

`victory.exe shader-info --disasm <file>.container` lists the native GFX10 code of the same shader.
