//! Twenty runs on one core, after the clock has been busy.
//! Prints the median MB/s and the spread (max minus min).
//! Both sides use the same source and the same destination.
//!
//! `cargo test -p tzvi-diff-formats --release --offline --test speed -- --nocapture`

use std::hint::black_box;
use std::time::Instant;

use tzvi_formats::texture::{self as tz};
use vi_ref_formats::texture::{self as rf};

const RUNS: usize = 20;

fn mb_per_s(bytes: usize, seconds: f64) -> f64 {
    (bytes as f64 / 1_048_576.0) / seconds
}

fn pin_one_core() {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentThread() -> *mut core::ffi::c_void;
        fn SetThreadAffinityMask(thread: *mut core::ffi::c_void, mask: usize) -> usize;
    }
    unsafe {
        SetThreadAffinityMask(GetCurrentThread(), 1);
    }
}

fn settle() {
    let start = Instant::now();
    let mut x = 0x1234_5678_9abc_def0u64;
    while start.elapsed().as_millis() < 200 {
        x = x.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(1);
        black_box(x);
    }
}

fn report(label: &str, bytes: usize, times: &[f64]) {
    let mut rates: Vec<f64> = times.iter().map(|seconds| mb_per_s(bytes, *seconds)).collect();
    rates.sort_by(f64::total_cmp);
    let median = (rates[rates.len() / 2 - 1] + rates[rates.len() / 2]) / 2.0;
    let spread = rates[rates.len() - 1] - rates[0];
    eprintln!(
        "{label}: median {median:.1} MB/s, spread {spread:.1} (min {:.1}, max {:.1})",
        rates[0],
        rates[rates.len() - 1]
    );
}

fn time_detile(width: u32, height: u32, element: u32, block: u32, label: &str, pair: bool) {
    let rdesc = rf::Desc {
        dimension: rf::Dimension::Tex2d,
        width,
        height,
        depth: 1,
        mips: 1,
        element_bytes: element,
        block,
        samples: 1,
        swizzle: rf::Swizzle::SW_64KB_D,
    };
    let tdesc = tz::Desc {
        dimension: tz::Dimension::Tex2d,
        width,
        height,
        depth: 1,
        mips: 1,
        element_bytes: element,
        block,
        samples: 1,
        swizzle: tz::Swizzle::SW_64KB_D,
    };
    let reference = rf::Layout::new(&rdesc).unwrap();
    let candidate = tz::Layout::new(&tdesc).unwrap();
    let row = reference.mips[0].width as usize * element as usize;
    let rows = reference.mips[0].height as usize;
    let linear_bytes = row * rows;
    let mut image = vec![0u8; linear_bytes];
    for (i, byte) in image.iter_mut().enumerate() {
        *byte = (i * 17) as u8;
    }
    let mut tiled = vec![0u8; reference.size as usize];
    reference
        .tile(&mut tiled, 0, 0, &image, row, linear_bytes)
        .unwrap();
    let mut back = vec![0u8; linear_bytes];
    let depth_pitch = linear_bytes;
    let warmup = Instant::now();
    while warmup.elapsed().as_millis() < 150 {
        reference
            .detile(&tiled, 0, 0, &mut back, row, depth_pitch)
            .unwrap();
        candidate
            .detile(&tiled, 0, 0, &mut back, row, depth_pitch)
            .unwrap();
    }
    assert_eq!(back, image, "{label} bytes differ");

    let mut ref_times = Vec::with_capacity(RUNS);
    let mut tz_times = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let started = Instant::now();
        reference
            .detile(black_box(&tiled), 0, 0, black_box(&mut back), row, depth_pitch)
            .unwrap();
        ref_times.push(started.elapsed().as_secs_f64());
        black_box(&back);
        let started = Instant::now();
        candidate
            .detile(black_box(&tiled), 0, 0, black_box(&mut back), row, depth_pitch)
            .unwrap();
        tz_times.push(started.elapsed().as_secs_f64());
        black_box(&back);
    }
    assert_eq!(back, image, "{label} bytes differ");
    report(&format!("{label} reference"), linear_bytes, &ref_times);
    report(&format!("{label} tzvi-formats"), linear_bytes, &tz_times);

    if pair {
        unsafe { std::env::set_var("TZVI_FORMATS_PAIR", "1") };
        let warmup = Instant::now();
        while warmup.elapsed().as_millis() < 80 {
            candidate
                .detile(&tiled, 0, 0, &mut back, row, depth_pitch)
                .unwrap();
        }
        assert_eq!(back, image, "{label} pair bytes differ");
        let mut pair_times = Vec::with_capacity(RUNS);
        for _ in 0..RUNS {
            let started = Instant::now();
            candidate
                .detile(black_box(&tiled), 0, 0, black_box(&mut back), row, depth_pitch)
                .unwrap();
            pair_times.push(started.elapsed().as_secs_f64());
            black_box(&back);
        }
        unsafe { std::env::remove_var("TZVI_FORMATS_PAIR") };
        assert_eq!(back, image, "{label} pair bytes differ");
        report(&format!("{label} pair"), linear_bytes, &pair_times);
    }
}

