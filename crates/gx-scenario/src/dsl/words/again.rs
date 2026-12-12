//! `gx-scenario::dsl::words::again`: the `triggers-again` card-table word, an
//! ability that makes another ability trigger an additional time (CR 603.2d).
//! The engine reads it in `run::engine::program::again`.

use super::ability::{FilterWords, filter_words};
use super::{Def, Problem, Word};
use crate::dsl::Cur;

/// The zone change an extra trigger needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CauseOn {
    /// An object enters the battlefield.
    Enters,
    /// A permanent dies.
    Dies,
    /// A permanent leaves the battlefield.
    Leaves,
}

/// One `triggers-again` word.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgainWord {
    /// What the triggering ability's source must be.
    pub sources: FilterWords,
    /// The zone change the extra trigger needs and what its object must be.
    pub cause: Option<(CauseOn, FilterWords)>,
}

/// What the `again` group's words fill in a `def`.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AgainWords {
    /// `triggers-again ...`, in order.
    pub rows: Vec<AgainWord>,
}

/// `triggers-again "SOURCES" [enters|dies|leaves "OBJECT"]` (CR 603.2d).
fn triggers_again(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let sources = filter_words(line, &c.string("a filter for the triggering source")?)?;
    let cause = match c.peek_word() {
        Some(w @ ("enters" | "dies" | "leaves")) => {
            c.word("enters, dies or leaves")?;
            let on = match w {
                "enters" => CauseOn::Enters,
                "dies" => CauseOn::Dies,
                _ => CauseOn::Leaves,
            };
            Some((
                on,
                filter_words(line, &c.string("a filter for the object")?)?,
            ))
        }
        _ => None,
    };
    d.again.rows.push(AgainWord { sources, cause });
    Ok(())
}

/// The again words.
pub const WORDS: &[Word] = &[Word {
    name: "triggers-again",
    parse: triggers_again,
    help: "triggers-again \"SOURCES\" [enters|dies|leaves \"OBJECT\"]: an ability of the sources the filter names triggers an additional time, on that zone change when one is named (CR 603.2d)",
}];
