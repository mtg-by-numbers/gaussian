//! `gx-scenario::dsl::ext::cr2_turns`: the `turns` lane's expectation and
//! setup words. A row is an [`ExtWord`]; the engine reads the parsed word in
//! `run::engine::ext::cr2_turns`.
//!
//! `turn-choices N` (setup, after the `turn` line) writes the real choices
//! the turn already counted, so a scenario starts near the arm of the
//! fragmented-loop rule; `turn-choices N` (expect) reads the count: what the
//! setup wrote plus the turn's real choices (CR 733.3, 500.1).

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem};

/// `N`: a real-choice count, 0 to 65535.
fn count(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let line = c.line;
    match c.uint("a real-choice count")? {
        n @ 0..=65535 => Ok(vec![Arg::Int(i64::from(n))]),
        n => Err(Problem {
            line,
            msg: format!("a real-choice count is 0 to 65535, got {n}"),
        }),
    }
}

/// Expectation words of the `turns` lane.
pub(super) const EXPECTS: &[ExtWord] = &[ExtWord {
    name: "turn-choices",
    parse: count,
    help: "turn-choices N: the real choices answered this turn, as the Turn frame counts them (CR 733.3, 500.1)",
}];

/// Setup words of the `turns` lane.
pub(super) const SETUPS: &[ExtWord] = &[ExtWord {
    name: "turn-choices",
    parse: count,
    help: "turn-choices N: the turn starts with N real choices already counted, written into the Turn frame when it is pushed (CR 733.3)",
}];
