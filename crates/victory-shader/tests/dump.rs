//! The translations of named shaders, written out to read (`dxc -dumpbin`):
//! for finding what a heavy pass costs in its translated form. A run's
//! timing lines (`VICTORY_GPU_TIMING=1`, diagnostics builds) name the
//! heaviest pipelines by their shaders' hashes; the containers come from
//! the run's pipeline book (`known-shaders.bin` in the cache's `pipelines`
//! folder: stage, the container's blake3, its length, the container).
//!
//! Nothing of the title is in the repository: the book and the folder
//! written to are named by the environment, and the folder must lie outside
//! the repository.
//!
//! ```text
//! set VICTORY_DUMP_BOOK=%LOCALAPPDATA%\victory\cache\pipelines\known-shaders.bin
//! set VICTORY_DUMP_HASHES=8bbcbda6008eaa37,776d835da5ffa646
//! set VICTORY_DUMP_DIR=<a folder outside the repository>
//! set VICTORY_HOST_WAVE=32
//! cargo test -p victory-shader --test dump -- --ignored --nocapture
//! ```

use std::path::{Path, PathBuf};

#[test]
#[ignore = "wants VICTORY_DUMP_BOOK, VICTORY_DUMP_HASHES and VICTORY_DUMP_DIR (outside the repository)"]
fn translations_of_named_shaders_are_written_out() {
    let (Some(book), Some(hashes), Some(dir)) = (
        std::env::var_os("VICTORY_DUMP_BOOK"),
        std::env::var("VICTORY_DUMP_HASHES").ok(),
        std::env::var_os("VICTORY_DUMP_DIR"),
    ) else {
        eprintln!("VICTORY_DUMP_BOOK, VICTORY_DUMP_HASHES and VICTORY_DUMP_DIR unset: nothing to do");
        return;
    };
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("making the output folder");
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("the repository");
    assert!(!dir.canonicalize().expect("the output folder").starts_with(&repo), "the output folder lies inside the repository");
    let wanted: Vec<String> = hashes.split(',').map(|h| h.trim().to_ascii_lowercase()).filter(|h| !h.is_empty()).collect();
    let bytes = std::fs::read(&book).expect("reading the book");
    let mut at = 0usize;
    let mut found = 0;
    while at + 37 <= bytes.len() {
        let stage = bytes[at];
        let hash: String = bytes[at + 1..at + 9].iter().map(|b| format!("{b:02x}")).collect();
        let len = u32::from_le_bytes([bytes[at + 33], bytes[at + 34], bytes[at + 35], bytes[at + 36]]) as usize;
        let Some(container) = bytes.get(at + 37..at + 37 + len) else { break };
        at += 37 + len;
        if !wanted.iter().any(|w| hash.starts_with(w.as_str())) {
            continue;
        }
        found += 1;
        std::fs::write(dir.join(format!("{hash}.container")), container).expect("writing the container");
        match victory_shader::emit::translate(container) {
            Ok(host) => {
                std::fs::write(dir.join(format!("{hash}.dxil")), &host.dxil).expect("writing the translation");
                eprintln!("{hash}: stage {stage}, container {len} bytes, DXIL {} bytes", host.dxil.len());
            }
            Err(e) => eprintln!("{hash}: stage {stage}, does not translate: {e}"),
        }
    }
    eprintln!("{found} of {} named shaders found", wanted.len());
}
