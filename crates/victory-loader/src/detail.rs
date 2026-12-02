//! The title's level-of-detail and culling, overridden at load
//! (`VICTORY_LOD_SCALE`, `VICTORY_SMALL_CULL`, `VICTORY_VEHICLE_LOD_BIAS`;
//! each off when unset, `0` or `off`).
//!
//! The card's time follows the number of draws. A street of 6,700 to 7,500
//! draws is 53 to 59 ms on the test machine (RTX 2080 SUPER, Series S,
//! 2026-12-02), and 30 frames a second needs that under 33 ms. The places
//! are in `ApplySettings` of game_scarlett_master.exe 1.0.2.1, the same
//! function [`crate::frame_rate`] changes the frame rate in. Each is
//! compared byte for byte first and left alone when it differs.
//!
//! The places are ToLIManl/VIctory-Hydra's, brought over from
//! lobomfz/VIctory-xmem `df5e8089`. What was measured with the settings
//! file (trustno1-coder/VIctory-NVIDIA#446, RTX 3060, `lodScale` 1.0 to
//! 0.6): 5,945 draws and 172 ms to 4,212 draws and 125 ms at one spot.
//! Hydra's own step (RTX 3060, 0.35 / 2.5 / 0.5, self-reported, with other
//! changes): world draws 4,069 to 2,674.
//!
//! The title stores 1.0 back into the scale later (its LOD start-up does).
//! The distance made of the scale stays, so [`apply_asked`] keeps the
//! globals at what was asked for the rest of the run.
//!
//! `lodScale` is `clamp(s, 0, 1) * 950 + 50` metres (1.0 is 1,000 m; 0.6 is
//! 620 m), so the detailed models come nearer. `smallCullThreshold` (the
//! title's 1.0) culls small objects sooner the higher it is.
//! `vehicleLodBias` (the title's 0.0) picks lower vehicle models the higher
//! it is.

use crate::frame_rate::Patched;

/// The global the engine reads the world LOD scale from.
pub(crate) const LOD_SCALE_GLOBAL: usize = 0xa15e200;
/// The distance detailed models reach, in metres, made of the scale.
pub(crate) const LOD_METRES_GLOBAL: usize = 0x6b520b0;
/// The small-object cull threshold's global.
pub(crate) const SMALL_CULL_GLOBAL: usize = 0x684984c;
/// The vehicle LOD bias's global.
pub(crate) const VEHICLE_LOD_BIAS_GLOBAL: usize = 0x8fe0850;
#[cfg(test)]
pub(crate) const VEHICLE_LOD_BIAS_SETTER: usize = 0x5eef340;

struct Site {
    at: usize,
    what: &'static str,
    bytes: &'static [u8],
}

/// +0x224360a: `vmovss xmm0, [rsi+0xd4]` ; `vmovss [+0xa15e200], xmm0`.
const LOD_SCALE: Site = Site {
    at: 0x224360a,
    what: "world LOD scale",
    bytes: &[
        0xc5, 0xfa, 0x10, 0x86, 0xd4, 0x00, 0x00, 0x00, // vmovss xmm0, [rsi+0xd4]
        0xc5, 0xfa, 0x11, 0x05, 0xe6, 0xab, 0xf1, 0x07, // vmovss [rip+0x7f1abe6], xmm0
    ],
};

/// +0x2243651: `vmovss xmm0, [rsi+0x10c]` ; `vmovss [+0x684984c], xmm0`.
const SMALL_CULL: Site = Site {
    at: 0x2243651,
    what: "small-object cull threshold",
    bytes: &[
        0xc5, 0xfa, 0x10, 0x86, 0x0c, 0x01, 0x00, 0x00, // vmovss xmm0, [rsi+0x10c]
        0xc5, 0xfa, 0x11, 0x05, 0xeb, 0x61, 0x60, 0x04, // vmovss [rip+0x46061eb], xmm0
    ],
};

/// +0x2243720: `vmovss xmm0, [rsi+0x184]` ; `call +0x5eef340`.
const VEHICLE_LOD_BIAS: Site = Site {
    at: 0x2243720,
    what: "vehicle LOD bias",
    bytes: &[
        0xc5, 0xfa, 0x10, 0x86, 0x84, 0x01, 0x00, 0x00, // vmovss xmm0, [rsi+0x184]
        0xe8, 0x13, 0xbc, 0xca, 0x03, // call +0x5eef340
    ],
};

