//! The memory ledger: one line, every five seconds in every build, that puts every gigabyte of the
//! card's memory, of the PC's memory shared with the card, and of the process's own memory under a
//! name, and says how much is left with none.
//!
//! Why: on the test machine (RTX 2080 SUPER 8 GB, 32 GB of RAM) run 085522 of 2026-12-02 went from
//! 8.4 GB of private memory and 16.4 GB of the PC free to 24.6 GB and 1.1 GB free within a minute of
//! loading, while the card was past its budget (7.2 GB of 7.1). About fifteen separate rules decide
//! memory (the texture line, the windows' cap, the room in the PC's memory, the pressure flag, the
//! BLAS budget, the block packing ...), each tuned alone in its own session; none knows what the
//! others hold. The lines each of them writes name their own part, at their own times, and the
//! process line (`procmem`) left 7.7 GB "unnamed". Before one owner can split the memory between
//! them, one place has to say what each holds now. This is that place; it changes nothing.
//!
//! What it reads, all without a lock of the frame's path (counters, or the last result of a census
//! that runs on a thread of its own):
//!
//! - the system's own figures: the card's budget and use and the PC memory the card's driver holds
//!   for this process (`QueryVideoMemoryInfo`, both groups), the process's private bytes and working
//!   set, the PC's free memory and what is left to commit;
//! - on the card: texture blocks (whole 64 MiB blocks, and what textures hold in them), windows,
//!   card copies of title buffers and their twins, render targets (the last `targets_line`, every
//!   30 s), hardware RT structures (the BLAS ledger);
//! - in the PC's memory shared with the card: host copies of title memory (each is a buffer the
//!   card's driver made in the PC's memory), texture copies made there, texture staging;
//! - in the process: the title's own memory at console addresses (the last `procmem` walk, once a
//!   minute), shader containers and translated shaders.
//!
//! "Without a name" is what the system says is in use less what the named parts add up to: on the
//! card that is DLSS, the swap chain, our lists and query heaps and the driver's own; in the shared
//! group, upload and read-back buffers and whatever else the driver made there. A figure that is
//! larger than its group shows as a negative remainder (a part counted twice or a census out of
//! date), not as zero, so the line never hides a mistake of its own.
//!
//! Diagnostics builds also say how much of the process's unnamed part is our own Rust blocks
//! (`copystat`'s counting allocator stands in front of mimalloc there); the rest of it is the
//! card's driver, the graphics runtime, mimalloc's kept free pages and thread stacks.
//!
//! `TZVI_LEDGER=0` leaves the line out.

use std::sync::atomic::Ordering::Relaxed;

/// One look at the memory, in bytes. Built by [`look`], written by [`Ledger::text`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Ledger {
    /// The card's budget (after `TZVI_VRAM_BUDGET_MB`) and what this process uses of it.
    pub card_budget: u64,
    pub card_used: u64,
    /// Texture blocks on the card (whole blocks) and the bytes textures hold in them.
    pub texture_blocks: u64,
    pub texture_held: u64,
    pub windows: u64,
    /// Card copies of title buffers, and their "before" twins.
    pub buffer_copies: u64,
    pub buffer_twins: u64,
    /// Render targets with their twins, at the last census (0 before the first).
    pub targets: u64,
    pub rt_structures: u64,
    /// The PC's memory the card's driver holds for this process: budget and use.
    pub shared_budget: u64,
    pub shared_used: u64,
    pub host_copies: u64,
    pub pc_textures: u64,
    pub staging: u64,
    /// The process: private bytes as the system counts them, and the working set.
    pub private: u64,
    pub working: u64,
    /// The title's own memory at console addresses at the last walk: private and mapped.
    pub title_private: u64,
    pub title_mapped: u64,
    pub shaders: u64,
    /// Our own Rust blocks alive (diagnostics builds count every block; `None` in release).
    pub rust_blocks: Option<u64>,
    /// The PC: physical memory free, and what is left to commit.
    pub pc_free: u64,
    pub commit_left: u64,
}

impl Ledger {
    /// The card's memory in use that no part names (negative: the parts add up to more).
    pub(crate) fn card_unnamed(&self) -> i64 {
        rest(
            self.card_used,
            &[self.texture_blocks, self.windows, self.buffer_copies, self.buffer_twins, self.targets, self.rt_structures],
        )
    }

    /// The PC memory the card's driver holds that no part names.
    pub(crate) fn shared_unnamed(&self) -> i64 {
        rest(self.shared_used, &[self.host_copies, self.pc_textures, self.staging])
    }

    /// The process's private bytes that neither the title, the driver's shared memory nor our
    /// shaders account for.
    pub(crate) fn private_unnamed(&self) -> i64 {
        rest(self.private, &[self.title_private, self.shared_used, self.shaders])
    }

