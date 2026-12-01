//! `gx-scenario::dsl::ext::cr2_pwbattle`: the `pwbattle` lane's expectation and
//! setup words. Seams stub: none yet. A row is an [`ExtWord`]; the engine
//! reads the parsed word in `run::engine::ext::cr2_pwbattle`.

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem};

fn handle_seat(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let s = c.seat()?;
    Ok(vec![Arg::Handle(h), Arg::Seat(s)])
}

fn handle_only(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

/// Expectation words of the `pwbattle` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "protector",
        parse: handle_seat,
        help: "protector @h SEAT: the battle's stored protector is SEAT (CR 310.9)",
    },
    ExtWord {
        name: "no-protector",
        parse: handle_only,
        help: "no-protector @h: the battle has no stored protector (CR 310.11)",
    },
];

/// Setup words of the `pwbattle` lane.
pub(super) const SETUPS: &[ExtWord] = &[
    ExtWord {
        name: "protector",
        parse: handle_seat,
        help: "protector @h SEAT: sets the battle's stored protector to SEAT (CR 310.9)",
    },
    ExtWord {
        name: "no-protector",
        parse: handle_only,
        help: "no-protector @h: clears the battle's stored protector (CR 310.11)",
    },
];
