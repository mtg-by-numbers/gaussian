//! `gx-scenario::dsl::words::cr2_keywords`: the `keywords` lane's card-table words.
//!
//! `scales KIND TIMES`: the spell doubles or triples one quantity of its target
//! (CR 701.10, 701.11). KIND is `power`, `toughness`, `pt` (a creature's size,
//! as a continuous effect), `counters` (the +1/+1 counters on a permanent) or
//! `poison` (a player's poison counters); TIMES is `double` or `triple`. The
//! engine reads it in `run::engine::program::cr2_keywords`, which writes the
//! spell's routine.

use super::{Def, Problem, Word};
use crate::dsl::{Cur, err};

/// `scales`' KIND codes.
pub mod kind {
    /// A creature's power.
    pub const POWER: u8 = 0;
    /// A creature's toughness.
    pub const TOUGHNESS: u8 = 1;
    /// A creature's power and toughness.
    pub const PT: u8 = 2;
    /// The +1/+1 counters on a permanent.
    pub const COUNTERS: u8 = 3;
    /// A player's poison counters.
    pub const POISON: u8 = 4;
}

/// One `scales` word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    /// A [`kind`] code.
    pub kind: u8,
    /// 2 (double) or 3 (triple).
    pub times: u8,
}

/// What the `keywords` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2KeywordsWords {
    /// Its `scales` words, in order.
    pub scales: Vec<Scale>,
}

fn scales(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let k = c.word("power, toughness, pt, counters or poison")?;
    let kind = match k {
        "power" => kind::POWER,
        "toughness" => kind::TOUGHNESS,
        "pt" => kind::PT,
        "counters" => kind::COUNTERS,
        "poison" => kind::POISON,
        k => return err(c.line, format!("scales kind {k:?}")),
    };
    let times = match c.word("double or triple")? {
        "double" => 2,
        "triple" => 3,
        w => return err(c.line, format!("scales {w:?}")),
    };
    d.cr2_keywords.scales.push(Scale { kind, times });
    Ok(())
}

/// The `keywords` lane's card-table words.
pub const WORDS: &[Word] = &[Word {
    name: "scales",
    parse: scales,
    help: "scales power|toughness|pt|counters|poison double|triple: its target's quantity (CR 701.10, 701.11)",
}];

/// Trigger event words (`triggered WORD ...`) the `keywords` lane adds; the
/// engine maps each in `run::engine::program::cr2_keywords::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `keywords` lane's check after the whole `def` line.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    if d.cr2_keywords.scales.len() > 1 {
        return err(line, "a def has at most one scales word");
    }
    if !d.cr2_keywords.scales.is_empty() && (d.does.is_some() || !d.effects.list.is_empty()) {
        return err(line, "scales writes the routine: no does or effect word");
    }
    Ok(())
}
