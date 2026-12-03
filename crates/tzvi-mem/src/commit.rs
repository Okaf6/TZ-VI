//! A 16 MiB `SEC_COMMIT` section, made when the caller asks, not up front.
//!
//! `SEC_COMMIT` charges the whole section when it is created. This PC has
//! been down to 1–3 GiB of commit, so the pieces stay 16 MiB and the commit
//! still free is part of the log line.

use std::io;

#[cfg(windows)]
use windows_sys::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, PAGE_READWRITE,
    SEC_COMMIT, UnmapViewOfFile,
};
#[cfg(windows)]
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

/// Bytes of one section.
pub const PIECE: usize = 16 << 20;

/// Commit still available, from `MEMORYSTATUSEX.ullAvailPageFile`.
#[cfg(windows)]
pub fn commit_left() -> u64 {
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..unsafe { std::mem::zeroed() }
    };
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 { 0 } else { status.ullAvailPageFile }
}

#[cfg(not(windows))]
pub fn commit_left() -> u64 {
    0
}

/// One mapped 16 MiB section. Dropping it unmaps the view and closes the handle.
pub struct Piece {
    #[cfg(windows)]
    handle: *mut core::ffi::c_void,
    view: *mut u8,
    pub bytes: usize,
    /// The line written for this creation: size and commit left before and after.
    pub log: String,
}

unsafe impl Send for Piece {}

impl Drop for Piece {
    fn drop(&mut self) {
        #[cfg(windows)]
        unsafe {
            if !self.view.is_null() {
                UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS { Value: self.view.cast() });
            }
            if !self.handle.is_null() {
                windows_sys::Win32::Foundation::CloseHandle(self.handle);
            }
        }
    }
}

impl Piece {
    pub fn as_slice(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.view, self.bytes) }
    }

    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.view, self.bytes) }
    }

    #[cfg(windows)]
    pub fn handle(&self) -> *mut core::ffi::c_void {
        self.handle
    }
}

/// Creates one 16 MiB `SEC_COMMIT` section and maps it. The log line carries
/// the commit left before the call and after the section exists.
#[cfg(windows)]
pub fn commit_piece() -> io::Result<Piece> {
    let before = commit_left();
    let handle = unsafe {
        CreateFileMappingW(
            windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE,
            std::ptr::null(),
            PAGE_READWRITE | SEC_COMMIT,
            0,
            PIECE as u32,
            std::ptr::null(),
        )
    };
    if handle.is_null() || handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let after = commit_left();
    let mapped = unsafe { MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, PIECE) };
    let view = mapped.Value.cast::<u8>();
    if view.is_null() {
        unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
        return Err(io::Error::last_os_error());
    }
    let log = format!(
        "commit: 16 MiB section, commit left {} MiB before, {} MiB after",
        before >> 20,
        after >> 20
    );
    Ok(Piece { handle, view, bytes: PIECE, log })
}

/// A `SEC_COMMIT` section of `bytes`, not mapped. The caller maps it and
/// closes the handle. Pagefile sections are this, in the pieces the title's
/// allocator already packs (16 MiB unless the last piece is shorter).
#[cfg(windows)]
pub fn open_committed(bytes: usize) -> io::Result<*mut core::ffi::c_void> {
    let before = commit_left();
    let handle = unsafe {
        CreateFileMappingW(
            windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE,
            std::ptr::null(),
            PAGE_READWRITE | SEC_COMMIT,
            (bytes as u64 >> 32) as u32,
            bytes as u32,
            std::ptr::null(),
        )
    };
    if handle.is_null() || handle == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let after = commit_left();
    eprintln!(
        "commit: {} MiB section, commit left {} MiB before, {} MiB after",
        bytes >> 20,
        before >> 20,
        after >> 20
    );
    Ok(handle)
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;

    #[test]
    fn two_pieces_are_16_mib_and_name_the_commit_left() {
        let first = commit_piece().unwrap();
        let second = commit_piece().unwrap();
        assert_eq!(first.bytes, PIECE);
        assert_eq!(second.bytes, PIECE);
        first.as_slice();
        eprintln!("{}", first.log);
        eprintln!("{}", second.log);
        eprintln!("commit left with both open: {} MiB", commit_left() >> 20);
    }
}

#[cfg(not(windows))]
pub fn commit_piece() -> io::Result<Piece> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "windows"))
}
