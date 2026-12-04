//! The record codecs' byte writer and reader: `W` writes a record's fields
//! into its spec bytes, `R` reads them back (03 "Data"; the record layouts in
//! 01, 08 and `lki.toml`). A child module of `triggers` only so that file
//! stays within its size cap; nothing here is public beyond `triggers`.
//!
//! Both are bounds-checked and neither panics: a field past the end of the
//! buffer is dropped on write and read as zero, which the callers' length
//! checks then refuse.

/// A byte writer over `b` at `at`; a field past the end is dropped.
pub(super) struct W<'a> {
    pub(super) b: &'a mut [u8],
    pub(super) at: usize,
}

impl W<'_> {
    pub(super) fn put(&mut self, x: &[u8]) {
        if let Some(d) = self.b.get_mut(self.at..self.at + x.len()) {
            d.copy_from_slice(x);
        }
        self.at += x.len();
    }
}

/// A byte reader over `b` at `at`: `K` bytes little-endian.
pub(super) struct R<'a> {
    pub(super) b: &'a [u8],
    pub(super) at: usize,
}

impl R<'_> {
    pub(super) fn n<const K: usize>(&mut self) -> [u8; K] {
        let mut o = [0u8; K];
        if let Some(s) = self.b.get(self.at..self.at + K) {
            o.copy_from_slice(s);
        }
        self.at += K;
        o
    }

    pub(super) fn u8(&mut self) -> u8 {
        self.n::<1>()[0]
    }

    pub(super) fn u16(&mut self) -> u16 {
        u16::from_le_bytes(self.n())
    }

    pub(super) fn u32(&mut self) -> u32 {
        u32::from_le_bytes(self.n())
    }
}
