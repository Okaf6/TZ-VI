//! Runs each CPU path of `tzvi-formats` against `vi-ref-formats`.
//!
//! `TZVI_FORMATS_SCALAR=1` is set only around the scalar call, inside one
//! test, so both paths run in this process. A mismatch is printed with the
//! layout that produced it.

use std::sync::Mutex;

use tzvi_diff_formats::{CpuPath, paths_for};
use tzvi_formats::texture::{self as tz, PipeConfig as TzPipe};
use vi_ref_formats::texture::{self as rf, PipeConfig as RfPipe};

static SWITCH: Mutex<()> = Mutex::new(());

struct Case {
    name: &'static str,
    dimension: u8,
    width: u32,
    height: u32,
    depth: u32,
    mips: u32,
    element_bytes: u32,
    block: u32,
    swizzle: u32,
    pipe: Option<u8>,
}

fn dim(value: u8) -> (rf::Dimension, tz::Dimension) {
    match value {
        1 => (rf::Dimension::Tex1d, tz::Dimension::Tex1d),
        3 => (rf::Dimension::Tex3d, tz::Dimension::Tex3d),
        _ => (rf::Dimension::Tex2d, tz::Dimension::Tex2d),
    }
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    let push = |out: &mut Vec<Case>, name, swizzle, w, h, mips, bytes, block| {
        out.push(Case {
            name,
            dimension: 2,
            width: w,
            height: h,
            depth: 1,
            mips,
            element_bytes: bytes,
            block,
            swizzle,
            pipe: None,
        });
    };
    push(&mut out, "linear-32x16", 0, 32, 16, 1, 4, 1);
    push(&mut out, "linear-mips", 0, 100, 60, 5, 4, 1);
    push(&mut out, "64k-d", 10, 256, 128, 1, 4, 1);
    push(&mut out, "64k-d-mips", 10, 128, 128, 8, 4, 1);
    push(&mut out, "64k-s", 9, 64, 64, 4, 4, 1);
    push(&mut out, "4k-s", 5, 40, 24, 3, 4, 1);
    push(&mut out, "4k-d", 6, 33, 17, 1, 1, 1);
    push(&mut out, "256-s", 1, 20, 12, 1, 2, 1);
    push(&mut out, "256-d", 2, 16, 16, 1, 8, 1);
    push(&mut out, "bc-8", 9, 32, 32, 3, 8, 4);
    push(&mut out, "bc-16", 10, 16, 16, 4, 16, 4);
    push(&mut out, "elem-16", 9, 8, 8, 1, 16, 1);
    out.push(Case {
        name: "3d-s",
        dimension: 3,
        width: 32,
        height: 16,
        depth: 8,
        mips: 3,
        element_bytes: 4,
        block: 1,
        swizzle: 9,
        pipe: None,
    });
    out.push(Case {
        name: "array-d",
        dimension: 2,
        width: 48,
        height: 24,
        depth: 3,
        mips: 2,
        element_bytes: 4,
        block: 1,
        swizzle: 10,
        pipe: None,
    });
    for (name, swizzle, pipe) in [
        ("64k-s-x-s", 25, 0),
        ("64k-s-x-x", 25, 1),
        ("64k-r-x-s", 27, 0),
        ("64k-z-x-x", 24, 1),
        ("4k-d-x-s", 22, 0),
    ] {
        out.push(Case {
            name,
            dimension: 2,
            width: 64,
            height: 32,
            depth: 1,
            mips: 4,
            element_bytes: 4,
            block: 1,
            swizzle,
            pipe: Some(pipe),
        });
    }
    out
}

fn fill(bytes: &mut [u8]) {
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = (i.wrapping_mul(17).wrapping_add(3)) as u8;
    }
}