#[allow(dead_code)]
struct Case {
    name: &'static str,
    packed: &'static str,
    size: usize,
    hash: u64,
}

fn cases() -> Vec<(u8, Vec<u8>, usize)> {
    let groups: [&[Case]; 7] = [
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc1.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc2.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc3.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc4.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc5.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc6.rs"),
        include!("../../../reference/vi-ref-formats/src/bcpack_goldens/bc7.rs"),
    ];
    (1u8..=7)
        .zip(groups)
        .flat_map(|(bc, cases)| {
            cases.iter().map(move |case| {
                let packed = case
                    .packed
                    .as_bytes()
                    .chunks_exact(2)
                    .map(|pair| u8::from_str_radix(std::str::from_utf8(pair).unwrap(), 16).unwrap())
                    .collect::<Vec<_>>();
                (bc, packed, case.size)
            })
        })
        .collect()
}

fn time_bcpack_goldens() {
    let reference = vi_ref_formats::bcpack::Tables::builtin().unwrap();
    let candidate = tzvi_formats::bcpack::Tables::builtin().unwrap();
    let cases = cases();
    let output_bytes: usize = cases.iter().map(|(_, _, size)| *size).sum();
    let mut back = vec![0u8; cases.iter().map(|(_, _, size)| *size).max().unwrap()];
    let mut expect = back.clone();
    for (bc, packed, size) in &cases {
        vi_ref_formats::bcpack::decode(*bc, packed, &mut expect[..*size], &reference).unwrap();
        tzvi_formats::bcpack::decode(*bc, packed, &mut back[..*size], &candidate).unwrap();
        assert_eq!(&back[..*size], &expect[..*size], "bc{bc}");
    }
    let warmup = Instant::now();
    while warmup.elapsed().as_millis() < 150 {
        for (bc, packed, size) in &cases {
            vi_ref_formats::bcpack::decode(*bc, packed, &mut back[..*size], &reference).unwrap();
            tzvi_formats::bcpack::decode(*bc, packed, &mut back[..*size], &candidate).unwrap();
        }
    }
    let mut ref_times = Vec::with_capacity(RUNS);
    let mut tz_times = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let started = Instant::now();
        for (bc, packed, size) in &cases {
            vi_ref_formats::bcpack::decode(*bc, packed, black_box(&mut back[..*size]), &reference)
                .unwrap();
        }
        ref_times.push(started.elapsed().as_secs_f64());
        black_box(&back);
        let started = Instant::now();
        for (bc, packed, size) in &cases {
            tzvi_formats::bcpack::decode(*bc, packed, black_box(&mut back[..*size]), &candidate)
                .unwrap();
        }
        tz_times.push(started.elapsed().as_secs_f64());
        black_box(&back);
    }
    report("bcpack goldens reference", output_bytes, &ref_times);
    report("bcpack goldens tzvi-formats", output_bytes, &tz_times);
}

