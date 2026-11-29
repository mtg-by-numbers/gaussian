//! `gx-scenario::dsl::words::mana`: `mana-choice C...` (w7-mana; CR 106.1,
//! 605.1a).

use super::Word;
use super::face::colour_words;
use crate::dsl::{Cur, Def, Problem};

/// A def's mana words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ManaWords {
    /// `mana-choice C...`: `{T}`: add one mana of any one of those colours,
    /// one mana ability per colour in W U B R G order (CR 106.1, 605.1a).
    pub choice: u8,
}

fn choice(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.mana.choice |= colour_words(c, "mana-choice")?;
    Ok(())
}

/// The mana words.
pub const WORDS: &[Word] = &[Word {
    name: "mana-choice",
    parse: choice,
    help: "mana-choice C...: tap for one mana of one colour (CR 106.1)",
}];