/// `rel32` from the end of an instruction at image offset `next` to `to`.
fn rel(to: usize, next: usize) -> [u8; 4] {
    ((to as i64 - next as i64) as i32).to_le_bytes()
}

/// What goes at [`LOD_SCALE`]: `mov eax, scale ; mov [global], eax ; vmovd xmm0, eax ; nop`.
pub(crate) fn lod_scale_code(scale: f32) -> Vec<u8> {
    let mut c = vec![0xb8];
    c.extend(scale.to_bits().to_le_bytes());
    c.extend([0x89, 0x05]);
    c.extend(rel(LOD_SCALE_GLOBAL, LOD_SCALE.at + c.len() + 4));
    c.extend([0xc5, 0xf9, 0x6e, 0xc0, 0x90]);
    c
}

/// `mov dword [rip+d], value` storing to `global` from an instruction at `at`, padded to `len`.
fn store_code(at: usize, global: usize, value: f32, len: usize) -> Vec<u8> {
    let mut c = vec![0xc7, 0x05];
    c.extend(rel(global, at + c.len() + 8));
    c.extend(value.to_bits().to_le_bytes());
    c.resize(len, 0x90);
    c
}

pub(crate) fn small_cull_code(threshold: f32) -> Vec<u8> {
    store_code(SMALL_CULL.at, SMALL_CULL_GLOBAL, threshold, SMALL_CULL.bytes.len())
}

pub(crate) fn vehicle_lod_bias_code(bias: f32) -> Vec<u8> {
    store_code(VEHICLE_LOD_BIAS.at, VEHICLE_LOD_BIAS_GLOBAL, bias, VEHICLE_LOD_BIAS.bytes.len())
}

fn is_off(spec: &str) -> bool {
    let s = spec.trim();
    s.is_empty() || s == "0" || s.eq_ignore_ascii_case("off")
}

pub(crate) fn parse(spec: &str, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    if is_off(spec) {
        return None;
    }
    spec.trim().parse::<f32>().ok().filter(|v| v.is_finite() && *v != 0.0 && range.contains(v))
}

fn asked(var: &str, range: std::ops::RangeInclusive<f32>) -> Option<f32> {
    let spec = std::env::var(var).ok()?;
    let value = parse(&spec, range.clone());
    if value.is_none() && !is_off(&spec) {
        eprintln!("VIctory: {var}={spec}: expected {} to {}, or 0/off for the title's own", range.start(), range.end());
    }
    value
}

/// `VICTORY_LOD_SCALE`, 0.001 to 1.0. The title's distance is `clamp(s, 0, 1) * 950 + 50`
/// metres, so 0.001 is 51 m and that formula goes no nearer. Run 074124 (51 m, cull 64,
/// bias 8) was 23 fps with the card at 43 ms and about 2,300 draws. `0` and `off` stay
/// the title's own.
pub(crate) fn asked_lod_scale() -> Option<f32> {
    asked("VICTORY_LOD_SCALE", 0.001..=1.0)
}

/// `VICTORY_LOD_METRES`, 5 to 1,000. When set with the scale, this distance is kept
/// instead of the one the formula makes, so a trial can go inside the formula's 50 m
/// floor. `0` and `off` use the formula.
pub(crate) fn asked_lod_metres() -> Option<f32> {
    asked("VICTORY_LOD_METRES", 5.0..=1000.0)
}

/// `VICTORY_SMALL_CULL`, 0.25 to 256. The title's own is 1.
pub(crate) fn asked_small_cull() -> Option<f32> {
    asked("VICTORY_SMALL_CULL", 0.25..=256.0)
}

/// `VICTORY_VEHICLE_LOD_BIAS`, -2 to 16. The title's own is 0.
pub(crate) fn asked_vehicle_lod_bias() -> Option<f32> {
    asked("VICTORY_VEHICLE_LOD_BIAS", -2.0..=16.0)
}

