//! The run's numbers on the picture, in every build (`VICTORY_PANEL=1`; off
//! by default; F3 or the settings menu shows and hides it while our window
//! has the focus; the time spent recording is counted in diagnostics builds
//! only): a glass card in the upper left corner of what is shown, so that a
//! screenshot carries them, with what it costs itself on the submitting
//! thread. The frame rate large, whether it holds 30, a graph of it; tiles
//! with graphs for the card, the CPU and both memories; the shaders still
//! being made or that they are ready; the textures and the memory left
//! (`ui.rs` paints it). Made again twice a second from the counters of the
//! frame-rate line, memory and textures; a frame itself only draws the card's
//! texture over the swap chain's buffer, behind the title's picture: saved
//! frames and the frame recorder see the title's own. The F2 box (what limits
//! the frame rate) and the start's notice are cards of the same kind.

use std::sync::{Once, OnceLock};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_F3, VK_F7, VK_F8};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

#[cfg(test)]
use super::font::glyph;
use super::ui::Rgba;
use super::{Host, HostList};

/// How often the numbers change.
const EVERY: Duration = Duration::from_millis(500);

/// The panel's graphs ([`Panel::history`]): frames a second (of 60), the card's busy share,
/// the game's CPU, the card's memory and the PC's (shares of their whole).
const SERIES: usize = 5;
/// Samples each graph keeps: two minutes at [`EVERY`].
const HISTORY: usize = 240;

fn asked() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::switch::on("VICTORY_PANEL"))
}

/// Whether it is shown now.
pub(super) fn shown() -> &'static AtomicBool {
    static SHOWN: OnceLock<AtomicBool> = OnceLock::new();
    SHOWN.get_or_init(|| AtomicBool::new(asked()))
}

/// F3 was pressed since the last call, with one of our windows in front.
fn pressed() -> bool {
    static DOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: a plain query.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_F3)) } < 0;
    if DOWN.swap(down, Ordering::Relaxed) || !down {
        return false;
    }
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// The F3 key, gathered on a thread of its own every 10 ms: a frame lasts
/// 50 ms and more, and a short press would fall between two presents and
/// never toggle the panel (the settings menu's keys run on one for the
/// same reason).
fn watch_f3() {
    static WATCH: Once = Once::new();
    WATCH.call_once(|| {
        let _ = std::thread::Builder::new().name("panel keys".into()).spawn(|| loop {
            std::thread::sleep(Duration::from_millis(10));
            if pressed() {
                shown().fetch_xor(true, Ordering::Relaxed);
            }
        });
    });
}

/// F8 or F7 was pressed since the last call, with one of our windows in
/// front: the flush it asks for (`crate::resource::ask_flush`).
fn flush_pressed() -> Option<u8> {
    static DOWN: [AtomicBool; 2] = [const { AtomicBool::new(false) }; 2];
    let mut asked = None;
    let keys = [
        (VK_F8, crate::resource::FLUSH_SOFT),
        (VK_F7, crate::resource::FLUSH_HARD),
    ];
    for (was, (key, kind)) in DOWN.iter().zip(keys) {
        // SAFETY: a plain query.
        let down = unsafe { GetAsyncKeyState(i32::from(key)) } < 0;
        if !was.swap(down, Ordering::Relaxed) && down {
            asked = Some(kind);
        }
    }
    let kind = asked?;
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    (process == std::process::id()).then_some(kind)
}

/// The counters read for it. They grow, and go back to 0 with the frame-rate
/// line (right behind a look of ours).
#[derive(Clone, Copy, Default)]
struct Counters([u64; COUNTERS]);

const COUNTERS: usize = 11;

impl Counters {
    fn now() -> Counters {
        use super::{CARD_CLOCK_US, COPY_BACK, PREPARING};
        #[cfg(feature = "diagnostics")]
        let recording = crate::copystat::peek(crate::copystat::C::RecordNs);
        #[cfg(not(feature = "diagnostics"))]
        let recording = 0;
        let get = |a: &std::sync::atomic::AtomicU64| a.load(Ordering::Relaxed);
        Counters([
            super::worked(),
            get(&CARD_CLOCK_US[0]),
            get(&CARD_CLOCK_US[1]),
            get(&CARD_CLOCK_US[2]),
            get(&PREPARING[3]),
            get(&COPY_BACK[0]),
            get(&COPY_BACK[1]),
            get(&crate::shadow::CARD_STATS[0]),
            crate::draw::dropped_now(),
            recording,
            crate::draw::drawn(),
        ])
    }

    /// What came since `before`, per frame.
    fn since(self, before: Counters, frames: f64) -> [f64; COUNTERS] {
        let mut out = [0.0; COUNTERS];
        for (i, out) in out.iter_mut().enumerate() {
            let (was, is) = (before.0[i], self.0[i]);
            *out = if is >= was { is - was } else { is } as f64 / frames;
        }
        out
    }
}

/// The process's memory in bytes: in physical memory, and committed
/// (private bytes).
pub(super) fn process_memory() -> (u64, u64) {
    use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;
    let mut c = PROCESS_MEMORY_COUNTERS {
        cb: size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
        ..Default::default()
    };
    // SAFETY: our own process and a sized structure.
    unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c, c.cb) };
    (c.WorkingSetSize as u64, c.PagefileUsage as u64)
}

/// The PC's memory in bytes: physical free and in all, and what is left to
/// commit before the system's limit.
fn pc_memory() -> (u64, u64, u64) {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    // SAFETY: plain data the call fills in.
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    // SAFETY: a sized structure.
    unsafe { GlobalMemoryStatusEx(&mut m) };
    (m.ullAvailPhys, m.ullTotalPhys, m.ullAvailPageFile)
}

/// CPU time in 100 ns units: this process's (kernel and user), and the
/// whole PC's idle and busy-or-idle (kernel, which holds idle, and user).
fn cpu_times() -> (u64, u64, u64) {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, GetSystemTimes};
    let t = |f: FILETIME| (u64::from(f.dwHighDateTime) << 32) | u64::from(f.dwLowDateTime);
    let z = || FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut created, mut exited, mut kernel, mut user) = (z(), z(), z(), z());
    // SAFETY: our own process; room for the answers.
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut created, &mut exited, &mut kernel, &mut user) };
    let (mut idle, mut sys_kernel, mut sys_user) = (z(), z(), z());
    // SAFETY: room for the answers.
    unsafe { GetSystemTimes(&mut idle, &mut sys_kernel, &mut sys_user) };
    (t(kernel) + t(user), t(idle), t(sys_kernel) + t(sys_user))
}

/// The game's and the PC's CPU use in percent between two [`cpu_times`]
/// `seconds` apart on `cores` logical processors.
fn cpu_percent(before: (u64, u64, u64), now: (u64, u64, u64), seconds: f64, cores: f64) -> (f64, f64) {
    let ours = now.0.saturating_sub(before.0) as f64 / 1e7;
    let game = 100.0 * ours / (seconds * cores).max(1e-9);
    let (idle, all) = (now.1.saturating_sub(before.1) as f64, now.2.saturating_sub(before.2) as f64);
    let pc = if all > 0.0 { 100.0 * (all - idle) / all } else { 0.0 };
    (game.clamp(0.0, 100.0), pc.clamp(0.0, 100.0))
}

