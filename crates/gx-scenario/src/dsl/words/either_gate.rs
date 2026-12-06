//! `gx-scenario::dsl::words::either_gate`: an activation restriction that
//! counts a union of two filters (CR 602.5b, 109.5).
//!
//! - `activate-only-if-controls-either N "FILTER" "FILTER"`: the last activated
//!   ability only while its controller controls N permanents passing the first
//!   filter or the second ("a Forest or an Island"); never paid. It is
//!   `activate-only-if-controls` whose filter has a second clause. Parsing is
//!   tooling: it allocates.

use super::ability::{FilterWords, LegWord, Owner, filter_words};
use super::{Def, Problem, Word};
use crate::dsl::{Cur, err};

/// `N "FILTER" "FILTER"` after `activate-only-if-controls-either`.
fn either(c: &mut Cur<'_>, d: &mut Def) -> Result<(), Problem> {
    let line = c.line;
    let n = u16::try_from(c.uint("a permanent count")?)
        .ok()
        .filter(|&n| n >= 1)
        .ok_or_else(|| Problem {
            line,
            msg: "activate-only-if-controls-either: a count of 1 to 65535".into(),
        })?;
    let first = filter_words(line, &c.string("a filter")?)?;
    let second = filter_words(line, &c.string("a second filter")?)?;
    let Owner::Activated(i) = d.last else {
        return err(
            line,
            "activate-only-if-controls-either follows an activated ability",
        );
    };
    if let Some(a) = d.activated.get_mut(i) {
        a.costs.push(LegWord::RequiresControl(
            n,
            FilterWords {
                alt: Some(Box::new(second)),
                ..first
            },
        ));
    }
    Ok(())
}

/// The group's words.
pub const WORDS: &[Word] = &[Word {
    name: "activate-only-if-controls-either",
    parse: either,
    help: "activate-only-if-controls-either N \"FILTER\" \"FILTER\": the last activated ability only while you control N permanents passing either filter (CR 602.5b, 109.5)",
}];