/// Keeps the globals at the values asked for. The title writes 1.0 back into
/// the scale; looked at twice a second and put back.
#[cfg(windows)]
fn hold(base: usize, held: Vec<(usize, f32)>) {
    let spawned = std::thread::Builder::new().name("victory-lod".into()).spawn(move || {
        let mut said = 0;
        loop {
            std::thread::sleep(std::time::Duration::from_millis(500));
            for &(offset, value) in &held {
                let at = (base + offset) as *mut u32;
                // SAFETY: an aligned global in the title image, which stays
                // mapped. The title reads and writes it with 32-bit loads.
                let was = f32::from_bits(unsafe { at.read_volatile() });
                if was == value {
                    continue;
                }
                // SAFETY: as above.
                unsafe { at.write_volatile(value.to_bits()) };
                if said < 16 {
                    said += 1;
                    tracing::info!(global = format_args!("{offset:#x}"), was, now = value, "detail: put back to what was asked");
                }
            }
        }
    });
    if let Err(e) = spawned {
        tracing::warn!(error = %e, "detail: no thread to keep the values asked for");
    }
}

#[cfg(windows)]
type Asked = (&'static Site, Vec<u8>, String, Vec<(usize, f32)>);

/// Applies what the switches ask for, and keeps it ([`hold`]).
///
/// # Safety
/// The image of `size` bytes at `base` stays mapped and no thread runs its code yet.
#[cfg(windows)]
pub unsafe fn apply_asked(base: usize, size: usize) {
    let mut asked: Vec<Asked> = Vec::new();
    if let Some(s) = asked_lod_scale() {
        let formula = s.clamp(0.0, 1.0) * 950.0 + 50.0;
        let metres = asked_lod_metres().unwrap_or(formula);
        asked.push((&LOD_SCALE, lod_scale_code(s), format!("{s} ({metres:.0} m)"), vec![(LOD_SCALE_GLOBAL, s), (LOD_METRES_GLOBAL, metres)]));
    }
    if let Some(t) = asked_small_cull() {
        asked.push((&SMALL_CULL, small_cull_code(t), format!("{t}"), vec![(SMALL_CULL_GLOBAL, t)]));
    }
    if let Some(b) = asked_vehicle_lod_bias() {
        asked.push((&VEHICLE_LOD_BIAS, vehicle_lod_bias_code(b), format!("{b}"), vec![(VEHICLE_LOD_BIAS_GLOBAL, b)]));
    }
    let mut held = Vec::new();
    for (site, code, value, globals) in asked {
        // SAFETY: the caller's promise.
        let done = unsafe { write(base, size, site, &code) };
        let offset = format!("{:#x}", site.at);
        match done {
            Patched::Done => tracing::info!(site = %offset, what = site.what, value, "detail: patched"),
            Patched::Differs => {
                tracing::warn!(site = %offset, what = site.what, "detail: not patched, the title's bytes there are not the ones expected")
            }
            Patched::Failed(why) => tracing::warn!(site = %offset, what = site.what, why, "detail: not patched"),
            Patched::Withheld => {}
        }
        println!("detail: {} ({value}) at title+{offset}: {done:?}", site.what);
        if done == Patched::Done {
            held.extend(globals);
        }
    }
    if !held.is_empty() {
        hold(base, held);
    }
}

/// Writes `code` over `site` when the bytes there are `site.bytes`.
///
/// # Safety
/// `base` stays mapped for `size` bytes and no thread executes it yet.
#[cfg(windows)]
unsafe fn write(base: usize, size: usize, site: &Site, code: &[u8]) -> Patched {
    use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    use windows_sys::Win32::System::Threading::GetCurrentProcess;

    if code.len() != site.bytes.len() || site.at.checked_add(site.bytes.len()).is_none_or(|end| end > size) {
        return Patched::Failed("outside the image");
    }
    let start = base + site.at;
    // SAFETY: the caller guarantees the image is readable and stable.
    let there = unsafe { std::slice::from_raw_parts(start as *const u8, site.bytes.len()) };
    if there != site.bytes {
        return Patched::Differs;
    }
    for at in [start, start + code.len() - 1] {
        let mut old = 0;
        // SAFETY: the site is inside the image and no code is running.
        if unsafe { VirtualProtect(at as *const _, 1, PAGE_EXECUTE_READWRITE, &mut old) } == 0 {
            return Patched::Failed("Windows would not make it writable");
        }
    }
    // SAFETY: the pages were just made writable, and the title has not started.
    unsafe {
        std::ptr::copy_nonoverlapping(code.as_ptr(), start as *mut u8, code.len());
        if FlushInstructionCache(GetCurrentProcess(), start as *const _, code.len()) == 0 {
            tracing::warn!(offset = site.at, "detail: instruction cache flush failed");
        }
    }
    Patched::Done
}

#[cfg(test)]
mod tests {
    use super::*;

    fn target(at: usize, code: &[u8], end: usize) -> usize {
        (at as i64 + end as i64 + i64::from(i32::from_le_bytes(code[end - 4..end].try_into().unwrap()))) as usize
    }

    #[test]
    fn the_places_are_the_titles_reads_of_its_settings() {
        assert_eq!(target(LOD_SCALE.at, LOD_SCALE.bytes, 16), LOD_SCALE_GLOBAL);
        assert_eq!(target(SMALL_CULL.at, SMALL_CULL.bytes, 16), SMALL_CULL_GLOBAL);
        assert_eq!(target(VEHICLE_LOD_BIAS.at, VEHICLE_LOD_BIAS.bytes, 13), VEHICLE_LOD_BIAS_SETTER);
        let rate = &crate::frame_rate::SITES[1];
        assert!(LOD_SCALE.at >= rate.at + rate.len);
        const { assert!(SMALL_CULL.at > LOD_SCALE.at); }
        const { assert!(VEHICLE_LOD_BIAS.at > SMALL_CULL.at); }
    }

    #[test]
    fn the_codes_store_the_value_where_the_title_did() {
        let lod = lod_scale_code(0.35);
        assert_eq!(lod.len(), LOD_SCALE.bytes.len());
        assert_eq!(lod[0], 0xb8);
        assert_eq!(f32::from_bits(u32::from_le_bytes(lod[1..5].try_into().unwrap())), 0.35);
        assert_eq!(lod[5..7], [0x89, 0x05]);
        assert_eq!(target(LOD_SCALE.at, &lod, 11), LOD_SCALE_GLOBAL);
        assert_eq!(lod[11..], [0xc5, 0xf9, 0x6e, 0xc0, 0x90]);

        for (at, global, len, code) in [
            (SMALL_CULL.at, SMALL_CULL_GLOBAL, SMALL_CULL.bytes.len(), small_cull_code(2.5)),
            (VEHICLE_LOD_BIAS.at, VEHICLE_LOD_BIAS_GLOBAL, VEHICLE_LOD_BIAS.bytes.len(), vehicle_lod_bias_code(-0.5)),
        ] {
            assert_eq!(code.len(), len);
            assert_eq!(code[..2], [0xc7, 0x05]);
            let disp = i32::from_le_bytes(code[2..6].try_into().unwrap());
            assert_eq!((at as i64 + 10 + i64::from(disp)) as usize, global);
            assert!(code[10..].iter().all(|&b| b == 0x90));
        }
        assert_eq!(f32::from_bits(u32::from_le_bytes(small_cull_code(2.5)[6..10].try_into().unwrap())), 2.5);
        assert_eq!(f32::from_bits(u32::from_le_bytes(vehicle_lod_bias_code(-0.5)[6..10].try_into().unwrap())), -0.5);
    }

    #[test]
    fn switches_parse() {
        assert_eq!(parse("0.35", 0.05..=1.0), Some(0.35));
        assert_eq!(parse(" 1 ", 0.05..=1.0), Some(1.0));
        assert_eq!(parse("0", 0.05..=1.0), None);
        assert_eq!(parse("off", 0.05..=1.0), None);
        assert_eq!(parse("", 0.05..=1.0), None);
        assert_eq!(parse("1.5", 0.05..=1.0), None);
        assert_eq!(parse("0.01", 0.05..=1.0), None);
        assert_eq!(parse("nan", 0.05..=1.0), None);
        assert_eq!(parse("-0.5", -2.0..=4.0), Some(-0.5));
        assert_eq!(parse("3.5", 0.25..=16.0), Some(3.5));
    }
}
