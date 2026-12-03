use std::path::PathBuf;

fn main() {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let root = manifest.join("../..");
    let builds = root.join("BUILDS");
    let exe = std::env::var_os("TZVI_EMBED_EXE").map(PathBuf::from).unwrap_or_else(|| {
        let named = std::env::var_os("CARGO_TARGET_DIR").map(PathBuf::from);
        let found = [
            named.map(|dir| dir.join("release/TZ-VI.exe")),
            Some(builds.join("TZ-VI.exe")),
            Some(root.join("target/release/TZ-VI.exe")),
        ];
        found.into_iter().flatten().find(|path| path.is_file()).unwrap_or_else(|| root.join("target/release/TZ-VI.exe"))
    });
    if !exe.is_file() {
        panic!(
            "TZ-VI.exe was not found at {}. Build the main workspace first (`cargo build -p tzvi --release --locked` from the repository root) or set TZVI_EMBED_EXE to that file. The executable is not committed.",
            exe.display()
        );
    }
    let out = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR")).join("TZ-VI.exe");
    std::fs::copy(&exe, &out).unwrap_or_else(|e| panic!("copying {}: {e}", exe.display()));
    let path = out.display().to_string().replace('\\', "/");
    println!("cargo:rustc-env=TZVI_EMBEDDED={path}");
    println!("cargo:rerun-if-env-changed=TZVI_EMBED_EXE");
    println!("cargo:rerun-if-changed={}", exe.display());
    tauri_build::build();
}
