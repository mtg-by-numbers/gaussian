//! `gx-scenario::dsl::words::cr2_keywords`: the `keywords` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_keywords` ([`Cr2KeywordsWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_keywords`.

use super::{Def, Problem, Word};

/// What the `keywords` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2KeywordsWords {}

/// The `keywords` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `keywords` lane adds; the
/// engine maps each in `run::engine::program::cr2_keywords::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `keywords` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
