//! `gx-scenario::dsl::words::mana`: `mana-choice C...` and
//! `spend-only-subtype "S"` (w7-mana, m1r-8; CR 106.1, 106.6, 605.1a).

use super::Word;
use super::face::colour_words;
use crate::dsl::{Cur, Def, Problem, err};

/// A def's mana words.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct ManaWords {
    /// `mana-choice C...`: `{T}`: add one mana of any one of those colours,
    /// one mana ability per colour in W U B R G order (CR 106.1, 605.1a).
    pub choice: u8,
    /// `spend-only-subtype "S"`: `{T}`: add `{W}`, spend it only to cast a
    /// spell of subtype `S` (CR 106.6, 205.3). One per def.
    pub subtype: Option<String>,
}

fn choice(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    d.mana.choice |= colour_words(c, "mana-choice")?;
    Ok(())
}

fn spend_only_subtype(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let name = c.string("a subtype name")?;
    if name.is_empty() {
        return err(line, "spend-only-subtype: a subtype name");
    }
    if d.mana.subtype.is_some() {
        return err(line, "spend-only-subtype: one per def");
    }
    d.mana.subtype = Some(name);
    Ok(())
}

/// The mana words.
pub const WORDS: &[Word] = &[
    Word {
        name: "mana-choice",
        parse: choice,
        help: "mana-choice C...: tap for one mana of one colour (CR 106.1)",
    },
    Word {
        name: "spend-only-subtype",
        parse: spend_only_subtype,
        help: "spend-only-subtype \"S\": tap for {W}, spend only on a spell of subtype S (CR 106.6)",
    },
];
