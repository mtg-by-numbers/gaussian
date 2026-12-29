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

/// This group's words (`reduce-by-count` is the `cr2_costs` group's).
pub const WORDS: &[Word] = &[Word {
    name: "reduce-if-target",
    parse: reduce_if_target,
    help: "reduce-if-target \"FILTER\" \"{1}\": this spell costs that much less to cast if its first target passes the filter (CR 601.2c, 601.2f)",
}];