/// What the panel says of the PC beside the run's counters.
#[derive(Clone, Copy, Debug, Default)]
struct Pc {
    cpu_game: f64,
    cpu_pc: f64,
    free: u64,
    total: u64,
    commit_left: u64,
}

/// Show the applied mode and, when the backend reports it, the last present count.
fn generated(fps: f64, reading: crate::streamline::FramegenReading) -> String {
    use crate::streamline::FramegenReading;
    match reading {
        FramegenReading::Off => "FRAME GEN OFF".to_owned(),
        FramegenReading::Dlss(None) => "FRAME GEN ON  WAITING FOR PRESENT".to_owned(),
        FramegenReading::Dlss(Some(per)) => {
            format!("FRAME GEN ON {per}X  SHOWN {:.1} FPS", fps * f64::from(per))
        }
        FramegenReading::Fsr => "FSR 3 FRAME GEN ON  TARGET 2X".to_owned(),
    }
}

/// The upscaling line: DLSS's mode and preset, or that the title's own
/// upscaling runs.
fn upscaler(dlss: Option<(&str, Option<char>)>) -> String {
    match dlss {
        Some((mode, Some(preset))) => format!("DLSS {mode}  PRESET {preset}").to_uppercase(),
        Some((mode, None)) => format!("DLSS {mode}").to_uppercase(),
        None => "DLSS OFF  THE TITLE UPSCALES".to_owned(),
    }
}

/// What the panel shows, read twice a second.
#[derive(Clone, Debug, Default)]
struct Readings {
    fps: f64,
    ms: f64,
    worst: f64,
    gpu_ms: f64,
    wait_ms: f64,
    draws: f64,
    dropped: f64,
    /// The game's own memory, the card's (budget, in use, shared), in bytes.
    private: u64,
    budget: u64,
    used: u64,
    shared: u64,
    pc: Pc,
    console: &'static str,
    picture: String,
    upscaler: String,
    framegen: String,
    rays: &'static str,
    /// What the panel takes of a frame, in microseconds.
    cost: f64,
    /// Shaders (host pipelines) queued and not made yet, and made since the start.
    shaders_waiting: u64,
    shaders_made: u64,
    /// TEXTURE QUALITY, and the textures made whole in the PC's memory for want of the
    /// card's room (`crate::resource::full_in_pc`) and their bytes.
    quality: &'static str,
    pc_textures: u64,
    pc_texture_bytes: u64,
}

/// The readings. `c`: [`Counters`] per frame, `ms` a frame's time, `worst`
/// the longest frame's, `cost` what this takes of a frame, in microseconds,
/// `output` the picture's size.
fn readings(c: &[f64; COUNTERS], ms: f64, worst: f64, cost: f64, pc: Pc, output: (u32, u32), host: &Host) -> Readings {
    let (_, private) = process_memory();
    let [budget, used, _, shared] = host.video_memory().unwrap_or_default();
    let idle = (c[1] / 1e3).min(ms);
    let fps = 1e3 / ms.max(0.001);
    let console = match crate::console::current() {
        crate::console::Console::SeriesS => "Series S",
        crate::console::Console::SeriesX => "Series X",
    };
    let dlss = crate::streamline::upscaled_lately();
    let size = |[w, h]: [u32; 2]| format!("{w}x{h}");
    let picture = match dlss {
        Some((_, scene, out, _)) => format!("{} -> {}", size(scene), size(out)),
        None => size([output.0, output.1]),
    };
    // Which ray tracing runs: the card's own (DXR, `VICTORY_HW_RT=1`), ours
    // in shaders (`VICTORY_BVH_BUILDER=1`), or none.
    let rays = if crate::hwrt::active() {
        "Ray tracing: hardware"
    } else if std::env::var_os("VICTORY_BVH_BUILDER").is_some_and(|v| v == "1") {
        "Ray tracing: software"
    } else {
        "Ray tracing off"
    };
    Readings {
        fps,
        ms,
        worst,
        gpu_ms: ms - idle,
        wait_ms: c[3] / 1e3,
        draws: c[10],
        dropped: c[8],
        private,
        budget,
        used,
        shared,
        pc,
        console,
        picture,
        upscaler: sentence(&upscaler(dlss.map(|(mode, _, _, preset)| (mode, preset)))),
        framegen: sentence(&generated(fps, crate::streamline::framegen_reading())),
        rays,
        cost,
        shaders_waiting: crate::pipeline::making(),
        shaders_made: crate::pipeline::made(),
        quality: crate::resource::texture_quality().name(),
        pc_textures: crate::resource::PC_TEXTURES[0].load(Ordering::Relaxed),
        pc_texture_bytes: crate::resource::PC_TEXTURES[1].load(Ordering::Relaxed),
    }
}

/// `TEXT IN CAPITALS` as `Text in capitals`, keeping the names that are
/// capitals (DLSS, FSR, FPS) and multiples (2X).
fn sentence(text: &str) -> String {
    let words: Vec<String> = text
        .split(' ')
        .map(|word| if matches!(word, "DLSS" | "FSR" | "FPS" | "DXR") || word.len() == 1 { word.to_owned() } else { word.to_lowercase() })
        .collect();
    let joined = words.join(" ");
    let mut chars = joined.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
}

/// The panel's size in pixels for a picture `height` lines high.
fn panel_size(height: u32) -> (u32, u32) {
    let u = unit(height);
    ((236.0 * u) as u32, (288.0 * u) as u32)
}

/// Pixels to the panel's unit: one at 540 lines, two at 1080.
fn unit(height: u32) -> f32 {
    (height as f32 / 540.0).max(1.0)
}

/// `n` with a comma every three digits.
fn thousands(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, d) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(d);
    }
    out
}

