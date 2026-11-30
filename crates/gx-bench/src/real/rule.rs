//! `gx-bench::real::rule`: the real-card program's rule changes of the game (CR 613.11)
//! as `Program::has_rules` of [`super::RealBook`] reads it.
//!
//! An empty table until the rule family fills it from each row's
//! `Row.statics``: no card has one.
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;

/// Whether the program has any rule fact.
pub struct Rules {
    any: bool,
}

impl Rules {
    /// The rule facts of `rows`: none yet.
    pub fn of(rows: &[Row]) -> Self {
        let _ = rows;
        Self { any: false }
    }

    /// Whether some card has one (`Program::has_rules`).
    pub fn any(&self) -> bool {
        self.any
    }
}
