//! `gx-scenario::dsl::ext::cr2_tokens`: the `tokens` lane's expectation and
//! setup words. A row is an [`ExtWord`]; the engine reads the parsed word in
//! `run::engine::ext::cr2_tokens`.
//!
//! Expectations (the handle's card is found by identity, where a move or a
//! turn face down left it, as `zone` does):
//! `face-down @h`, `face-up @h` (CR 708.2), `stats @h P T` (power and
//! toughness after layers), `known-to @h SEAT`, `hidden-from @h SEAT`
//! (CR 708.5), `emblem SEAT N` (CR 114.1), `emblem-is SEAT KIND` (KIND `no-card`, `no-permanent` or
//! `no-characteristics`, CR 114.3, 114.5), `tokens SEAT N [TYPE]` (CR 111.1).
//! Setup: `hide @h` leaves a face-down permanent known to its controller
//! alone (CR 708.5); `await @h "NAME"` binds the handle to the object a token of def
//! NAME will be (CR 111.1: it exists only once created); `await-ability @h @src` binds it to an
//! ability of `@src` on the stack, so a spell can target it (CR 113.7).

use super::{Arg, Cur, ExtWord, Problem};

fn handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

fn stats(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![
        Arg::Handle(c.handle()?),
        Arg::Int(c.int("a power")?),
        Arg::Int(c.int("a toughness")?),
    ])
}

fn handle_seat(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?), Arg::Seat(c.seat()?)])
}

fn emblem(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![
        Arg::Seat(c.seat()?),
        Arg::Int(i64::from(c.uint("a count")?)),
    ])
}

fn emblem_is(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![
        Arg::Seat(c.seat()?),
        Arg::Word(
            c.word("no-card, no-permanent or no-characteristics")?
                .to_string(),
        ),
    ])
}

fn tokens(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let mut v = emblem(c)?;
    if !c.done() {
        v.push(Arg::Word(c.word("a card type")?.to_string()));
    }
    Ok(v)
}

fn await_copy(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?), Arg::Handle(c.handle()?)])
}

fn await_token(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![
        Arg::Handle(c.handle()?),
        Arg::Name(c.string("a token def name")?),
    ])
}

/// Expectation words of the `tokens` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "face-down",
        parse: handle,
        help: "face-down @h: the permanent is face down (CR 708.2)",
    },
    ExtWord {
        name: "face-up",
        parse: handle,
        help: "face-up @h: the object is not face down",
    },
    ExtWord {
        name: "stats",
        parse: stats,
        help: "stats @h P T: power and toughness after layers, wherever the card went",
    },
    ExtWord {
        name: "known-to",
        parse: handle_seat,
        help: "known-to @h SEAT: that seat may look at the object (CR 708.5)",
    },
    ExtWord {
        name: "hidden-from",
        parse: handle_seat,
        help: "hidden-from @h SEAT: that seat may not look at the object (CR 708.5)",
    },
    ExtWord {
        name: "emblem",
        parse: emblem,
        help: "emblem SEAT N: N emblems of that seat in the command zone (CR 114.1)",
    },
    ExtWord {
        name: "emblem-is",
        parse: emblem_is,
        help: "emblem-is SEAT no-card|no-permanent|no-characteristics: the seat's emblem is neither a card nor a permanent, or has no characteristics (CR 114.5, 114.3)",
    },
    ExtWord {
        name: "tokens",
        parse: tokens,
        help: "tokens SEAT N [TYPE]: N token permanents that seat controls (CR 111.1)",
    },
];

/// Setup words of the `tokens` lane.
pub(super) const SETUPS: &[ExtWord] = &[
    ExtWord {
        name: "await",
        parse: await_token,
        help: "await @h \"NAME\": bind @h to the token of def NAME once it is created; in an all-oracle scenario NAME is the token's size, \"P/T\"",
    },
    ExtWord {
        name: "await-copy",
        parse: await_copy,
        help: "await-copy @h @orig: bind @h to a token copy of @orig's card once it is created (CR 707.2)",
    },
    ExtWord {
        name: "await-spell-copy",
        parse: await_copy,
        help: "await-spell-copy @h @orig: bind @h to a copy of the spell @orig on the stack once it is there (CR 707.10)",
    },
    ExtWord {
        name: "await-ability",
        parse: await_copy,
        help: "await-ability @h @src: bind @h to the first ability of @src on the stack, once there is one no other handle names (CR 113.7)",
    },
    ExtWord {
        name: "hide",
        parse: handle,
        help: "hide @h: only its controller knows the face-down permanent (CR 708.5)",
    },
];
