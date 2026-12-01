//! `gx-scenario::dsl::words::cr2_queries`: the `queries` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_queries` ([`Cr2QueriesWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_queries`.

use super::{Def, Problem, Word};

/// What the `queries` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2QueriesWords {}

/// The `queries` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `queries` lane adds; the
/// engine maps each in `run::engine::program::cr2_queries::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `queries` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