/// The panel, painted. At the top the frame rate, large in its colour, whether it holds 30,
/// the frame's time and the worst one, and a graph of it (two minutes, the line at 30). Then
/// four tiles, each a reading and a graph of it: the card, the CPU, the card's memory and the
/// PC's. Then the shaders: how many are still being made, or that they are ready. Then what
/// runs and the memory beside it.
fn paint(r: &Readings, history: &[Vec<f32>], height: u32) -> super::ui::Canvas {
    use super::ui::{Canvas, Face, Font, fill_colour, fps_colour, palette::*};
    let u = unit(height);
    let (w, h) = panel_size(height);
    let mut c = Canvas::new(w, h);
    let (wf, hf) = (w as f32, h as f32);
    c.round_rect_with(0.0, 0.0, wf, hf, 10.0 * u, |t| GLASS_TOP.mix(GLASS, t * 1.3).alpha(0.93));
    c.round_rect_with(0.0, 0.0, wf, 40.0 * u, 10.0 * u, |t| fps_colour(r.fps).alpha(0.10 * (1.0 - t)));
    c.round_outline(0.0, 0.0, wf, hf, 10.0 * u, 1.0, EDGE);
    let px = |v: f32| (v * u).round() as u32;
    let (huge, value, bold, small, tiny) = (
        Font::get(Face::Bold, px(24.0)),
        Font::get(Face::Bold, px(10.5)),
        Font::get(Face::Bold, px(8.0)),
        Font::get(Face::Sans, px(7.6)),
        Font::get(Face::Bold, px(6.4)),
    );
    let pad = 10.0 * u;
    let right = wf - pad;
    let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
    let share = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f64 / b as f64 };
    let series = |i: usize| history.get(i).map_or(&[][..], Vec::as_slice);

    // The frame rate, and whether it holds the title's 30.
    let colour = fps_colour(r.fps);
    let end = c.text(huge, pad, 4.0 * u, &format!("{:.0}", r.fps), colour);
    c.text(bold, end + 3.0 * u, 4.0 * u + (huge.ascent - bold.ascent) as f32, "FPS", DIM);
    let (status, tone) = if r.fps >= 29.5 { ("STEADY 30", GOOD) } else if r.fps >= 20.0 { ("UNDER 30", FAIR) } else { ("WELL UNDER 30", BAD) };
    let sw = tiny.width(status) + 10.0 * u;
    c.round_rect(right - sw, 7.0 * u, sw, 11.0 * u, 5.5 * u, tone.alpha(0.18));
    c.text(tiny, right - sw + 5.0 * u, 7.0 * u + (11.0 * u - tiny.height as f32) / 2.0, status, tone);
    c.text_right(small, right, 21.0 * u, &format!("{:.1} ms  |  worst {:.0} ms", r.ms, r.worst), DIM);

    // Its graph.
    let (gx, gy, gw, gh) = (pad, 36.0 * u, wf - 2.0 * pad, 30.0 * u);
    c.round_rect(gx, gy, gw, gh, 5.0 * u, TRACK.alpha(0.05));
    c.dashed(gx + 2.0 * u, gy + gh * 0.5, gw - 4.0 * u, 3.0 * u, FAINT.alpha(0.7));
    c.text_right(tiny, gx + gw - 3.0 * u, gy + gh * 0.5 - tiny.height as f32, "30", FAINT);
    c.text(tiny, gx + 3.0 * u, gy + 2.0 * u, "60", FAINT.alpha(0.6));
    c.graph(gx + 1.0, gy + 2.0 * u, gw - 2.0, gh - 3.0 * u, series(0), (1.0 * u).max(1.0), colour);

    // The tiles.
    let gpu_share = r.gpu_ms / r.ms.max(0.001);
    let ram_in_use = r.pc.total.saturating_sub(r.pc.free);
    let tiles: [(&str, String, String, f64, Rgba, usize); 4] = [
        ("GPU", format!("{:.0}%", 100.0 * gpu_share), format!("{:.1} ms a frame", r.gpu_ms), gpu_share, ACCENT, 1),
        ("CPU", format!("{:.0}%", r.pc.cpu_game), format!("PC {:.0}%", r.pc.cpu_pc), r.pc.cpu_game / 100.0, VIOLET, 2),
        ("VRAM", format!("{:.1} GB", gb(r.used)), format!("of {:.1} GB", gb(r.budget)), share(r.used, r.budget), ACCENT, 3),
        ("RAM", format!("{:.1} GB", gb(ram_in_use)), format!("of {:.0} GB", gb(r.pc.total)), share(ram_in_use, r.pc.total), VIOLET, 4),
    ];
    let (tw, th, gap) = ((wf - 2.0 * pad - 6.0 * u) / 2.0, 38.0 * u, 6.0 * u);
    for (n, (name, big, sub, frac, calm, graph)) in tiles.iter().enumerate() {
        let tx = pad + (n % 2) as f32 * (tw + gap);
        let ty = 72.0 * u + (n / 2) as f32 * (th + gap);
        let tone = fill_colour(*frac, *calm);
        c.round_rect(tx, ty, tw, th, 6.0 * u, TRACK.alpha(0.06));
        c.round_rect(tx, ty + 6.0 * u, 2.0 * u, th - 12.0 * u, 1.0 * u, tone);
        c.text(tiny, tx + 7.0 * u, ty + 4.0 * u, name, DIM);
        c.text_right(tiny, tx + tw - 6.0 * u, ty + 4.0 * u, sub, FAINT);
        c.text(value, tx + 7.0 * u, ty + 12.0 * u, big, TEXT);
        let (sx, sy, sw, sh) = (tx + 6.0 * u, ty + th - 13.0 * u, tw - 12.0 * u, 10.0 * u);
        let samples = series(*graph);
        let shown = &samples[samples.len().saturating_sub((sw / u.max(1.0)) as usize)..];
        c.graph(sx, sy, sw, sh, shown, u.max(1.0), tone);
    }

    // The shaders: still being made (how many, and a bar of those made), or ready.
    let (sx, sy, sw, sh) = (pad, 160.0 * u, wf - 2.0 * pad, 26.0 * u);
    c.round_rect(sx, sy, sw, sh, 6.0 * u, TRACK.alpha(0.06));
    c.text(tiny, sx + 7.0 * u, sy + 4.0 * u, "SHADERS", DIM);
    let waiting = r.shaders_waiting;
    let (pill, pill_tone) = if waiting == 0 { ("READY".to_owned(), GOOD) } else { (format!("COMPILING {}", thousands(waiting)), FAIR) };
    let pw = tiny.width(&pill) + 10.0 * u;
    c.round_rect(sx + sw - pw - 5.0 * u, sy + 3.5 * u, pw, 9.5 * u, 4.75 * u, pill_tone.alpha(0.18));
    c.text(tiny, sx + sw - pw, sy + 3.5 * u + (9.5 * u - tiny.height as f32) / 2.0, &pill, pill_tone);
    let all = r.shaders_made + waiting;
    let done = if all == 0 { 1.0 } else { r.shaders_made as f32 / all as f32 };
    c.bar(sx + 7.0 * u, sy + 17.0 * u, sw - 80.0 * u, 4.0 * u, done, if waiting == 0 { GOOD } else { FAIR });
    c.text_right(tiny, sx + sw - 6.0 * u, sy + 15.0 * u, &format!("{} made", thousands(r.shaders_made)), FAINT);

    // What runs, and the memory beside it: names on the left, what they say on the right.
    let mut y = 193.0 * u;
    let in_pc = if r.pc_textures == 0 {
        "all on the card".to_owned()
    } else {
        format!("{} in PC memory ({:.1} GB)", thousands(r.pc_textures), gb(r.pc_texture_bytes))
    };
    let rows = [
        ("Picture", format!("{}  {}", r.console, r.picture)),
        ("Upscaling", r.upscaler.clone()),
        ("Lighting", r.rays.to_owned()),
        ("Frame gen", r.framegen.clone()),
        ("Textures", format!("{}  |  {in_pc}", if r.quality.is_empty() { "FULL" } else { r.quality })),
        ("RAM + page file left", format!("{:.1} GB  |  free RAM {:.1} GB", gb(r.pc.commit_left), gb(r.pc.free))),
        ("Game memory", format!("{:.1} GB  |  shared with the card {:.1} GB", gb(r.private), gb(r.shared))),
        ("Draws", format!("{:.0}  |  dropped {:.0}  |  waits {:.1} ms", r.draws, r.dropped, r.wait_ms)),
    ];
    for (name, said) in &rows {
        c.text(small, pad, y, name, FAINT);
        c.text_right(small, right, y, said, TEXT.alpha(0.86));
        y += 9.6 * u;
    }
    let footer = format!("F3 hides  |  build {}  |  {:.0} us a frame", env!("VICTORY_BUILD"), r.cost);
    c.text(tiny, pad, hf - 6.0 * u - tiny.height as f32, &footer, FAINT);
    c
}

