//! `gx-scenario::dsl::words::cr2_delayed`: the `delayed` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_delayed` ([`Cr2DelayedWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_delayed`.

mod lasting;

use super::{Def, Problem, Word};
pub use lasting::{Lasting, Until};

/// What the `delayed` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2DelayedWords {
    /// Its `lasting` words, in order (CR 611.2b).
    pub lasting: Vec<Lasting>,
}

/// The `delayed` lane's card-table words.
pub const WORDS: &[Word] = lasting::WORDS;

/// Trigger event words (`triggered WORD ...`) the `delayed` lane adds; the
/// engine maps each in `run::engine::program::cr2_delayed::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `delayed` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
