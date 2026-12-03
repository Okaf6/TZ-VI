//! Differential harness for the formats rewrite.
//!
//! The candidate is `tzvi-formats`. These helpers name the CPU paths, compare
//! bytes, find `dxcompiler.dll`, and run one detile on the card.

#[cfg(windows)]
mod compute;
#[cfg(windows)]
pub use compute::run_on_card;

use std::path::{Path, PathBuf};

/// Which CPU implementation a differential test runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuPath {
    /// Wide detile and BCPack. The default.
    Avx2,
    /// The same bytes, one lane at a time. `TZVI_FORMATS_SCALAR=1`.
    Scalar,
}

/// `TZVI_FORMATS_SCALAR=1` forces the scalar path. Deleted, empty, or `0`
/// leaves both paths on.
pub fn paths_for(switch: Option<&str>) -> &'static [CpuPath] {
    match switch {
        Some("1") => &[CpuPath::Scalar],
        _ => &[CpuPath::Avx2, CpuPath::Scalar],
    }
}

/// The process's `TZVI_FORMATS_SCALAR` value, if set.
pub fn scalar_switch() -> Option<String> {
    std::env::var("TZVI_FORMATS_SCALAR").ok()
}

/// Byte-for-byte compare. `path` is named in the failure so a scalar miss
/// is not reported as an AVX2 miss.
pub fn assert_same(path: CpuPath, reference: &[u8], candidate: &[u8]) {
    assert_eq!(
        candidate, reference,
        "{path:?}: {} bytes from the candidate, {} from the reference",
        candidate.len(),
        reference.len()
    );
}

/// `dxcompiler.dll` fetched by `scripts/get-dxcompiler.ps1` into `dxc/`,
/// or the file or directory named by `TZVI_DXCOMPILER`. Never a copy in
/// the repository.
pub fn find_dxcompiler() -> Option<PathBuf> {
    if let Some(given) = std::env::var_os("TZVI_DXCOMPILER") {
        let given = PathBuf::from(given);
        if given.is_file() {
            return Some(given);
        }
        let inside = given.join("dxcompiler.dll");
        if inside.is_file() {
            return Some(inside);
        }
    }
    let fetched = workspace_root().join("dxc").join("dxcompiler.dll");
    fetched.is_file().then_some(fetched)
}

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("..")
}

/// A hardware DXGI adapter. Software adapters (WARP) do not count.
#[cfg(windows)]
pub fn hardware_card() -> bool {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory2, IDXGIAdapter1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE,
        DXGI_CREATE_FACTORY_FLAGS,
    };
    let Ok(factory) = (unsafe { CreateDXGIFactory2::<IDXGIFactory1>(DXGI_CREATE_FACTORY_FLAGS(0)) }) else {
        return false;
    };
    let mut index = 0u32;
    loop {
        let Ok(adapter): Result<IDXGIAdapter1, _> = (unsafe { factory.EnumAdapters1(index) }) else {
            return false;
        };
        index += 1;
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };
        if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) == 0 {
            return true;
        }
    }
}

#[cfg(not(windows))]
pub fn hardware_card() -> bool {
    false
}