/// The F2 box's size in pixels for a picture `height` lines high (its card is as tall as
/// what it says; the rest of the box is clear).
fn advice_size(height: u32) -> (u32, u32) {
    let u = unit(height);
    ((300.0 * u) as u32, (140.0 * u) as u32)
}

/// What limits the frame rate (F2), painted: its title and the frame rate, then each finding
/// with its kind as a tag (LIMIT, ALSO, NOTE) and what to try under it; on a build's first
/// start, why it is shown. `lines` as [`advice`] makes them.
fn paint_advice(lines: &[String], first_start: bool, height: u32) -> super::ui::Canvas {
    use super::ui::{Canvas, Face, Font, palette::*};
    let u = unit(height);
    let (w, h) = advice_size(height);
    let mut c = Canvas::new(w, h);
    let wf = w as f32;
    let px = |v: f32| (v * u).round() as u32;
    let (title, body, tiny) = (Font::get(Face::Bold, px(8.5)), Font::get(Face::Sans, px(7.4)), Font::get(Face::Bold, px(6.2)));
    let pad = 9.0 * u;
    let findings: Vec<(&str, &str)> = lines
        .iter()
        .skip(1)
        .collect::<Vec<_>>()
        .chunks(2)
        .map(|pair| (pair[0].as_str(), pair.get(1).map_or("", |t| t.trim_start().trim_start_matches("TRY:").trim())))
        .collect();
    let card_h = (26.0 + 24.0 * findings.len() as f32 + if first_start { 22.0 } else { 0.0 } + 4.0) * u;
    let card_h = card_h.min(h as f32);
    c.round_rect_with(0.0, 0.0, wf, card_h, 9.0 * u, |t| GLASS_TOP.mix(GLASS, t * 1.3).alpha(0.94));
    c.round_outline(0.0, 0.0, wf, card_h, 9.0 * u, 1.0, EDGE);
    // Title, and the frame rate line on the right.
    c.round_rect_with(pad, 7.0 * u, 9.0 * u, 9.0 * u, 2.5 * u, |t| ACCENT.mix(VIOLET, t));
    c.text(title, pad + 13.0 * u, 7.0 * u, "WHAT LIMITS FPS", TEXT);
    if let Some(head) = lines.first() {
        c.text_right(body, wf - pad, 7.5 * u, head, DIM);
    }
    let mut y = 24.0 * u;
    for (what, help) in findings {
        let (kind, said) = what.split_once(": ").unwrap_or(("", what));
        let tone = match kind {
            "LIMIT" => FAIR,
            "ALSO" => ACCENT,
            _ => FAINT,
        };
        let mut x = pad;
        if !kind.is_empty() {
            let tw = tiny.width(kind) + 8.0 * u;
            c.round_rect(x, y + 0.5 * u, tw, 9.0 * u, 4.5 * u, tone.alpha(0.18));
            c.text(tiny, x + 4.0 * u, y + 0.5 * u + (9.0 * u - tiny.height as f32) / 2.0, kind, tone);
            x += tw + 5.0 * u;
        }
        c.text(body, x, y, said, TEXT);
        if !help.is_empty() {
            c.text(tiny, pad + 2.0 * u, y + 11.5 * u, "TRY", ACCENT.alpha(0.8));
            c.text(body, pad + 2.0 * u + tiny.width("TRY") + 5.0 * u, y + 10.5 * u, help, ACCENT);
        }
        y += 24.0 * u;
    }
    if first_start {
        c.hline(pad, y, wf - 2.0 * pad, 1.0, EDGE);
        for (n, line) in FIRST_START.iter().enumerate() {
            c.text(tiny, pad, y + 3.0 * u + n as f32 * 9.0 * u, line, FAINT);
        }
    }
    c
}

/// The start's notice, painted: a card at the top in the middle, its first line in bold,
/// an empty line a gap. `lines` as [`Notice::new`] makes them.
fn paint_notice(lines: &[String], height: u32) -> super::ui::Canvas {
    use super::ui::{Canvas, Face, Font, palette::*};
    let u = unit(height);
    let px = |v: f32| (v * u).round() as u32;
    let (bold, body) = (Font::get(Face::Bold, px(8.0)), Font::get(Face::Sans, px(7.6)));
    let pad = 10.0 * u;
    let line_h = 10.5 * u;
    let widest = lines.iter().map(|l| body.width(l).max(bold.width(l))).fold(0.0f32, f32::max);
    let (w, h) = ((widest + 2.0 * pad + 6.0 * u).ceil() as u32, (lines.len() as f32 * line_h + 2.0 * pad).ceil() as u32);
    let mut c = Canvas::new(w.max(1), h.max(1));
    let (wf, hf) = (w as f32, h as f32);
    c.round_rect_with(0.0, 0.0, wf, hf, 8.0 * u, |t| GLASS_TOP.mix(GLASS, t * 1.3).alpha(0.94));
    c.round_rect(0.0, 6.0 * u, 3.0 * u, hf - 12.0 * u, 1.5 * u, ACCENT);
    c.round_outline(0.0, 0.0, wf, hf, 8.0 * u, 1.0, EDGE);
    for (n, line) in lines.iter().enumerate() {
        let (font, colour) = if n == 0 { (bold, TEXT) } else { (body, DIM) };
        c.text(font, pad + 3.0 * u, pad + n as f32 * line_h, line, colour);
    }
    c
}

/// The panel of a presenter.
pub(super) struct Panel {
    since: Instant,
    frames: u32,
    last: Instant,
    worst: f64,
    /// What this took since the last text.
    cost: Duration,
    before: Counters,
    readings: Option<Readings>,
    changed: bool,
    /// The box on the card, and the picture height it was made for.
    layer: Option<(super::ui::Layer, u32)>,
    failed: bool,
    /// The picture the failed box was for: a change of it tries again.
    failed_at: Option<(DXGI_FORMAT, u32)>,
    /// The picture's size, as the last draw had it.
    output: (u32, u32),
    /// The graphs' samples, 0 to 1 of their scales ([`GRAPHS`]).
    history: Vec<Vec<f32>>,
    /// [`cpu_times`] at the last text, and when.
    cpu: Option<((u64, u64, u64), Instant)>,
}