    /// The log line.
    pub(crate) fn text(&self) -> String {
        let mb = |b: u64| b >> 20;
        let smb = |b: i64| b / (1 << 20);
        let ours = self
            .rust_blocks
            .map_or(String::new(), |b| format!(" (of it our own Rust blocks {} MB, counted)", mb(b)));
        format!(
            "memory ledger: the card {} of {} MB = texture blocks {} (textures hold {}) + windows {} + copies of title \
             buffers {} (twins {}) + render targets {} + ray tracing {} + without a name {} (DLSS, swap chain, ours, \
             the driver) | the PC's memory the card's driver holds {} of {} MB = host copies of title memory {} + \
             texture copies {} + texture staging {} + without a name {} | the process {} MB private ({} MB in memory) = \
             the title's own {} (and {} MB of its sections mapped) + the driver's shared memory above {} + shaders {} + \
             without a name {}{ours} | the PC {} MB free, {} MB left to commit",
            mb(self.card_used),
            mb(self.card_budget),
            mb(self.texture_blocks),
            mb(self.texture_held),
            mb(self.windows),
            mb(self.buffer_copies),
            mb(self.buffer_twins),
            mb(self.targets),
            mb(self.rt_structures),
            smb(self.card_unnamed()),
            mb(self.shared_used),
            mb(self.shared_budget),
            mb(self.host_copies),
            mb(self.pc_textures),
            mb(self.staging),
            smb(self.shared_unnamed()),
            mb(self.private),
            mb(self.working),
            mb(self.title_private),
            mb(self.title_mapped),
            mb(self.shared_used),
            mb(self.shaders),
            smb(self.private_unnamed()),
            mb(self.pc_free),
            mb(self.commit_left),
        )
    }
}

/// `total` less the sum of `parts`, signed.
fn rest(total: u64, parts: &[u64]) -> i64 {
    let named: u64 = parts.iter().sum();
    total as i64 - named as i64
}

fn on() -> bool {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("TZVI_LEDGER").is_none_or(|v| v != "0"))
}

/// The memory now. Reads counters and two system calls; takes no lock of the frame's path.
pub(crate) fn look() -> Ledger {
    let groups = crate::host::host().and_then(|h| h.video_memory());
    let [card_budget, card_used, shared_budget, shared_used] = groups.unwrap_or_default();
    // Darner's pools count blocks and free bytes, not one held-bytes pair.
    // Texture bytes are the host textures' card bytes; copies are the arenas.
    let [_, _, texture_blocks, texture_free] = crate::pool::park_blocks();
    let texture_held = crate::resource::HOST_TEXTURES[1].load(Relaxed);
    let texture_blocks = texture_blocks.saturating_mul(crate::pool::PARK_BLOCK).saturating_sub(texture_free);
    let (buffer_copies, buffer_twins, _) = crate::shadow::arena_bytes();
    let (working, private) = crate::procmem::process_memory();
    let (pc_free, commit_left) = crate::procmem::system_memory();
    let [_, shader_bytes, _, translated_bytes, ..] = crate::pipeline::kept();
    Ledger {
        card_budget,
        card_used,
        texture_blocks,
        texture_held,
        windows: 0,
        buffer_copies,
        buffer_twins,
        targets: crate::resource::TARGET_TEXTURES[0].load(Relaxed),
        rt_structures: 0,
        shared_budget,
        shared_used,
        host_copies: crate::shadow::live_copies()[1],
        pc_textures: crate::resource::KINDS[1].load(Relaxed),
        staging: crate::texture::live_staging_bytes(),
        private,
        working,
        title_private: crate::procmem::title_own().unwrap_or(0),
        title_mapped: 0,
        shaders: shader_bytes + translated_bytes,
        rust_blocks: None,
        pc_free,
        commit_left,
    }
}

/// The ledger's line; called with the frame-rate line's five-second part.
pub(crate) fn line() {
    if on() {
        tracing::info!("{}", look().text());
        tracing::info!("{}", crate::shadow::cpu_named_text());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_no_part_names_is_the_rest_and_shows_when_parts_add_up_to_more() {
        let gb = 1u64 << 30;
        let l = Ledger {
            card_used: 7 * gb,
            texture_blocks: 2 * gb,
            windows: gb,
            buffer_copies: gb,
            targets: gb,
            shared_used: 6 * gb,
            host_copies: 5 * gb,
            private: 20 * gb,
            title_private: 3 * gb,
            shaders: gb,
            ..Ledger::default()
        };
        assert_eq!(l.card_unnamed(), 2 * gb as i64);
        assert_eq!(l.shared_unnamed(), gb as i64);
        assert_eq!(l.private_unnamed(), 10 * gb as i64);
        let over = Ledger { card_used: gb, texture_blocks: 2 * gb, ..Ledger::default() };
        assert_eq!(over.card_unnamed(), -(gb as i64));
        assert!(over.text().contains("without a name -1024 (DLSS"));
        assert!(l.text().starts_with("memory ledger: the card 7168 of 0 MB = texture blocks 2048"));
    }
}