fn compare_case(case: &Case, path: CpuPath) -> Result<(), String> {
    let (rd, td) = dim(case.dimension);
    let rdesc = rf::Desc {
        dimension: rd,
        width: case.width,
        height: case.height,
        depth: case.depth,
        mips: case.mips,
        element_bytes: case.element_bytes,
        block: case.block,
        samples: 1,
        swizzle: rf::Swizzle(case.swizzle),
    };
    let tdesc = tz::Desc {
        dimension: td,
        width: case.width,
        height: case.height,
        depth: case.depth,
        mips: case.mips,
        element_bytes: case.element_bytes,
        block: case.block,
        samples: 1,
        swizzle: tz::Swizzle(case.swizzle),
    };
    let mut reference = rf::Layout::new(&rdesc).map_err(|_| "reference rejected the layout")?;
    let mut candidate = tz::Layout::new(&tdesc).map_err(|_| "tzvi-formats rejected the layout")?;
    if let Some(pipe) = case.pipe {
        let (rp, tp) = if pipe == 0 {
            (RfPipe::Pipes8Packers4, TzPipe::Pipes8Packers4)
        } else {
            (RfPipe::Pipes32Packers8, TzPipe::Pipes32Packers8)
        };
        reference.configure_xor(rp);
        candidate.configure_xor(tp);
    }
    if reference.size != candidate.size {
        return Err(format!("size {} vs {}", reference.size, candidate.size));
    }
    if reference.mips.len() != candidate.mips.len() {
        return Err(format!(
            "mip count {} vs {}",
            reference.mips.len(),
            candidate.mips.len()
        ));
    }
    for (i, (rm, tm)) in reference.mips.iter().zip(candidate.mips.iter()).enumerate() {
        if rm.width != tm.width || rm.height != tm.height || rm.offset != tm.offset || rm.pitch != tm.pitch
        {
            return Err(format!(
                "mip {i} ref {}x{} off {} pitch {} vs {}x{} off {} pitch {}",
                rm.width, rm.height, rm.offset, rm.pitch, tm.width, tm.height, tm.offset, tm.pitch
            ));
        }
        let z_max = if case.dimension == 3 { rm.depth } else { case.depth };
        for z in 0..z_max {
            for y in (0..rm.height).step_by(1.max(rm.height as usize / 4)) {
                for x in (0..rm.width).step_by(1.max(rm.width as usize / 4)) {
                    let left = reference.offset(i as u32, x, y, z).ok();
                    let right = candidate.offset(i as u32, x, y, z).ok();
                    if left != right {
                        return Err(format!(
                            "offset mip {i} {x},{y},{z} ref {left:?} vs {right:?}"
                        ));
                    }
                }
            }
        }
    }
    let mut tiled = vec![0u8; reference.size as usize];
    for mip in 0..case.mips {
        let m = &reference.mips[mip as usize];
        let row = m.width as usize * case.element_bytes as usize;
        let depth = m.depth as usize;
        let mut linear = vec![0u8; row * m.height as usize * depth];
        fill(&mut linear);
        let slice = 0;
        reference
            .tile(&mut tiled, mip, slice, &linear, row, row * m.height as usize)
            .map_err(|_| format!("reference tile mip {mip}"))?;
        let mut back_r = vec![0u8; linear.len()];
        let mut back_t = vec![0u8; linear.len()];
        reference
            .detile(&tiled, mip, slice, &mut back_r, row, row * m.height as usize)
            .map_err(|_| format!("reference detile mip {mip}"))?;
        candidate
            .detile(&tiled, mip, slice, &mut back_t, row, row * m.height as usize)
            .map_err(|err| format!("tzvi detile mip {mip}: {err:?}"))?;
        if back_r != linear {
            return Err(format!("reference round trip failed on mip {mip}"));
        }
        if back_t != back_r {
            let at = back_t.iter().zip(&back_r).position(|(a, b)| a != b).unwrap();
            return Err(format!(
                "detile mip {mip} path {path:?} byte {at}: {:02x} vs {:02x}",
                back_t[at], back_r[at]
            ));
        }
    }
    Ok(())
}

#[test]
fn both_paths_match_the_reference_on_every_layout() {
    let _guard = SWITCH.lock().unwrap();
    let mut failures = Vec::new();
    for path in [CpuPath::Avx2, CpuPath::Scalar] {
        if path == CpuPath::Scalar {
            unsafe { std::env::set_var("TZVI_FORMATS_SCALAR", "1") };
        } else {
            unsafe { std::env::remove_var("TZVI_FORMATS_SCALAR") };
        }
        for case in cases() {
            if let Err(why) = compare_case(&case, path) {
                let line = format!("{path:?} {}: {why}", case.name);
                eprintln!("mismatch: {line}");
                failures.push(line);
            }
        }
    }
    unsafe { std::env::remove_var("TZVI_FORMATS_SCALAR") };
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn a_deleted_or_zero_switch_keeps_both_paths() {
    assert_eq!(paths_for(None), &[CpuPath::Avx2, CpuPath::Scalar]);
    assert_eq!(paths_for(Some("0")), &[CpuPath::Avx2, CpuPath::Scalar]);
    assert_eq!(paths_for(Some("")), &[CpuPath::Avx2, CpuPath::Scalar]);
}

#[test]
fn scalar_switch_forces_the_scalar_path() {
    assert_eq!(paths_for(Some("1")), &[CpuPath::Scalar]);
}

mod goldens {
struct Case {
    name: &'static str,
    packed: &'static str,
    size: usize,
    hash: u64,
}

fn hex(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks_exact(2)
        .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
        .collect()
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, &byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3)
    })
}

#[test]
fn bcpack_goldens_match_on_both_decoders() {
    let reference = vi_ref_formats::bcpack::Tables::builtin().expect("reference tables");
    let candidate = tzvi_formats::bcpack::Tables::builtin().expect("tzvi tables");
    let groups: [&[Case]; 7] = [
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc1.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc2.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc3.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc4.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc5.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc6.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc7.rs"),
    ];
    let mut failures = Vec::new();
    let mut count = 0usize;
    for (bc, cases) in (1u8..=7).zip(groups) {
        for case in cases {
            count += 1;
            let packed = hex(case.packed);
            let mut left = vec![0u8; case.size];
            let mut right = vec![0u8; case.size];
            let left_err = vi_ref_formats::bcpack::decode(bc, &packed, &mut left, &reference).err();
            let right_err = tzvi_formats::bcpack::decode(bc, &packed, &mut right, &candidate).err();
            let left_hash = fnv(&left);
            let right_hash = fnv(&right);
            if left_err.is_some()
                || right_err.is_some()
                || left != right
                || left_hash != case.hash
                || right_hash != case.hash
            {
                let line = format!(
                    "bc{bc} {}: ref {left_err:?} hash {left_hash:016x}, tzvi {right_err:?} hash {right_hash:016x}, expected {:016x}",
                    case.name, case.hash
                );
                eprintln!("mismatch: {line}");
                failures.push(line);
            }
        }
    }
    assert_eq!(count, 1076, "golden count");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
}