impl Panel {
    pub(super) fn new() -> Panel {
        watch_f3();
        let now = Instant::now();
        Panel {
            since: now,
            frames: 0,
            last: now,
            worst: 0.0,
            cost: Duration::ZERO,
            before: Counters::default(),
            readings: None,
            changed: false,
            layer: None,
            failed: false,
            failed_at: None,
            output: (0, 0),
            history: vec![Vec::new(); SERIES],
            cpu: None,
        }
    }

    /// The PC's numbers now, and a sample for each graph ([`SERIES`]); `gpu`: the card's
    /// busy share of the frame.
    fn sample(&mut self, fps: f64, gpu: f32, host: &Host) -> Pc {
        let now = (cpu_times(), Instant::now());
        let cores = std::thread::available_parallelism().map_or(1, |n| n.get()) as f64;
        let (cpu_game, cpu_pc) = match self.cpu.replace(now) {
            Some((before, at)) => cpu_percent(before, now.0, (now.1 - at).as_secs_f64(), cores),
            None => (0.0, 0.0),
        };
        let (free, total, commit_left) = pc_memory();
        let [budget, used, ..] = host.video_memory().unwrap_or_default();
        let ratio = |a: u64, b: u64| if b == 0 { 0.0 } else { a as f32 / b as f32 };
        let samples =
            [(fps / 60.0) as f32, gpu.clamp(0.0, 1.0), (cpu_game / 100.0) as f32, ratio(used, budget), ratio(total.saturating_sub(free), total)];
        for (graph, sample) in self.history.iter_mut().zip(samples) {
            if graph.len() == HISTORY {
                graph.remove(0);
            }
            graph.push(sample);
        }
        Pc { cpu_game, cpu_pc, free, total, commit_left }
    }

    /// A frame was presented; `line`: the counters go back to 0 right behind
    /// this call. (Not shown it asks for the key's state and no more.)
    pub(super) fn frame(&mut self, line: bool) {
        if let Some(kind) = flush_pressed() {
            crate::resource::ask_flush(kind);
        }
        if !shown().load(Ordering::Relaxed) {
            self.frames = 0;
            return;
        }
        let now = Instant::now();
        if self.frames == 0 {
            // Shown from here on, whatever the hidden gap was: a window
            // that keeps it in `since` and `last` prints the gap as a
            // frame time (the panel re-shown within a second printed
            // about a second a frame) and spreads the counters over it.
            (self.since, self.last, self.worst, self.before) = (now, now, 0.0, Counters::now());
        }
        self.frames += 1;
        self.worst = self.worst.max((now - self.last).as_secs_f64() * 1e3);
        self.last = now;
        let elapsed = now - self.since;
        if elapsed < EVERY && !(line && elapsed * 2 >= EVERY) {
            return;
        }
        let Some(host) = super::host() else { return };
        let frames = f64::from(self.frames);
        let counters = Counters::now();
        let c = counters.since(self.before, frames);
        self.before = counters;
        let cost = self.cost.as_secs_f64() * 1e6 / frames;
        let ms = elapsed.as_secs_f64() * 1e3 / frames;
        let idle = (c[1] / 1e3).min(ms);
        let pc = self.sample(1e3 / ms.max(0.001), ((ms - idle) / ms.max(0.001)) as f32, host);
        self.readings = Some(readings(&c, ms, self.worst, cost, pc, self.output, host));
        self.changed = true;
        (self.since, self.frames, self.worst) = (now, 0, 0.0);
        self.cost = now.elapsed();
    }

    /// Records the box drawn over `back`, a buffer of the swap chain of that
    /// size and format in the state to be copied into (and left so).
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
    ) {
        // A failed making of the box gives up on this picture only: a
        // resize (or a format change) tries again.
        if self.failed && self.failed_at == Some((format, height)) {
            return;
        }
        if !shown().load(Ordering::Relaxed) {
            return;
        }
        let Some(r) = &self.readings else { return };
        let began = Instant::now();
        self.output = (width, height);
        // Not the title's: the frame recorder leaves it out.
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        if self.layer.as_ref().is_none_or(|(_, made_for)| *made_for != height) {
            // (What the card may still read stays: a picture's size changes once or twice in a run.)
            std::mem::forget(self.layer.take());
            let (w, h) = panel_size(height);
            self.layer = super::ui::Layer::new(host, w, h).map(|l| (l, height));
            self.failed = self.layer.is_none();
            self.failed_at = self.failed.then_some((format, height));
            self.changed = true;
        }
        let Some((layer, _)) = &mut self.layer else { return };
        if std::mem::take(&mut self.changed) {
            layer.write(&paint(r, &self.history, height));
        }
        let margin = (10.0 * unit(height)) as i32;
        let (w, h) = (layer.w, layer.h);
        layer.draw(host, &list.list, back, (margin, margin), (w, h), (width, height), format);
        self.cost += began.elapsed();
    }
}

/// How long the start's notice stays.
const NOTICE_FOR: Duration = Duration::from_secs(30);
/// The longest notice line, in characters.
const NOTICE_COLUMNS: u32 = 52;

/// What this card does for frame generation, said at the top of the picture
/// for the first [`NOTICE_FOR`] of a run (`crate::streamline::notice`); in
/// every build, nothing without a notice.
pub(super) struct Notice {
    lines: Vec<String>,
    since: Option<Instant>,
    /// The card on the card ([`paint_notice`]), and the picture height it was made for.
    layer: Option<(super::ui::Layer, u32)>,
    done: bool,
}

impl Notice {
    pub(super) fn new() -> Notice {
        // The first start of a new victory.exe says first that it restarts by itself (menu.rs).
        let warmup = super::menu::warmup_seconds().map(super::menu::warmup_notice).unwrap_or_default();
        // What the start itself has to say comes before both, with an empty line after it.
        let mut start = crate::start_notice::lines();
        if !start.is_empty() {
            start.push(String::new());
        }
        let lines: Vec<String> = start
            .into_iter()
            .chain(warmup)
            .chain(crate::streamline::notice())
            .map(|l| l.to_ascii_uppercase().chars().take(NOTICE_COLUMNS as usize).collect())
            .collect();
        Notice { done: lines.is_empty(), lines, since: None, layer: None }
    }

