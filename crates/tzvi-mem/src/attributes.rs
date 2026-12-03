//! `XALLOC_ATTRIBUTES` as a 64-bit word.
//!
//! Memory type is 4 bits at bit 29, page size 2 bits at bit 14, alignment
//! 5 bits at bit 24. The allocator id is the 8 bits at bit 16. Object type
//! fills bits 0-13. The type number is not a placement group: the xmem
//! tests name 0x1 write-combined, 0xA GPU uncached and 0x9 physical uncached.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Attributes {
    pub object_type: u16,
    pub page_size: u8,
    pub allocator_id: u8,
    pub alignment: u8,
    pub memory_type: u8,
}

pub fn attributes(word: u64) -> Attributes {
    Attributes {
        object_type: (word & 0x3fff) as u16,
        page_size: ((word >> 14) & 0b11) as u8,
        allocator_id: ((word >> 16) & 0xff) as u8,
        alignment: ((word >> 24) & 0x1f) as u8,
        memory_type: ((word >> 29) & 0xf) as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_word_splits_where_the_console_puts_the_fields() {
        let word = (0x9u64 << 29) | (0x10 << 24) | (2 << 14) | (128 << 16);
        let a = attributes(word);
        assert_eq!(
            (a.memory_type, a.alignment, a.page_size, a.allocator_id),
            (0x9, 0x10, 2, 128)
        );
        assert_eq!(attributes(1 << 29).memory_type, 0x1);
        assert_eq!(attributes(0xA << 29).memory_type, 0xA);
    }
}
