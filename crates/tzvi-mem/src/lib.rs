//! Title memory on this PC.
//!
//! A section is 16 MiB and made with `SEC_COMMIT` when the title asks for
//! pages, not as one pool at startup. `OpenExistingHeapFromFileMapping`
//! takes that kind of section. Nothing here calls `UpdateTileMappings`:
//! a tiled resource in a heap opened this way removed the device.

mod attributes;
mod census;
mod commit;
mod pages;

pub use attributes::{Attributes, attributes};
pub use census::{
    hold_for_test, line, note_alloc, note_every, note_map, note_physical, note_virtual, reset,
};
pub use commit::{PIECE, Piece, commit_left, commit_piece, open_committed};
pub use pages::{PAGE, allocate_physical, map_physical, map_scatter};

#[cfg(windows)]
mod probe;

#[cfg(windows)]
pub use probe::probe_section;