    /// Records the notice drawn over `back` (as [`Panel::draw`]), at the top in the middle,
    /// while it is due.
    pub(super) fn draw(&mut self, host: &Host, list: &HostList, back: &ID3D12Resource, (width, height): (u32, u32), format: DXGI_FORMAT) {
        if self.done {
            return;
        }
        let since = *self.since.get_or_insert_with(Instant::now);
        if since.elapsed() > NOTICE_FOR {
            // (Its texture stays: the card may still read it.)
            std::mem::forget(self.layer.take());
            self.done = true;
            return;
        }
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        if self.layer.as_ref().is_none_or(|(_, made_for)| *made_for != height) {
            std::mem::forget(self.layer.take());
            let canvas = paint_notice(&self.lines, height);
            let Some(mut layer) = super::ui::Layer::new(host, canvas.w, canvas.h) else {
                self.done = true;
                return;
            };
            layer.write(&canvas);
            self.layer = Some((layer, height));
        }
        let Some((layer, _)) = &mut self.layer else { return };
        let (w, h) = (layer.w, layer.h);
        let at = ((width.saturating_sub(w) / 2) as i32, (24.0 * unit(height)) as i32);
        layer.draw(host, &list.list, back, at, (w, h), (width, height), format);
    }
}

/// Whether the performance explainer is shown (`VICTORY_ADVISOR=1`; the settings menu's
/// "WHAT LIMITS FPS" changes it).
pub(super) fn advisor_shown() -> &'static AtomicBool {
    static SHOWN: OnceLock<AtomicBool> = OnceLock::new();
    SHOWN.get_or_init(|| AtomicBool::new(crate::switch::on("VICTORY_ADVISOR")))
}

/// The lines [`advice`] may fill; the last two are the first start's ([`FIRST_START`]).
const ADVICE_LINES: usize = 7;

/// F2 was pressed since the last call, with one of our windows in front: the explainer is
/// shown or hidden.
fn f2_pressed() -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_F2;
    static DOWN: AtomicBool = AtomicBool::new(false);
    // SAFETY: a plain query.
    let down = unsafe { GetAsyncKeyState(i32::from(VK_F2)) } < 0;
    if DOWN.swap(down, Ordering::Relaxed) || !down {
        return false;
    }
    let mut process = 0;
    // SAFETY: plain queries; room for the answer.
    unsafe { GetWindowThreadProcessId(GetForegroundWindow(), &mut process) };
    process == std::process::id()
}

/// How long the explainer is shown on the first start of a build, whether it is asked for.
const FIRST_START_FOR: Duration = Duration::from_secs(60);
/// What it says then, below the advice.
const FIRST_START: [&str; 2] = [
    "SHOWN FOR 1 MINUTE ON THE FIRST START OF A NEW BUILD, TO SAY WHAT",
    "THE GAME IS DOING. KEEP IT ON: F2, OR F1 > WHAT LIMITS FPS (F2)",
];

/// Whether this is the first start of this build here: its mark
/// (`%LOCALAPPDATA%\victory\advisor-shown\<build>`) is written now, so the next start is not.
/// `VICTORY_ADVISOR_FIRST=0`: never shown by itself.
fn first_start_of_build() -> bool {
    if std::env::var_os("VICTORY_ADVISOR_FIRST").is_some_and(|v| v == "0") {
        return false;
    }
    let Some(home) = std::env::var_os("LOCALAPPDATA") else { return false };
    let build: String = env!("VICTORY_BUILD").chars().map(|c| if c.is_ascii_alphanumeric() || c == '.' || c == '-' { c } else { '_' }).collect();
    let mark = std::path::Path::new(&home).join("victory").join("advisor-shown").join(build);
    if mark.exists() {
        return false;
    }
    let _ = std::fs::create_dir_all(mark.parent().unwrap_or(&mark));
    // (Unwritten, it is shown again at the next start: no harm.)
    let _ = std::fs::write(&mark, "the performance explainer was shown on this build's first start\r\n");
    true
}

/// What a half second of play said, for [`advice`].
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Sample {
    fps: f64,
    /// A frame's time, the card's busy part of it and the submitting thread's wait for the card.
    ms: f64,
    gpu_ms: f64,
    wait_ms: f64,
    /// Pipelines being made, and draws a frame skipped for want of one.
    making: u64,
    dropped: f64,
    /// Video memory in use and the budget, in GB.
    vram: f64,
    budget: f64,
    /// The frame rate cap (0: none), ray tracing, the upscaler's mode, frame generation's factor.
    cap: f64,
    rays: bool,
    dlss: Option<&'static str>,
    framegen: u32,
}

/// The explainer's lines for `s`: a headline, then each cause with what helps.
fn advice(s: &Sample) -> Vec<String> {
    let mut out = vec![format!("{:.0} FPS  ({:.1} MS PER FRAME)", s.fps, s.ms)];
    let mut add = |what: String, help: &str| {
        if out.len() + 2 <= ADVICE_LINES {
            out.push(what);
            out.push(format!("  TRY: {help}"));
        }
    };
    let capped = s.cap > 0.0 && s.fps >= s.cap * 0.95;
    let gpu = s.gpu_ms >= s.ms * 0.85 || s.wait_ms >= s.ms * 0.25;
    let gpu_help = if s.rays {
        "TURN OFF RAY TRACING IN F1, OR PICK A LOWER DLSS MODE"
    } else if matches!(s.dlss, Some("quality" | "dlaa") | None) {
        "SET DLSS TO BALANCED OR PERFORMANCE IN F1"
    } else if s.framegen < 2 {
        "TURN ON FRAME GENERATION IN F1"
    } else {
        "PICK A LOWER DLSS MODE OR A SMALLER RESOLUTION"
    };
    let gpu_line = |lead: &str| format!("{lead}: YOUR GPU IS FULLY BUSY ({:.0} OF EVERY {:.0} MS)", s.gpu_ms, s.ms);
    if s.making > 0 {
        // The processor is making them: what it says of the CPU then is the compiling.
        add(
            format!("LIMIT: {} SHADERS STILL COMPILING (STUTTER, MISSING OBJECTS)", s.making),
            "WAIT, IT CLEARS BY ITSELF. RUN THE PRELOAD BEFORE PLAYING",
        );
        if gpu {
            add(gpu_line("ALSO"), gpu_help);
        }
    } else if capped {
        add(format!("LIMIT: THE FRAME RATE CAP ({:.0} FPS)", s.cap), "RAISE FRAME RATE CAP IN F1");
    } else if gpu {
        add(gpu_line("LIMIT"), gpu_help);
    } else {
        let help = if s.framegen < 2 {
            "TURN ON FRAME GENERATION IN F1. LOWER GRAPHICS WILL NOT HELP"
        } else {
            "CLOSE BACKGROUND APPS. LOWER GRAPHICS WILL NOT HELP"
        };
        let idle = (s.ms - s.gpu_ms).max(0.0);
        add(format!("LIMIT: YOUR CPU (THE GPU WAITS {idle:.0} OF EVERY {:.0} MS)", s.ms), help);
    }
    if s.budget > 0.0 && s.vram >= s.budget * 0.97 {
        add(
            format!("ALSO: VIDEO MEMORY IS FULL ({:.1} OF {:.1} GB)", s.vram, s.budget),
            "LOWER TEXTURE QUALITY IN F1, OR CLOSE APPS THAT USE THE GPU",
        );
    }
    if s.making == 0 && s.dropped >= 1.0 {
        add(
            format!("NOTE: {:.0} DRAWS SKIPPED, THEIR SHADERS CANNOT BE CONVERTED YET", s.dropped),
            "NOTHING ON YOUR SIDE. A LATER BUILD FIXES THESE",
        );
    }
    out
}

