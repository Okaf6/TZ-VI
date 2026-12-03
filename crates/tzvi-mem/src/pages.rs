//! Physical pages, 64 KiB each, taken from 16 MiB `SEC_COMMIT` sections.
//!
//! `XMemAllocatePhysicalPages` makes the sections. `XMemMapPhysicalPages`
//! and `XMemMapPhysicalPagesScatter` are counted with the flags those pages
//! were allocated under. The view itself is not built here: that is the
//! loader's mapping of the title, and it is not the full console mapper.

use std::sync::Mutex;

use crate::census;
use crate::commit::{PIECE, Piece, commit_piece};

/// The console's page.
pub const PAGE: usize = 64 << 10;

struct Page {
    flags: u64,
}

struct Pool {
    /// Index 0 is unused, so page number 0 stays "no page".
    pages: Vec<Page>,
    sections: Vec<Piece>,
    /// Pages still free in the last section.
    spare: usize,
}

static POOL: Mutex<Pool> = Mutex::new(Pool { pages: Vec::new(), sections: Vec::new(), spare: 0 });

fn pool() -> std::sync::MutexGuard<'static, Pool> {
    POOL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Allocates `count` pages. The flags word is stored on each page and noted.
/// Sections are created 16 MiB at a time, one per 256 pages, not up front.
pub fn allocate_physical(flags: u64, count: usize) -> Option<Vec<usize>> {
    if count == 0 {
        return None;
    }
    let per = PIECE / PAGE;
    let mut pool = pool();
    let mut numbers = Vec::with_capacity(count);
    for _ in 0..count {
        if pool.spare == 0 {
            let piece = commit_piece().ok()?;
            eprintln!("{}", piece.log);
            pool.sections.push(piece);
            pool.spare = per;
        }
        pool.pages.push(Page { flags });
        pool.spare -= 1;
        numbers.push(pool.pages.len());
    }
    census::note_physical((count * PAGE) as u64, flags);
    Some(numbers)
}

/// Notes one `XMemMapPhysicalPages` of `count` pages. Page number 0 is an unmap.
pub fn map_physical(pages: &[usize]) -> bool {
    note_pages(false, pages)
}

/// Notes one `XMemMapPhysicalPagesScatter`.
pub fn map_scatter(pages: &[usize]) -> bool {
    note_pages(true, pages)
}

fn note_pages(scatter: bool, pages: &[usize]) -> bool {
    if pages.is_empty() {
        return false;
    }
    let pool = pool();
    let mut flags = 0u64;
    let mut bytes = 0usize;
    // The map calls do not take a protection. The bits 0x200, 0x400 and
    // 0x800 and above arrive on XMemVirtualAlloc, which is noted there.
    for &number in pages {
        if number == 0 {
            continue;
        }
        let Some(page) = pool.pages.get(number - 1) else {
            return false;
        };
        if bytes == 0 {
            flags = page.flags;
        }
        bytes += PAGE;
    }
    drop(pool);
    if bytes > 0 {
        census::note_map(scatter, bytes as u64, 0, flags);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_page_is_a_physical_allocation_and_both_maps() {
        let _hold = crate::census::hold_for_test();
        crate::census::reset();
        let pages = allocate_physical(0x183, 1).expect("16 MiB section");
        assert_eq!(pages.len(), 1);
        assert!(map_physical(&pages));
        assert!(map_scatter(&[pages[0], 0]));
        let text = crate::census::line();
        assert!(text.contains("XMemAllocatePhysicalPages flags 0x183"), "{text}");
        assert!(text.contains("XMemMapPhysicalPages protect 0x0 (none) flags 0x183"), "{text}");
        assert!(text.contains("XMemMapPhysicalPagesScatter protect 0x0 (none) flags 0x183"), "{text}");
        eprintln!("{text}");
    }
}
