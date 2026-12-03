//! One line for what the title asks for, at most once every 10 seconds.
//!
//! Nothing here sorts memory types into CPU-only or GPU-only. Each note
//! keeps the call, the raw type or flags, and the raw protection. The bits
//! 0x200 (uncached), 0x400 (write-combined) and 0x800 and above (the GPU
//! bits) are named beside the raw value.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::attributes;

const UNCACHED: u32 = 0x200;
const WRITE_COMBINED: u32 = 0x400;
const GPU_BITS: u32 = 0x800;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Call {
    Alloc,
    Physical,
    Map,
    Scatter,
    Virtual,
}

struct Noted {
    call: Call,
    bytes: u64,
    /// Memory type for `XMemAlloc`, flags for the physical calls.
    tag: u64,
    protect: u32,
    /// `XMemVirtualAlloc`'s kind. Zero for the others.
    kind: u32,
}

struct Book {
    notes: Vec<Noted>,
    last: Option<Instant>,
}

static BOOK: Mutex<Book> = Mutex::new(Book { notes: Vec::new(), last: None });

fn lock() -> std::sync::MutexGuard<'static, Book> {
    BOOK.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn reset() {
    let mut book = lock();
    book.notes.clear();
    book.last = None;
}

/// Holds the census still while a test fills it. Two tests share one book.
pub fn hold_for_test() -> std::sync::MutexGuard<'static, ()> {
    static TEST: Mutex<()> = Mutex::new(());
    TEST.lock().unwrap_or_else(|e| e.into_inner())
}

/// `XMemAlloc`: size, the XALLOC word, and the page protection.
pub fn note_alloc(bytes: u64, word: u64, protect: u32) {
    let memory_type = u64::from(attributes::attributes(word).memory_type);
    push(Call::Alloc, bytes, memory_type, protect, 0);
}

/// `XMemAllocatePhysicalPages`: `count` pages and the flags argument.
pub fn note_physical(bytes: u64, flags: u64) {
    push(Call::Physical, bytes, flags, flags as u32, 0);
}

/// `XMemMapPhysicalPages` or `XMemMapPhysicalPagesScatter`.
pub fn note_map(scatter: bool, bytes: u64, protect: u32, flags: u64) {
    push(if scatter { Call::Scatter } else { Call::Map }, bytes, flags, protect, 0);
}

/// `XMemVirtualAlloc`: the protection, kind and flags the title passed.
pub fn note_virtual(bytes: u64, protect: u32, kind: u32, flags: u64) {
    push(Call::Virtual, bytes, flags, protect, kind);
}

fn push(call: Call, bytes: u64, tag: u64, protect: u32, kind: u32) {
    lock().notes.push(Noted { call, bytes, tag, protect, kind });
}

pub fn line() -> String {
    format_line(&lock().notes)
}

pub fn note_every() -> Option<String> {
    let mut book = lock();
    let due = match book.last {
        None => !book.notes.is_empty(),
        Some(last) => last.elapsed() >= Duration::from_secs(10),
    };
    if !due {
        return None;
    }
    book.last = Some(Instant::now());
    Some(format_line(&book.notes))
}

fn format_line(notes: &[Noted]) -> String {
    let mut rows: Vec<(Call, u64, u32, u32, u64, u64)> = Vec::new();
    for note in notes {
        if let Some(row) = rows
            .iter_mut()
            .find(|row| row.0 == note.call && row.1 == note.tag && row.2 == note.protect && row.3 == note.kind)
        {
            row.4 += 1;
            row.5 += note.bytes;
        } else {
            rows.push((note.call, note.tag, note.protect, note.kind, 1, note.bytes));
        }
    }
    if rows.is_empty() {
        return "census: nothing noted".to_string();
    }
    rows.iter()
        .map(|(call, tag, protect, kind, n, bytes)| row(*call, *tag, *protect, *kind, *n, *bytes))
        .collect::<Vec<_>>()
        .join("; ")
}

fn row(call: Call, tag: u64, protect: u32, kind: u32, n: u64, bytes: u64) -> String {
    let size = amount(bytes);
    let named = bits(protect);
    match call {
        Call::Alloc => format!("XMemAlloc type {tag:#x} protect {protect:#x} ({named}) {n} {size}"),
        Call::Physical => {
            format!("XMemAllocatePhysicalPages flags {tag:#x} ({named}) {n} {size}")
        }
        Call::Map => {
            format!("XMemMapPhysicalPages protect {protect:#x} ({named}) flags {tag:#x} {n} {size}")
        }
        Call::Scatter => format!(
            "XMemMapPhysicalPagesScatter protect {protect:#x} ({named}) flags {tag:#x} {n} {size}"
        ),
        Call::Virtual => format!(
            "XMemVirtualAlloc protect {protect:#x} ({named}) kind {kind:#x} flags {tag:#x} {n} {size}"
        ),
    }
}

fn amount(bytes: u64) -> String {
    if bytes >= 1 << 20 {
        format!("{}MiB", bytes >> 20)
    } else {
        format!("{}KiB", bytes >> 10)
    }
}

fn bits(protect: u32) -> String {
    let mut names = Vec::new();
    if protect & UNCACHED != 0 {
        names.push("uncached");
    }
    if protect & WRITE_COMBINED != 0 {
        names.push("write-combined");
    }
    if protect & !(GPU_BITS - 1) != 0 {
        names.push("gpu");
    }
    if names.is_empty() { "none".to_string() } else { names.join(",") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_keeps_the_raw_type_and_the_protection_bits() {
        let _hold = hold_for_test();
        reset();
        note_alloc(40 << 20, 1 << 29, 0x2404);
        note_alloc(16 << 20, 0x9 << 29, 0x4);
        note_physical(16 << 20, 0x3);
        note_map(false, 1 << 20, 0x22004, 0x183);
        note_map(true, 64 << 10, 0x4, 0x3);
        note_virtual(1162 << 20, 0x22004, 0x203000, 0x183);
        let text = line();
        assert!(text.contains("XMemAlloc type 0x1 protect 0x2404 (write-combined,gpu)"), "{text}");
        assert!(text.contains("XMemAlloc type 0x9 protect 0x4 (none)"), "{text}");
        assert!(text.contains("XMemAllocatePhysicalPages flags 0x3"), "{text}");
        assert!(text.contains("XMemMapPhysicalPages protect 0x22004 (gpu) flags 0x183"), "{text}");
        assert!(text.contains("XMemMapPhysicalPagesScatter protect 0x4 (none) flags 0x3"), "{text}");
        assert!(text.contains("XMemVirtualAlloc protect 0x22004 (gpu) kind 0x203000 flags 0x183"), "{text}");
        assert!(!text.contains("CPU-only") && !text.contains("GPU-only"), "{text}");
        assert!(note_every().is_some());
        assert!(note_every().is_none());
        eprintln!("{text}");
    }
}
