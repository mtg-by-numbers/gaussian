//! `gx-scenario::dsl::words::cr2_layers`: the `layers` lane's card-table words.
//! Seams stub: no words yet. `Def::cr2_layers` ([`Cr2LayersWords`]) holds what they
//! fill; the engine reads it in `run::engine::program::cr2_layers`.

use super::{Def, Problem, Word};

/// What the `layers` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2LayersWords {}

/// The `layers` lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the `layers` lane adds; the
/// engine maps each in `run::engine::program::cr2_layers::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `layers` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
