//! `gx-bench::real::mana`: the real-card program's mana with a restriction on how it is spent (CR 106.12)
//! as `Program::has_restricted_mana` of [`super::RealBook`] reads it.
//!
//! An empty table until the mana family fills it from each row's
//! `Row.abilities` (their mana productions)`: no card has one.
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;

/// Whether the program has any mana fact.
pub struct RestrictedMana {
    any: bool,
}

impl RestrictedMana {
    /// The mana facts of `rows`: none yet.
    pub fn of(rows: &[Row]) -> Self {
        let _ = rows;
        Self { any: false }
    }

    /// Whether some card has one (`Program::has_restricted_mana`).
    pub fn any(&self) -> bool {
        self.any
    }
}
