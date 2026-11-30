//! `gx-bench::real::pay`: the real-card program's synthetic cost abilities (CR 118.1)
//! as `Program::cost_ability` of [`super::RealBook`] reads them.
//!
//! An empty table until the pay family fills it from each row's
//! `Row.cost_rows``: no routine has one.
//!
//! Cost: built once with the program; a read is one flag or vector index.

use gx_compile::layout::Row;
use gx_prog::spell::Ability;

/// The synthetic cost abilities of the program, by routine id.
pub struct CostAbilities {}

impl CostAbilities {
    /// The cost abilities of `rows`: none yet.
    pub fn of(rows: &[Row]) -> Self {
        let _ = rows;
        Self {}
    }

    /// The cost ability whose routine is `routine` (`Program::cost_ability`).
    pub fn of_routine(&self, routine: u16) -> Option<Ability<'_>> {
        let _ = routine;
        None
    }
}
