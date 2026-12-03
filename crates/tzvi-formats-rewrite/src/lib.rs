//! Formats the title's files use: texture layout and copies, BCPack, XMA, Scaleform.
//!
//! Nothing in this crate links the reference. `TZVI_FORMATS_SCALAR=1` forces
//! the scalar copies; any other value, including a missing variable, uses
//! AVX2 when the CPU has it. The switch is read on each copy so one process
//! can run both paths. 64KB_D runs of 16 bytes stay on the scalar copy.
//! `TZVI_FORMATS_PAIR=1` tries two of those runs as one 32-byte store.

pub mod bcpack;
pub mod gfx;
pub mod texture;
pub mod xma;

mod xor_patterns;

/// `true` only when the scalar switch is exactly `1`.
pub fn scalar_forced() -> bool {
    matches!(
        std::env::var("TZVI_FORMATS_SCALAR").as_deref(),
        Ok("1")
    )
}

pub(crate) fn avx2_copies() -> bool {
    !scalar_forced() && std::is_x86_feature_detected!("avx2")
}
