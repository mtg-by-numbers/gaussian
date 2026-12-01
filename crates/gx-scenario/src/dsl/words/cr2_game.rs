//! `gx-scenario::dsl::words::cr2_game`: the `game` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_game` ([`Cr2GameWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_game`.

use super::{Def, Problem, Word};

/// What the `game` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2GameWords {}

/// The `game` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `game` lane adds; the
/// engine maps each in `run::engine::program::cr2_game::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `game` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
