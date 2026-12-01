//! `gx-scenario::dsl::words::cr2_combat`: the `combat` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_combat` ([`Cr2CombatWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_combat`.

use super::{Def, Problem, Word};

/// What the `combat` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2CombatWords {}

/// The `combat` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `combat` lane adds; the
/// engine maps each in `run::engine::program::cr2_combat::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[
    "attacks",
    "attacks-you",
    "blocks",
    "blocks-you",
    "combat-damage",
];

/// The `combat` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
