//! `gx-scenario::dsl::words::cr2_layouts`: the `layouts` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_layouts` ([`Cr2LayoutsWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_layouts`.

use super::{Def, Problem, Word};

/// What the `layouts` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2LayoutsWords {}

/// The `layouts` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `layouts` lane adds; the
/// engine maps each in `run::engine::program::cr2_layouts::TRIGGERS`.
pub const TRIGGERS: &[&str] = &["transforms"];

/// The `layouts` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
