//! `gx-scenario::dsl::ext::cr2_status`: the `status` lane's expectation and
//! setup words (phasing and designations). A row is an [`ExtWord`]; the
//! engine reads the parsed word in `run::engine::ext::cr2_status`.
//!
//! Expectations: `phased-out @h`, `phased-in @h`, `monarch SEAT`,
//! `designated SEAT NAME`, `not-designated SEAT NAME`, `monstrous @h`,
//! `not-monstrous @h`, `renowned @h`, `not-renowned @h`, `harnessed @h`, `not-harnessed @h`. Setup: `monarch SEAT`, `designate SEAT NAME`, `day-night WORD`. NAME is
//! `monarch`, `initiative` or `citys-blessing`.

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem, err};

/// The designation names a seat can hold.
pub const NAMES: &[&str] = &["monarch", "initiative", "citys-blessing", "enduring-story"];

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

/// The values of the game's day and night designation (CR 732.1).
pub const DAY_NIGHT: &[&str] = &["neither", "day", "night"];

/// `neither`, `day` or `night`.
fn day_night(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let line = c.line;
    let n = c.word("neither, day or night")?;
    if !DAY_NIGHT.contains(&n) {
        return err(line, format!("day-night {n:?}: one of {DAY_NIGHT:?}"));
    }
    Ok(vec![Arg::Word(n.to_string())])
}

/// `SEAT N`.
fn seat_num(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let s = c.seat()?;
    let n = c.int("a ring level")?;
    Ok(vec![Arg::Seat(s), Arg::Int(n)])
}

/// `SEAT "NAME"`.
fn seat_card(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let s = c.seat()?;
    Ok(vec![
        Arg::Seat(s),
        Arg::Name(c.string("a dungeon def name")?),
    ])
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
    ExtWord {
        name: "suspected",
        parse: handle,
        help: "suspected @h: the permanent has the suspected designation (CR 701.60b)",
    },
    ExtWord {
        name: "not-suspected",
        parse: handle,
        help: "not-suspected @h: the permanent does not have the suspected designation (CR 701.60a)",
    },
    ExtWord {
        name: "monstrous",
        parse: handle,
        help: "monstrous @h: the permanent has the monstrous designation (CR 701.37b)",
    },
    ExtWord {
        name: "not-monstrous",
        parse: handle,
        help: "not-monstrous @h: the permanent does not have the monstrous designation (CR 701.37a)",
    },
    ExtWord {
        name: "renowned",
        parse: handle,
        help: "renowned @h: the permanent has the renowned designation (CR 702.112b)",
    },
    ExtWord {
        name: "not-renowned",
        parse: handle,
        help: "not-renowned @h: the permanent is not renowned (CR 702.112a, 702.112b)",
    },
    ExtWord {
        name: "harnessed",
        parse: handle,
        help: "harnessed @h: the permanent has the harnessed designation (CR 701.64b)",
    },
    ExtWord {
        name: "not-harnessed",
        parse: handle,
        help: "not-harnessed @h: the permanent is not harnessed (CR 701.64a)",
    },
    ExtWord {
        name: "prepared",
        parse: handle,
        help: "prepared @h: the permanent has the prepared designation (CR 723.3a)",
    },
    ExtWord {
        name: "not-prepared",
        parse: handle,
        help: "not-prepared @h: the permanent is not prepared (CR 723.3a)",
    },
    ExtWord {
        name: "ring-bearer",
        parse: handle,
        help: "ring-bearer @h: the permanent has the Ring-bearer designation (CR 701.54a)",
    },
    ExtWord {
        name: "not-ring-bearer",
        parse: handle,
        help: "not-ring-bearer @h: the permanent does not have the Ring-bearer designation (CR 701.54b)",
    },
    ExtWord {
        name: "day-night",
        parse: day_night,
        help: "day-night neither|day|night: the game's day and night designation (CR 732.1)",
    },
    ExtWord {
        name: "venture-room",
        parse: seat_num,
        help: "venture-room SEAT N: the seat's venture marker is on room N, top down from 1; 0 is no dungeon (CR 701.49a)",
    },
    ExtWord {
        name: "venture-dungeon",
        parse: seat_card,
        help: "venture-dungeon SEAT \"NAME\": the seat's marker is in the dungeon def NAME (CR 309.2b)",
    },
    ExtWord {
        name: "dungeon-cards",
        parse: seat_num,
        help: "dungeon-cards SEAT N: the seat owns N dungeon cards in the command zone (CR 309.2b)",
    },
    ExtWord {
        name: "dungeons-completed",
        parse: seat_num,
        help: "dungeons-completed SEAT N: the seat has completed N dungeons (CR 309.7)",
    },
    ExtWord {
        name: "ring-level",
        parse: seat_num,
        help: "ring-level SEAT N: the Ring has tempted SEAT N times (CR 701.54c)",
    },
    ExtWord {
        name: "is-legendary",
        parse: handle,
        help: "is-legendary @h: the permanent has the legendary supertype in chars (CR 701.54c)",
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
    ExtWord {
        name: "day-night",
        parse: day_night,
        help: "day-night day|night: the game starts as day or night (CR 732.1)",
    },
];
