//! `gx-scenario::dsl::ext::cr2_queries`: the `queries` lane's expectation and
//! setup words. A row is an [`ExtWord`]; the engine reads the parsed word in
//! `run::engine::ext::cr2_queries`.
//!
//! Expectations: `known @h SEAT` and `not-known @h SEAT`: the seat does or does
//! not know the object's identity (CR 701.20a, 701.20e).

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem};

/// `@h SEAT`.
fn handle_seat(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    Ok(vec![Arg::Handle(h), Arg::Seat(c.seat()?)])
}

/// Expectation words of the `queries` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "known",
        parse: handle_seat,
        help: "known @h SEAT: the seat knows the object's identity (CR 701.20a, 701.20e)",
    },
    ExtWord {
        name: "not-known",
        parse: handle_seat,
        help: "not-known @h SEAT: the seat does not know the object's identity",
    },
];

/// Setup words of the `queries` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
