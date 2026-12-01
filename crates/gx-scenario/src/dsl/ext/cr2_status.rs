//! `gx-scenario::dsl::ext::cr2_status`: the `status` lane's expectation and
//! setup words (phasing and designations). A row is an [`ExtWord`]; the
//! engine reads the parsed word in `run::engine::ext::cr2_status`.
//!
//! Expectations: `phased-out @h`, `phased-in @h`, `monarch SEAT`,
//! `designated SEAT NAME`, `not-designated SEAT NAME`. Setup: `monarch SEAT`,
//! `designate SEAT NAME`. NAME is `monarch`, `initiative` or
//! `citys-blessing`.

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem, err};

/// The designation names a seat can hold.
pub const NAMES: &[&str] = &["monarch", "initiative", "citys-blessing"];

fn handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

fn seat(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Seat(c.seat()?)])
}

/// `SEAT NAME`.
fn seat_name(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let line = c.line;
    let s = c.seat()?;
    let n = c.word("a designation (monarch, initiative, citys-blessing)")?;
    if !NAMES.contains(&n) {
        return err(line, format!("designation {n:?}: one of {NAMES:?}"));
    }
    Ok(vec![Arg::Seat(s), Arg::Word(n.to_string())])
}

/// Expectation words of the `status` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "phased-out",
        parse: handle,
        help: "phased-out @h: the permanent is phased out (CR 702.26b)",
    },
    ExtWord {
        name: "phased-in",
        parse: handle,
        help: "phased-in @h: the permanent is phased in (CR 702.26c)",
    },
    ExtWord {
        name: "monarch",
        parse: seat,
        help: "monarch SEAT: the seat is the monarch (CR 726.1)",
    },
    ExtWord {
        name: "designated",
        parse: seat_name,
        help: "designated SEAT NAME: the seat has the designation (CR 726, 727, 702.131c)",
    },
    ExtWord {
        name: "not-designated",
        parse: seat_name,
        help: "not-designated SEAT NAME: the seat lacks the designation",
    },
];

/// Setup words of the `status` lane.
pub(super) const SETUPS: &[ExtWord] = &[
    ExtWord {
        name: "monarch",
        parse: seat,
        help: "monarch SEAT: the seat starts as the monarch (CR 726.1)",
    },
    ExtWord {
        name: "designate",
        parse: seat_name,
        help: "designate SEAT NAME: the seat starts with the designation",
    },
];
