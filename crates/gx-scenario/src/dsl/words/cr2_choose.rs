//! `gx-scenario::dsl::words::cr2_choose`: the `choose` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_choose` ([`Cr2ChooseWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_choose`.

use super::{Def, Problem, Word};

/// What the `choose` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2ChooseWords {}

/// The `choose` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `choose` lane adds; the
/// engine maps each in `run::engine::program::cr2_choose::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `choose` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
