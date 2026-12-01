//! `gx-scenario::dsl::words::cr2_costs`: the `costs` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_costs` ([`Cr2CostsWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_costs`.

use super::{Def, Problem, Word};

/// What the `costs` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2CostsWords {}

/// The `costs` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `costs` lane adds; the
/// engine maps each in `run::engine::program::cr2_costs::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `costs` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
