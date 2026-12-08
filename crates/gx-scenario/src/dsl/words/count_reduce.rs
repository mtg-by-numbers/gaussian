//! `gx-scenario::dsl::words::count_reduce`: the counted reduction card-table
//! words (CR 601.2f, 118.7, 118.7a).
//!
//! `reduce-by-count battlefield "TYPES"`: this spell costs {1} less for each
//! permanent of any of the types on the battlefield, whoever controls it.
//! `reduce-by-count graveyard "TYPES"`: {1} less for each card of any of the
//! types in its caster's graveyard.
//! `reduce-if-count yours|battlefield|graveyard "TYPES" N "{1}"`: this spell
//! costs that much less while its caster controls (`yours`), or the
//! battlefield holds (`battlefield`), N or more permanents of any of the
//! types, or its caster's graveyard holds (`graveyard`) N or more cards of
//! them; a single word that is no card type names a subtype instead (never
//! for `graveyard`).
//!
//! `reduce-if-count-filter "FILTER" N "{1}"`: this spell costs that much less
//! while the battlefield holds N or more permanents passing the filter, its
//! caster being "you" (a multi-clause count; `where` words such as
//! `opponent-controls` read as that seat): a filtered `AT_LEAST` record.
//!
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
    /// Card-type bits counted (0 with a subtype).
    pub types: u16,
    /// The subtype counted, when no card type is.
    pub subtype: Option<String>,
    /// `flag` bits past `REDUCE | PER_TYPE`: where it counts, and
    /// `AT_LEAST` for a condition.
    pub flags: u16,
    /// With `AT_LEAST`, the least count.
    pub at_least: u8,
    /// The mana taken off ("{1}" for a count).
    pub mana: String,
    /// With `reduce-if-target`, the filter the first target must pass.
    pub target: Option<super::ability::FilterWords>,
    /// With `reduce-if-count-filter`, the filter the counted permanents pass.
    pub counted: Option<super::ability::FilterWords>,
}

/// `"TYPES"`: card types, or one subtype name.
fn counted(c: &mut Cur<'_>, word: &str) -> Result<(u16, Option<String>), Problem> {
    let line = c.line;
    let s = c.string("card types or a subtype")?;
    let words: Vec<&str> = s.split_whitespace().collect();
    if let [one] = words.as_slice()
        && !TYPES.contains(one)
    {
        return Ok((0, Some((*one).to_owned())));
    }
    let mut types = 0u16;
    for w in words {
        let Some(i) = TYPES.iter().position(|t| *t == w) else {
            return err(line, format!("{word} card type {w:?}"));
        };
        types |= 1 << i;
    }
    if types == 0 {
        return err(line, format!("{word}: no card type"));
    }
    Ok((types, None))
}

pub(super) fn reduce_by_count(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let flags = match c.word("battlefield or graveyard")? {
        "battlefield" => flag::ANY_CONTROLLER,
        "graveyard" => flag::FROM_YARD,
        w => return err(line, format!("reduce-by-count zone {w:?}")),
    };
    let (types, subtype) = counted(c, "reduce-by-count")?;
    if subtype.is_some() {
        return err(line, "reduce-by-count: card types only");
    }
    d.cr2_costs.reduce_by_count.push(CountReduce {
        types,
        flags,
        mana: "{1}".into(),
        ..CountReduce::default()
    });
    Ok(())
}

fn reduce_if_count(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let whose = match c.word("yours or battlefield")? {
        "yours" => 0,
        "battlefield" => flag::ANY_CONTROLLER,
        "graveyard" => flag::FROM_YARD,
        w => {
            return err(
                line,
                format!("reduce-if-count {w:?}: yours, battlefield or graveyard"),
            );
        }
    };
    let (types, subtype) = counted(c, "reduce-if-count")?;
    if whose == flag::FROM_YARD && subtype.is_some() {
        return err(line, "reduce-if-count graveyard: card types only");
    }
    let n = c.uint("a least count")?;
    let Ok(at_least @ 1..) = u8::try_from(n) else {
        return err(line, "reduce-if-count: a least count of 1 to 255");
    };
    let mana = c.string("a mana reduction")?;
    if !is_mana(&mana) {
        return err(line, format!("reduce-if-count: bad mana {mana:?}"));
    }
    d.cr2_costs.reduce_by_count.push(CountReduce {
        types,
        subtype,
        flags: whose | flag::AT_LEAST,
        at_least,
        mana,
        ..CountReduce::default()
    });
    Ok(())
}

fn reduce_if_count_filter(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let counted = super::ability::filter_words(line, &c.string("a filter")?)?;
    let n = c.uint("a least count")?;
    let Ok(at_least @ 1..) = u8::try_from(n) else {
        return err(line, "reduce-if-count-filter: a least count of 1 to 255");
    };
    let mana = c.string("a mana reduction")?;
    if !is_mana(&mana) {
        return err(line, format!("reduce-if-count-filter: bad mana {mana:?}"));
    }
    d.cr2_costs.reduce_by_count.push(CountReduce {
        flags: flag::ANY_CONTROLLER | flag::AT_LEAST,
        at_least,
        mana,
        counted: Some(counted),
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
        name: "reduce-if-count",
        parse: reduce_if_count,
        help: "reduce-if-count yours|battlefield \"TYPES\" N \"{1}\": this spell costs that much less while you control (or the battlefield holds) N or more such permanents (CR 601.2f, 118.7)",
    },
    Word {
        name: "reduce-if-count-filter",
        parse: reduce_if_count_filter,
        help: "reduce-if-count-filter \"FILTER\" N \"{1}\": this spell costs that much less while the battlefield holds N or more permanents passing FILTER, you being its caster (CR 601.2f, 118.7)",
    },
    Word {
        name: "reduce-if-target",
        parse: reduce_if_target,
        help: "reduce-if-target \"FILTER\" \"{1}\": this spell costs that much less to cast if its first target passes the filter (CR 601.2c, 601.2f)",
    },
];
