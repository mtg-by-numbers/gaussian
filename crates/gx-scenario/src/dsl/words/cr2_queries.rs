//! `gx-scenario::dsl::words::cr2_queries`: the `queries` lane's card-table words.
//! `Def::cr2_queries` ([`Cr2QueriesWords`]) holds what they fill; the engine
//! reads it in `run::engine::program::cr2_queries`.
//!
//! - `filter-hurt-by-source`: a filter for the last ability's constant pool (as
//!   `filter "WORDS"`) that passes the objects whose controller the ability's
//!   source dealt combat damage this turn (CR 120.2a, 510.2): the
//!   `DEALT_TO_CONTROLLER` atom. The M1S-7 lane's word.

use super::ability::{FilterWords, aim};
use super::{Def, Problem, Word};
use crate::dsl::{Cur, Where};

/// What the `queries` lane's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Cr2QueriesWords {}

/// The `HasKeyword` code `filter-hurt-by-source` stands in with: no keyword
/// mask is all ones, and the engine's filter encoder (`program::words`,
/// which matches `u64::MAX`) reads it as the damage-history atom.
const HURT_BY_SOURCE: u64 = u64::MAX;

/// `filter-hurt-by-source`: the filter of the last ability's pool.
fn hurt_by_source(_c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let f = FilterWords {
        wheres: vec![Where::HasKeyword(HURT_BY_SOURCE)],
        ..FilterWords::default()
    };
    match aim(d) {
        Some(a) => a.filters.push(f),
        None => d.filters.push(f),
    }
    Ok(())
}

/// The `queries` lane's card-table words.
pub const WORDS: &[Word] = &[Word {
    name: "filter-hurt-by-source",
    parse: hurt_by_source,
    help: "a pool filter: objects whose controller this ability's source dealt combat damage this turn",
}];

/// Trigger event words (`triggered WORD ...`) the `queries` lane adds; the
/// engine maps each in `run::engine::program::cr2_queries::TRIGGERS`.
pub const TRIGGERS: &[&str] = &[];

/// The `queries` lane's check after the whole `def` line.
pub(crate) fn check(_line: u32, _d: &Def) -> Result<(), Problem> {
    Ok(())
}
