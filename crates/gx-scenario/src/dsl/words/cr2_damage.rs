//! `gx-scenario::dsl::words::cr2_damage`: the damage lane's card-table words.
//! Seams stub: no words yet.

use super::{Def, Problem, Word};

/// The damage lane's card-table words.
pub const WORDS: &[Word] = &[];

/// Trigger event words (`triggered WORD ...`) the damage lane adds.
pub const TRIGGERS: &[&str] = &[];

/// The damage lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
