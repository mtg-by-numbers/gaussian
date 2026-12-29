//! `gx-scenario::dsl::words::count_reduce`: the counted reduction card-table
//! words (CR 601.2f, 118.7, 118.7a).
//!
//! `reduce-by-count battlefield "TYPES"`: this spell costs {1} less for each
//! permanent of any of the types on the battlefield, whoever controls it.
//! `reduce-by-count graveyard "TYPES"`: {1} less for each card of any of the
//! types in its caster's graveyard.
//! `reduce-if-target "FILTER" "{1}"`: this spell costs that much less to cast
//! if its first target passes the filter, "costs {3} less to cast if it targets
//! a tapped creature" (CR 601.2c, 601.2f): a `TARGETS_MATCH` record.
//!
//! `reduce-if "FILTER" K N`: the last activated ability costs N generic less
//! while one opponent controls K or more permanents passing the filter.
//!
//! Parsing is tooling: it allocates.

use super::{Def, Problem, Word};
use crate::dsl::def::TYPES;
use crate::dsl::{Cur, err, is_mana};
use gx_prog::casting::flag;

/// One counted reduction of a def (`Def::cr2_costs.reduce_by_count`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CountReduce {
    /// Card-type bits counted.
    pub types: u16,
    /// `flag` bits past `REDUCE | PER_TYPE`: where it counts.
    pub flags: u32,
    /// The mana taken off ("{1}" for a count).
    pub mana: String,
    /// With `reduce-if-target`, the filter the first target must pass.
    pub target: Option<super::ability::FilterWords>,
}

/// `"TYPES"`: card types.
fn counted(c: &mut Cur<'_>, word: &str) -> Result<u16, Problem> {
    let line = c.line;
    let s = c.string("card types")?;
    let mut types = 0u16;
    for w in s.split_whitespace() {
        let Some(i) = TYPES.iter().position(|t| *t == w) else {
            return err(line, format!("{word} card type {w:?}"));
        };
        types |= 1 << i;
    }
    if types == 0 {
        return err(line, format!("{word}: no card type"));
    }
    Ok(types)
}

pub(super) fn reduce_by_count(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let flags = match c.word("battlefield or graveyard")? {
        "battlefield" => flag::ANY_CONTROLLER,
        "graveyard" => flag::FROM_YARD,
        w => return err(line, format!("reduce-by-count zone {w:?}")),
    };
    let types = counted(c, "reduce-by-count")?;
    d.cr2_costs.reduce_by_count.push(CountReduce {
        types,
        flags,
        mana: "{1}".into(),
        ..CountReduce::default()
    });
    Ok(())
}

fn reduce_if_target(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let filter = super::ability::filter_words(line, &c.string("a filter")?)?;
    let mana = c.string("a mana reduction")?;
    if !is_mana(&mana) {
        return err(line, format!("reduce-if-target: bad mana {mana:?}"));
    }
    d.cr2_costs.reduce_by_count.push(CountReduce {
        mana,
        target: Some(filter),
        ..CountReduce::default()
    });
    Ok(())
}

/// `reduce-if "FILTER" K N` after an activated ability: its mana cost costs N
/// generic less while one opponent controls K or more permanents passing the
/// filter (CR 601.2f, 118.7): a `LegWord::ReduceIf` leg, never paid.
fn reduce_if(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let f = super::ability::filter_words(line, &c.string("a filter")?)?;
    let mut amount = |what: &str| {
        u8::try_from(c.uint(what)?)
            .ok()
            .filter(|&n| (1..=super::ability::MAX_COST as u8).contains(&n))
            .ok_or_else(|| Problem {
                line,
                msg: format!("reduce-if: {what} of 1 to 15"),
            })
    };
    let (k, n) = (amount("a count")?, amount("an amount")?);
    let super::ability::Owner::Activated(i) = d.last else {
        return err(line, "reduce-if follows an activated ability");
    };
    if let Some(a) = d.activated.get_mut(i) {
        a.costs.push(super::ability::LegWord::ReduceIf(n, k, f));
    }
    Ok(())
}

/// This group's words (`reduce-by-count` is the `cr2_costs` group's).
pub const WORDS: &[Word] = &[
    Word {
        name: "reduce-if",
        parse: reduce_if,
        help: "reduce-if \"FILTER\" K N: the last activated ability costs N generic less while one opponent controls K permanents passing FILTER (CR 601.2f, 118.7)",
    },
    Word {
        name: "reduce-if-target",
        parse: reduce_if_target,
        help: "reduce-if-target \"FILTER\" \"{1}\": this spell costs that much less to cast if its first target passes the filter (CR 601.2c, 601.2f)",
    },
];
