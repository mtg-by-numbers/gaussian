//! `gx-scenario::dsl::words::cr2_status`: the `status` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_status` ([`Cr2StatusWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_status`.

use super::{Def, Problem, Word};

/// What the `status` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2StatusWords {}

/// The `status` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `status` lane adds; the
/// engine maps each in `run::engine::program::cr2_status::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `status` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
