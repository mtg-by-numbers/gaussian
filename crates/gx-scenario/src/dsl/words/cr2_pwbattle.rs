//! `gx-scenario::dsl::words::cr2_pwbattle`: the `pwbattle` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_pwbattle` ([`Cr2PwbattleWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_pwbattle`.

use super::{Def, Problem, Word};

/// What the `pwbattle` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2PwbattleWords {}

/// The `pwbattle` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `pwbattle` lane adds; the
/// engine maps each in `run::engine::program::cr2_pwbattle::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `pwbattle` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
