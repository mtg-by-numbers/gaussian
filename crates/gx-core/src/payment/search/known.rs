//! `gx-core::payment::search::known`: the boards after a real step from which the play was not paid, so that a
//! question searches none of them twice.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md), "Packed rows".

use core::hash::{Hash, Hasher};

use super::Next;
use super::deep::REALS;
use crate::payment::board::Board;

/// Boards that a question remembers: no more than it can make.
const KNOWN: usize = REALS as usize;

/// The keys of the boards that are known not to pay.
pub(super) struct Known {
    keys: [u64; KNOWN],
    n: u8,
}

impl Known {
    pub const NONE: Self = Self {
        keys: [0; KNOWN],
        n: 0,
    };

    pub fn has(&self, key: u64) -> bool {
        self.keys.iter().take(self.n.into()).any(|&k| k == key)
    }

    pub fn put(&mut self, key: u64) {
        if let Some(k) = self.keys.get_mut(usize::from(self.n)) {
            *k = key;
            self.n += 1;
        }
    }
}

/// A name for the question whether a way that holds `next` pays from the board `b`, with so many permanents for a
/// divided part as `split` says. `mark`: the game it was read from, which can hold more than the board does
/// ([`Real::mark`](crate::payment::table::Real::mark)).
pub(super) fn key(b: &Board, next: &Next, split: Option<u8>, mark: u64) -> u64 {
    let mut h = Mix(mark);
    b.hash(&mut h);
    (next.begun, next.beside, next.fresh).hash(&mut h);
    (next.last, next.gone, split).hash(&mut h);
    h.finish()
}

struct Mix(u64);

impl Hasher for Mix {
    fn write(&mut self, bytes: &[u8]) {
        for c in bytes.chunks(8) {
            let w = c.iter().fold(0, |w, &b| w << 8 | u64::from(b));
            self.0 = (self.0.rotate_left(23) ^ w).wrapping_mul(0x9e37_79b9_7f4a_7c15);
        }
    }

    fn finish(&self) -> u64 {
        let h = self.0 ^ self.0 >> 29;
        h.wrapping_mul(0xbf58_476d_1ce4_e5b9)
    }
}
