//! `gx-scenario::dsl::ext::cr2_objects`: the `objects` lane's expectation and
//! setup words. A row is an [`ExtWord`]; the engine reads the parsed word in
//! `run::engine::ext::cr2_objects`.
//!
//! - `playable @h`, `not-playable @h`: whether the pending priority decision
//!   lists playing the handle's card from hand as a land (CR 116.2a, 305.1);
//!   with `up`, turning the face-down card face up (CR 116.2b, 708.7); with
//!   `suspend`, suspending the card from hand (CR 116.2f, 702.62a).
//! - `lands-played SEAT N`: the seat's lands played this turn (CR 305.2a).
//! - `now-tapped @h`, `now-untapped @h`, `now-counter @h KIND N`: a fact about the
//!   object the handle's card is now, wherever a move or a cast put it
//!   (CR 400.7: the old handle is stale, the card is found by `follow`).
//! - `stack-source N @h`: the Nth stack object from the top is an ability whose source
//!   is the object the handle's card is now (CR 113.7, 603.7e).
//! - `new-object @h`: binds `@h` to that object, so a later action names it.

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem};

fn playable_args(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let mut out = vec![Arg::Handle(c.handle()?)];
    if c.peek_word() == Some("face") {
        c.i += 1;
        out.push(Arg::Word("face".into()));
        out.push(Arg::Int(i64::from(c.uint("a face index")?)));
    } else if c.peek_word() == Some("use") {
        // `use N`: with another of the permissions that cover it (CR 601.3).
        c.i += 1;
        out.push(Arg::Word("use".into()));
        out.push(Arg::Int(i64::from(c.uint("a use")?)));
    } else if c.peek_word() == Some("up") {
        c.i += 1;
        out.push(Arg::Word("up".into()));
        // `up mana`: a cloaked card with morph turned up by its mana cost
        // (CR 701.58c).
        if c.peek_word() == Some("mana") {
            c.i += 1;
            out.push(Arg::Word("mana".into()));
        }
    } else if c.peek_word() == Some("suspend") {
        // `suspend`: suspending the card from hand (CR 116.2f, 702.62a).
        c.i += 1;
        out.push(Arg::Word("suspend".into()));
    } else if c.peek_word() == Some("foretell") {
        // `foretell`: foretelling the card from hand (CR 116.2h, 702.143a).
        c.i += 1;
        out.push(Arg::Word("foretell".into()));
    } else if let Some(w @ ("plot" | "given-plot")) = c.peek_word() {
        // `plot`: plotting the card for its plot cost (CR 116.2k, 702.170a); `given-plot`: for the one a rule
        // gives it.
        c.i += 1;
        out.push(Arg::Word(w.into()));
    } else if let Some(w @ ("unlock-left" | "unlock-right" | "end-effect")) = c.peek_word() {
        // `end-effect`: paying for the end of an effect on the object (CR 116.2c).
        // `unlock-left`, `unlock-right`: paying a Room's locked half (CR 116.2m, 709.5e).
        c.i += 1;
        out.push(Arg::Word(w.into()));
    }
    Ok(out)
}

fn handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

fn handles(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let mut out = vec![Arg::Handle(c.handle()?)];
    while !c.done() {
        out.push(Arg::Handle(c.handle()?));
    }
    Ok(out)
}

fn seat_handles(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let mut out = vec![Arg::Seat(c.seat()?)];
    while !c.done() {
        out.push(Arg::Handle(c.handle()?));
    }
    Ok(out)
}

fn seat_count(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let s = c.seat()?;
    Ok(vec![Arg::Seat(s), Arg::Int(i64::from(c.uint("a count")?))])
}

fn counter(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let k = c.word("a counter kind")?.to_string();
    Ok(vec![
        Arg::Handle(h),
        Arg::Word(k),
        Arg::Int(i64::from(c.uint("a counter number")?)),
    ])
}

fn index_handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let n = i64::from(c.uint("a depth from the top of the stack")?);
    Ok(vec![Arg::Int(n), Arg::Handle(c.handle()?)])
}

fn count(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Int(i64::from(c.uint("a stack count")?))])
}

/// Expectation words of the `objects` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "playable",
        parse: playable_args,
        help: "playable @h [face N | use N | up | suspend | foretell | plot]: the pending decision lists playing that land face from hand, turning the face-down card up, or suspending, foretelling or plotting it",
    },
    ExtWord {
        name: "not-playable",
        parse: playable_args,
        help: "not-playable @h [face N | use N | up | suspend | foretell | plot]: the pending decision does not list playing that face, turning it up, or suspending, foretelling or plotting it",
    },
    ExtWord {
        name: "graveyard-order",
        parse: seat_handles,
        help: "graveyard-order SEAT @a @b...: the seat's graveyard, top card first, starts with these cards (CR 404.2)",
    },
    ExtWord {
        name: "lands-played",
        parse: seat_count,
        help: "lands-played SEAT N: lands the seat played this turn",
    },
    ExtWord {
        name: "now-tapped",
        parse: handle,
        help: "now-tapped @h: the object the card is now is tapped",
    },
    ExtWord {
        name: "now-untapped",
        parse: handle,
        help: "now-untapped @h: the object the card is now is untapped",
    },
    ExtWord {
        name: "new-object",
        parse: handle,
        help: "new-object @h: re-aim @h at the object its card is now (CR 400.7); holds when the card is in a zone",
    },
    ExtWord {
        name: "stack-source",
        parse: index_handle,
        help: "stack-source N @h: the Nth stack object from the top (0 is the top) is an ability whose source is the object the card of @h is now (CR 113.7, 603.7e)",
    },
    ExtWord {
        name: "stack",
        parse: count,
        help: "stack N: total objects on the stack across all seats (CR 405.1)",
    },
    ExtWord {
        name: "same-move-batch",
        parse: handles,
        help: "same-move-batch @a @b...: the most recent zone move of each handle shares one event batch (CR 101.4, 400.6)",
    },
    ExtWord {
        name: "now-counter",
        parse: counter,
        help: "now-counter @h KIND N: the object the card is now has N such counters",
    },
];

/// Setup words of the `objects` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