/// The explainer at the top in the middle (`VICTORY_ADVISOR=1`, or F1): what limits the frame
/// rate now (shaders being made, video memory, the card, the processor or the cap) and what
/// helps, made again twice a second from the stats panel's counters.
pub(super) struct Advisor {
    since: Instant,
    frames: u32,
    before: Counters,
    lines: Vec<String>,
    changed: bool,
    /// The box on the card ([`paint_advice`]), and the picture height it was made for.
    layer: Option<(super::ui::Layer, u32)>,
    failed: bool,
    /// The first start of this build ([`first_start_of_build`]): shown for [`FIRST_START_FOR`]
    /// from when it is first drawn, whether it is asked for.
    first: bool,
    first_since: Option<Instant>,
}

impl Advisor {
    /// Whether it is shown now: asked for, or the first start's minute.
    fn on(&self) -> bool {
        advisor_shown().load(Ordering::Relaxed) || self.first
    }

    pub(super) fn new() -> Advisor {
        Advisor {
            since: Instant::now(),
            frames: 0,
            before: Counters::default(),
            lines: Vec::new(),
            changed: false,
            layer: None,
            failed: false,
            first: first_start_of_build(),
            first_since: None,
        }
    }

    /// A frame was presented.
    pub(super) fn frame(&mut self) {
        if f2_pressed() {
            // On during the first start's minute: kept on. Off: off, that minute too.
            let on = !self.on();
            advisor_shown().store(on, Ordering::Relaxed);
            self.first = false;
            self.changed = true;
        }
        if self.first_since.is_some_and(|at| at.elapsed() >= FIRST_START_FOR) {
            self.first = false;
            self.changed = true;
        }
        if !self.on() {
            self.frames = 0;
            return;
        }
        let now = Instant::now();
        if self.frames == 0 {
            (self.since, self.before) = (now, Counters::now());
        }
        self.frames += 1;
        let elapsed = now - self.since;
        if elapsed < EVERY || self.frames < 2 {
            return;
        }
        let Some(host) = super::host() else { return };
        let frames = f64::from(self.frames - 1);
        let counters = Counters::now();
        let c = counters.since(self.before, frames);
        self.before = counters;
        let ms = elapsed.as_secs_f64() * 1e3 / frames;
        let [budget, used, _, _] = host.video_memory().unwrap_or_default();
        let gb = |bytes: u64| bytes as f64 / (1u64 << 30) as f64;
        let dlss = crate::streamline::upscaled_lately().map(|(mode, ..)| mode);
        let dlss = dlss.and_then(|m| {
            ["quality", "balanced", "performance", "ultraperformance", "dlaa"].into_iter().find(|k| m.eq_ignore_ascii_case(k))
        });
        let cap = std::env::var("VICTORY_MENU_FPS").ok().and_then(|v| v.parse::<f64>().ok()).filter(|&c| c < 1000.0);
        let sample = Sample {
            fps: 1e3 / ms.max(0.001),
            ms,
            gpu_ms: ms - (c[1] / 1e3).min(ms),
            wait_ms: c[3] / 1e3,
            making: crate::pipeline::making(),
            dropped: c[8],
            vram: gb(used),
            budget: gb(budget),
            cap: cap.unwrap_or(0.0),
            rays: std::env::var_os("VICTORY_BVH_BUILDER").is_some_and(|v| v == "1"),
            dlss,
            framegen: crate::streamline::shown_per_frame(),
        };
        self.lines = advice(&sample);
        self.changed = true;
        (self.since, self.frames) = (now, 1);
    }

    /// Records the copy of the box onto `back` (as [`Panel::draw`]), at the top in the middle;
    /// not while the start's notice has that place.
    pub(super) fn draw(
        &mut self,
        host: &Host,
        list: &HostList,
        back: &ID3D12Resource,
        (width, height): (u32, u32),
        format: DXGI_FORMAT,
        notice: bool,
    ) {
        if notice || !self.on() || self.lines.is_empty() || self.failed {
            return;
        }
        if self.first && self.first_since.is_none() {
            self.first_since = Some(Instant::now());
        }
        #[cfg(feature = "diagnostics")]
        let _ours = crate::replay::record::unrecorded();
        if self.layer.as_ref().is_none_or(|(_, made_for)| *made_for != height) {
            std::mem::forget(self.layer.take());
            let (w, h) = advice_size(height);
            self.layer = super::ui::Layer::new(host, w, h).map(|l| (l, height));
            self.failed = self.layer.is_none();
            self.changed = true;
        }
        let Some((layer, _)) = &mut self.layer else { return };
        if std::mem::take(&mut self.changed) {
            let first_start = self.first && !advisor_shown().load(Ordering::Relaxed);
            layer.write(&paint_advice(&self.lines, first_start, height));
        }
        let (w, h) = (layer.w, layer.h);
        let at = ((width.saturating_sub(w) / 2) as i32, (8.0 * unit(height)) as i32);
        layer.draw(host, &list.list, back, at, (w, h), (width, height), format);
    }
}

