//! `gx-search::tree::tt`: the transposition table — one node per position a
//! simulation may reach, keyed by the position as the searching seat may know
//! it (experiment X1, part a).
//!
//! A tree whose children are actions cannot share two orders' statistics: two
//! different orders of the same root action reach one position as two nodes
//! ([`crate::tree`]). The table closes that: a point the table already holds is
//! linked instead of added ([`Tree::link`](super::node::Tree::link)), so its
//! statistics are shared. Nothing here decides whether that pays: the switch is
//! [`Config::tt`](crate::sim::Config::tt), off by default, and X1b and X1c
//! measure it.
//!
//! The key is [`key`](Tt::key): a copy of the world through
//! [`copy_store`](gx_state::fork::n4::copy_store), every slot hidden from the
//! searching seat redacted to the unknown card
//! ([`redact_slots`](gx_view::seat_view::redact_slots)), the header generator
//! reset, and the canonical state's
//! [`fingerprint`](gx_core::control::loops::fingerprint). Without the redaction
//! and the reset no two worlds of one root would ever match. The cost is
//! charged on purpose (about 100 k instructions for the copy and 76 k to 135 k
//! for the fingerprint); X1b is where it is weighed.
//!
//! Paged by generation, not cleared: [`Tt::clear`] bumps `gen`, so a run's
//! entries go dead at once, and only a wrap of the counter zeroes `gens` (once
//! in 2^32 runs). An entry is live when its generation is the table's, the
//! whole 64-bit key is the verify, and a probe walks at most [`PROBES`]
//! entries linearly from `key % capacity` (a power of two). The scratch store
//! is made in [`Tt::new`], like [`World::new`](crate::sim::world::World::new):
//! nothing here allocates inside a simulation.

use gx_core::control::loops::fingerprint_redacted;
use gx_state::fork::n4;

use crate::determinise::St;
use crate::sim::SEATS;

/// Entries one probe looks at, at most.
pub const PROBES: usize = 8;
/// The smallest table: one cache line of entries.
pub const MIN_ENTRIES: u32 = 64;

/// The transposition table: `keys.len()` entries, a power of two.
pub struct Tt {
    /// Each entry's position key; the whole 64 bits verify a match.
    keys: Vec<u64>,
    /// Each entry's node.
    nodes: Vec<u32>,
    /// The generation each entry was written in.
    gens: Vec<u32>,
    /// The live generation: `gen` of the entries below.
    generation: u32,
    /// The store a key is taken in: the one allocation a key needs.
    scratch: Box<St>,
}

impl Tt {
    /// A table of `entries` entries, rounded up to a power of two and at
    /// least [`MIN_ENTRIES`]. Allocates everything, the scratch store too.
    pub fn new(entries: u32) -> Self {
        let cap = entries.max(MIN_ENTRIES).next_power_of_two() as usize;
        Self {
            keys: vec![0; cap],
            nodes: vec![0; cap],
            gens: vec![0; cap],
            generation: 0,
            scratch: Box::new(St::EMPTY),
        }
    }

    /// Kills every entry: the next run sees a table with nothing in it. The
    /// generation wrap zeroes `gens` once (2^32 runs).
    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        if self.generation == 0 {
            self.gens.fill(0);
            self.generation = 1;
        }
    }

    /// The node entered under `key` this generation, if any: a linear probe of
    /// at most [`PROBES`] entries from `key % capacity`.
    pub fn find(&self, key: u64) -> Option<u32> {
        let mask = self.keys.len() - 1;
        let at = key as usize & mask;
        for i in 0..PROBES {
            let s = (at + i) & mask;
            if self.gens[s] != self.generation {
                return None;
            }
            if self.keys[s] == key {
                return Some(self.nodes[s]);
            }
        }
        None
    }

    /// Enters `node` under `key` in the first free entry within [`PROBES`];
    /// `false` when all of them are live (counted as full).
    pub fn insert(&mut self, key: u64, node: u32) -> bool {
        let mask = self.keys.len() - 1;
        let at = key as usize & mask;
        for i in 0..PROBES {
            let s = (at + i) & mask;
            if self.gens[s] != self.generation {
                self.gens[s] = self.generation;
                self.keys[s] = key;
                self.nodes[s] = node;
                return true;
            }
        }
        false
    }

    /// The key of the position in store `g`, as `searching` may know it.
    /// Zero-copy when called via [`Tt::key_mut`]; `key` copies once into
    /// `self.scratch` for immutable callers (e.g. the root).
    pub fn key(&mut self, g: &St, searching: u8) -> u64 {
        n4::copy_store(g, &mut self.scratch);
        fingerprint_redacted(
            &mut *self.scratch,
            &gx_prog::spell::tally::Clamp::MASKED,
            searching,
            SEATS,
        )
    }

    /// Zero-copy position key directly over `&mut St`: skips the 110 KB
    /// `copy_store` and separate redaction pass on every simulation probe.
    pub fn key_mut(&mut self, g: &mut St, searching: u8) -> u64 {
        fingerprint_redacted(g, &gx_prog::spell::tally::Clamp::MASKED, searching, SEATS)
    }
}
