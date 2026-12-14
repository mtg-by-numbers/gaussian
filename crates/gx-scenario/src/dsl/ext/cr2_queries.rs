//! `gx-scenario::dsl::ext::cr2_queries`: the `queries` lane's expectation and
//! setup words. A row is an [`ExtWord`]; the engine reads the parsed word in
//! `run::engine::ext::cr2_queries`.
//!
//! Expectations: `known @h SEAT` and `not-known @h SEAT`: the seat does or does
//! not know the object's identity (CR 701.20a, 701.20e); `count-named SEAT ZONE
//! "NAME" N`: the seat's cards of that name in the zone, as `count` reads the
//! zone (CR 201.2, 400.1).

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem};

/// `@h SEAT`.
fn handle_seat(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    Ok(vec![Arg::Handle(h), Arg::Seat(c.seat()?)])
}

/// `SEAT ZONE "NAME" N`.
fn count_named(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let seat = Arg::Seat(c.seat()?);
    let zone = c.zone()?;
    let name = Arg::Name(c.string("a card name")?);
    let n = c.uint("a count")?;
    Ok(vec![
        seat,
        Arg::Word(format!("{zone:?}").to_lowercase()),
        name,
        Arg::Int(i64::from(n)),
    ])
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
    ExtWord {
        name: "count-named",
        parse: count_named,
        help: "count-named SEAT ZONE \"NAME\" N: the cards of that name in the seat's zone (CR 201.2)",
    },
];

/// Setup words of the `queries` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