impl Notice {
    /// Whether the start's notice is still due.
    pub(super) fn showing(&self) -> bool {
        !self.done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A panel re-shown within a second starts its window over: the hidden
    /// gap is not a frame time (`LONGEST` printed about a second), and the
    /// counters are not spread over it.
    #[test]
    fn a_re_shown_panel_starts_its_window_over() {
        let was = shown().load(Ordering::Relaxed);
        shown().store(true, Ordering::Relaxed);
        let mut p = Panel::new();
        p.frame(false);
        // Hidden again, its window frozen where the hide caught it.
        shown().store(false, Ordering::Relaxed);
        p.frame(false);
        p.last -= Duration::from_millis(800);
        p.since -= Duration::from_millis(800);
        // Re-shown within the second: the window starts over.
        shown().store(true, Ordering::Relaxed);
        p.frame(false);
        assert_eq!(p.worst, 0.0, "the hidden gap became a frame time");
        assert_eq!(p.frames, 1);
        shown().store(was, Ordering::Relaxed);
    }

    /// Every character the lines use has its own picture, and no two look
    /// alike.
    #[test]
    fn characters_differ() {
        let used: Vec<u8> = (b'0'..=b'9').chain(b'A'..=b'Z').chain(*b"./- %:").collect();
        for (i, a) in used.iter().enumerate() {
            assert_ne!(glyph(*a), glyph(b'#'), "{} has a picture", *a as char);
            assert!(glyph(*a).iter().all(|row| row >> 5 == 0));
            for b in &used[i + 1..] {
                assert_ne!(glyph(*a), glyph(*b), "{} {}", *a as char, *b as char);
            }
        }
    }

    /// The frame generation line fits the box and says what is shown.
    #[test]
    fn generated_frames_are_told() {
        use crate::streamline::FramegenReading::*;
        assert_eq!(generated(27.5, Off), "FRAME GEN OFF");
        assert_eq!(generated(27.5, Dlss(None)), "FRAME GEN ON  WAITING FOR PRESENT");
        assert_eq!(generated(27.5, Dlss(Some(0))), "FRAME GEN ON 0X  SHOWN 0.0 FPS");
        assert_eq!(generated(27.5, Dlss(Some(1))), "FRAME GEN ON 1X  SHOWN 27.5 FPS");
        assert_eq!(generated(27.5, Dlss(Some(2))), "FRAME GEN ON 2X  SHOWN 55.0 FPS");
        assert_eq!(generated(27.5, Fsr), "FSR 3 FRAME GEN ON  TARGET 2X");
        assert!(generated(999.9, Dlss(Some(6))).len() <= 40);
    }

    /// The upscaling line names DLSS's mode and preset, and fits the box.
    #[test]
    fn the_upscaler_is_told() {
        assert_eq!(upscaler(Some(("quality", Some('K')))), "DLSS QUALITY  PRESET K");
        assert_eq!(upscaler(Some(("ultra performance", None))), "DLSS ULTRA PERFORMANCE");
        assert_eq!(upscaler(None), "DLSS OFF  THE TITLE UPSCALES");
        assert!(upscaler(Some(("ultra performance", Some('M')))).len() <= 40);
    }

    /// CPU use in percent: the game's of all processors, the PC's of its
    /// busy time.
    #[test]
    fn cpu_use_is_told_in_percent() {
        // One second on 4 processors; the game used 2 s of CPU; the PC was
        // idle 1 s of 4.
        let (game, pc) = cpu_percent((0, 0, 0), (20_000_000, 10_000_000, 40_000_000), 1.0, 4.0);
        assert!((game - 50.0).abs() < 1e-6);
        assert!((pc - 75.0).abs() < 1e-6);
        assert_eq!(cpu_percent((5, 5, 5), (5, 5, 5), 1.0, 4.0), (0.0, 0.0));
    }

    /// The panel paints at 1080 lines: a box of its size, see-through at its
    /// corners, solid in its middle.
    #[test]
    fn the_panel_paints() {
        let r = Readings {
            fps: 24.0,
            ms: 41.7,
            worst: 80.0,
            gpu_ms: 30.0,
            budget: 7 << 30,
            used: 6 << 30,
            pc: Pc { cpu_game: 47.0, cpu_pc: 60.0, free: 3 << 30, total: 31 << 30, commit_left: 6 << 30 },
            console: "Series S",
            picture: "960x540 -> 1920x1080".into(),
            upscaler: "DLSS performance".into(),
            framegen: "Frame gen off".into(),
            rays: "Ray tracing off",
            shaders_waiting: 1_234,
            shaders_made: 8_766,
            quality: "FULL",
            ..Readings::default()
        };
        let history: Vec<Vec<f32>> =
            (0..SERIES).map(|n| (0..240).map(|i| 0.4 + 0.1 * n as f32 + 0.12 * ((i as f32) * 0.07 * (n + 1) as f32).sin()).collect()).collect();
        let c = paint(&r, &history, 1080);
        c.preview("panel-1080");
        assert_eq!((c.w, c.h), panel_size(1080));
        assert_eq!(c.at(0, 0)[3], 0.0);
        assert!(c.at(c.w / 2, c.h / 2)[3] > 0.7);
        // Ready, at 30, with textures in the PC's memory.
        let ready = Readings { fps: 30.2, ms: 33.1, shaders_waiting: 0, shaders_made: 25_812, pc_textures: 312, pc_texture_bytes: 900 << 20, ..r };
        paint(&ready, &history, 1080).preview("panel-ready-1080");
        assert_eq!(thousands(25_812), "25,812");
        assert_eq!(thousands(999), "999");
    }

    #[test]
    fn capitals_read_as_sentences() {
        assert_eq!(sentence("DLSS QUALITY  PRESET K"), "DLSS quality  preset K");
        assert_eq!(sentence("FRAME GEN ON 2X  SHOWN 55.0 FPS"), "Frame gen on 2x  shown 55.0 FPS");
        assert_eq!(sentence("FSR 3 FRAME GEN ON  TARGET 2X"), "FSR 3 frame gen on  target 2x");
    }

    #[test]
    fn counters_that_went_back_to_nothing_count_from_there() {
        let (mut a, mut b) = (Counters::default(), Counters::default());
        (a.0[0], b.0[0]) = (10, 30);
        (a.0[1], b.0[1]) = (50, 20);
        let c = b.since(a, 10.0);
        assert_eq!((c[0], c[1]), (2.0, 2.0));
    }

    #[test]
    fn the_advisor_names_what_limits_the_frame_rate() {
        let base = Sample {
            fps: 20.0,
            ms: 50.0,
            gpu_ms: 46.0,
            wait_ms: 1.0,
            budget: 10.0,
            vram: 6.0,
            rays: true,
            dlss: Some("quality"),
            ..Sample::default()
        };
        let lines = advice(&base);
        assert!(lines[1].starts_with("LIMIT: YOUR GPU"), "{lines:?}");
        assert!(lines[2].contains("TURN OFF RAY TRACING"), "{lines:?}");
        let cpu = advice(&Sample { gpu_ms: 20.0, ..base });
        assert!(cpu[1].starts_with("LIMIT: YOUR CPU") && cpu[1].contains("WAITS 30"), "{cpu:?}");
        let busy = advice(&Sample { making: 40, dropped: 12.0, vram: 10.0, ..base });
        assert!(busy[1].starts_with("LIMIT: 40 SHADERS") && busy[3].starts_with("ALSO: YOUR GPU") && busy[5].starts_with("ALSO: VIDEO MEMORY"), "{busy:?}");
        assert_eq!(busy.len(), ADVICE_LINES);
        let skipped = advice(&Sample { dropped: 47.0, ..base });
        assert!(skipped[3].starts_with("NOTE: 47 DRAWS SKIPPED"), "{skipped:?}");
        let capped = advice(&Sample { fps: 60.0, ms: 16.7, cap: 60.0, ..base });
        assert!(capped[1].contains("CAP"), "{capped:?}");
        let compiling = advice(&Sample { making: 247, gpu_ms: 39.0, ..base });
        assert!(compiling[1].starts_with("LIMIT: 247 SHADERS") && !compiling.iter().any(|l| l.contains("CPU")), "{compiling:?}");
        let first = FIRST_START.map(str::to_owned);
        for line in lines.iter().chain(&cpu).chain(&busy).chain(&skipped).chain(&capped).chain(&compiling).chain(&first) {
            assert!(line.len() <= 68, "{line}");
            assert!(line.bytes().all(|b| b == b' ' || glyph(b) != glyph(b'~')), "{line}");
        }
    }
}
