//! `gx-scenario::dsl::words::alt_tap`: the alternative cost whose non-mana
//! part taps untapped permanents (CR 118.9, 601.2b, 601.2h).
//!
//! - `alt-tap "FILTER" N ["{1}"]`: the card may be cast by paying that mana
//!   and tapping `N` untapped permanents its caster controls that pass the
//!   filter, instead of its mana cost; the cast asks the question first
//!   (`choose yes`) and then one pick a tap (`choose @x`).
//!
//! `Def::cr2_costs` holds what it fills (`alt_tap`); the engine reads it in
//! `run::engine::program::cr2_costs`. Parsing is tooling: it allocates.

use super::ability::FilterWords;
use super::{Def, Problem, Word};
use crate::dsl::{Cur, Tok, err, is_mana};

/// One `alt-tap` word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AltTapWord {
    /// The permanents the caster may tap.
    pub filter: FilterWords,
    /// How many.
    pub n: u16,
    /// The mana part of the alternative cost, or empty for none.
    pub mana: String,
}

/// `"FILTER" N ["{1}"]` after `alt-tap`.
fn alt_tap(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_costs.alt_tap.is_some() {
        return err(line, "a def has at most one alt-tap");
    }
    let filter = super::ability::filter_words(line, &c.string("a filter")?)?;
    let n = c.uint("a count")?;
    if n == 0 {
        return err(line, "alt-tap: a count of at least 1");
    }
    let mana = if matches!(c.toks.get(c.i), Some(Tok::Str(_))) {
        let m = c.string("an alternative mana cost")?;
        if !is_mana(&m) {
            return err(line, format!("alt-tap: bad mana {m:?}"));
        }
        m
    } else {
        String::new()
    };
    d.cr2_costs.alt_tap = Some(AltTapWord {
        filter,
        n: n.try_into().unwrap_or(u16::MAX),
        mana,
    });
    Ok(())
}

/// `N` after `alt-life`.
fn alt_life(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    if d.cr2_costs.alt_life.is_some() {
        return err(line, "a def has at most one alt-life");
    }
    let n = c.uint("a life amount")?;
    if n == 0 {
        return err(line, "alt-life: an amount of at least 1");
    }
    d.cr2_costs.alt_life = Some(n.try_into().unwrap_or(u16::MAX));
    Ok(())
}

/// The group's words.
pub const WORDS: &[Word] = &[
    Word {
        name: "alt-tap",
        parse: alt_tap,
        help: "alt-tap \"FILTER\" N [\"{1}\"]: an alternative cost of that mana and tapping N untapped permanents you control that pass the filter (CR 118.9, 601.2b, 601.2h)",
    },
    Word {
        name: "alt-life",
        parse: alt_life,
        help: "alt-life N: the flashback cost (alt-cost) also pays N life, only when it is cast with flashback (CR 702.34a, 118.3)",
    },
];

/// The group's check after the whole `def` line: the engine pays one leg a face.
pub(crate) fn check(line: u32, d: &Def) -> Result<(), Problem> {
    let w = &d.cr2_costs;
    if w.alt_tap.is_some() && (w.kicker_sac.is_some() || w.addl_leg.is_some()) {
        return err(line, "alt-tap cannot share a def with another cost leg");
    }
    if w.alt_life.is_some() && w.alt.is_none() {
        return err(line, "alt-life needs an alt-cost to add its life to");
    }
    Ok(())
}
