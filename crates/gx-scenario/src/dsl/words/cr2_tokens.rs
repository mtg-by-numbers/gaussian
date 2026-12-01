//! `gx-scenario::dsl::words::cr2_tokens`: the `tokens` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_tokens` ([`Cr2TokensWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_tokens`.

use super::{Def, Problem, Word};

/// What the `tokens` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2TokensWords {}

/// The `tokens` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `tokens` lane adds; the
/// engine maps each in `run::engine::program::cr2_tokens::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `tokens` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