fn time_bcpack_large() {
    let reference = vi_ref_formats::bcpack::Tables::builtin().unwrap();
    let candidate = tzvi_formats::bcpack::Tables::builtin().unwrap();
    let cases = cases();
    let (bc, packed, one) = cases
        .iter()
        .filter(|(bc, _, _)| *bc == 7)
        .max_by_key(|(_, _, size)| *size)
        .map(|(bc, packed, size)| (*bc, packed.clone(), *size))
        .unwrap();
    let target = (8192usize / 4) * (8192 / 4) * 16;
    let count = target.div_ceil(one);
    let bytes = count * one;
    let mut expect = vec![0u8; one];
    vi_ref_formats::bcpack::decode(bc, &packed, &mut expect, &reference).unwrap();
    let mut check = vec![0u8; one];
    tzvi_formats::bcpack::decode(bc, &packed, &mut check, &candidate).unwrap();
    assert_eq!(check, expect);
    let mut back = vec![0u8; bytes];
    let threads = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1);
    tzvi_formats::bcpack::decode_copies(bc, &packed, &mut back, one, threads, &candidate).unwrap();
    assert!(back.chunks_exact(one).all(|chunk| chunk == expect));

    let warmup = Instant::now();
    while warmup.elapsed().as_millis() < 200 {
        vi_ref_formats::bcpack::decode(bc, &packed, &mut back[..one], &reference).unwrap();
        tzvi_formats::bcpack::decode(bc, &packed, &mut back[..one], &candidate).unwrap();
    }
    let mut ref_times = Vec::with_capacity(RUNS);
    let mut tz_times = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let started = Instant::now();
        for chunk in back.chunks_exact_mut(one) {
            vi_ref_formats::bcpack::decode(bc, black_box(&packed), black_box(chunk), &reference)
                .unwrap();
        }
        ref_times.push(started.elapsed().as_secs_f64());
        let started = Instant::now();
        for chunk in back.chunks_exact_mut(one) {
            tzvi_formats::bcpack::decode(bc, black_box(&packed), black_box(chunk), &candidate)
                .unwrap();
        }
        tz_times.push(started.elapsed().as_secs_f64());
    }
    let label = format!("bcpack BC7 {count} x {one} bytes (8192x8192) one core");
    report(&format!("{label} reference"), bytes, &ref_times);
    report(&format!("{label} tzvi-formats"), bytes, &tz_times);

    let mut par_times = Vec::with_capacity(RUNS);
    for _ in 0..RUNS {
        let started = Instant::now();
        tzvi_formats::bcpack::decode_copies(
            bc,
            black_box(&packed),
            black_box(&mut back),
            one,
            threads,
            &candidate,
        )
        .unwrap();
        par_times.push(started.elapsed().as_secs_f64());
        black_box(&back);
    }
    report(
        &format!("bcpack BC7 {count} x {one} bytes {threads} cores"),
        bytes,
        &par_times,
    );
}

#[test]
fn rates() {
    unsafe {
        std::env::remove_var("TZVI_FORMATS_SCALAR");
        std::env::remove_var("TZVI_FORMATS_PAIR");
    }
    pin_one_core();
    settle();
    eprintln!("one core, {RUNS} runs, median and spread (max - min)");
    time_detile(256, 256, 4, 1, "detile 256x256 RGBA 64KB_D", true);
    time_detile(2048, 2048, 4, 1, "detile 2048x2048 RGBA 64KB_D", true);
    time_detile(8192, 8192, 16, 4, "detile 8192x8192 BC7 64KB_D", false);
    time_bcpack_goldens();
    time_bcpack_large();
}
