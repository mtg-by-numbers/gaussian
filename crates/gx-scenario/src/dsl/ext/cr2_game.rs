//! `gx-scenario::dsl::ext::cr2_game`: the `game` lane's expectation and
//! setup words. Seams stub: none yet. A row is an [`ExtWord`]; the engine
//! reads the parsed word in `run::engine::ext::cr2_game`.

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem};

/// Expectation words of the `game` lane.
pub(super) const EXPECTS: &[ExtWord] = &[];

/// Setup words of the `game` lane.
pub(super) const SETUPS: &[ExtWord] = &[
    ExtWord {
        name: "shield",
        parse: shield,
        help: "shield SEAT all|N [once]: a prevention shield on a seat's damage, ending at its first use when once (CR 615.7, 615.8)",
    },
    ExtWord {
        name: "regen",
        parse: regen,
        help: "regen @obj: a regeneration shield on a permanent: its next destruction is replaced (CR 701.19a)",
    },
    ExtWord {
        name: "sideboard",
        parse: sideboard,
        help: "sideboard SEAT \"Name\" [N]: N copies (default 1) of a card in the seat's sideboard, read by the deck check only (CR 100.4, 903.5f)",
    },
    ExtWord {
        name: "copy-limit",
        parse: copy_limit,
        help: "copy-limit \"Name\" any|N: the card's own text lets a deck hold any number, or up to N, of cards with its name, read by the deck check only (CR 100.2a, 113.6n)",
    },
    ExtWord {
        name: "commander-copy-limit",
        parse: commander_copy_limit,
        help: "commander-copy-limit \"Name\" KIND... any|N: as a deck's commander, the card lets the deck hold any number, or up to N, of each card of every KIND (creature, planeswalker, legendary, basic), read by the deck check only (CR 903.5e)",
    },
];

/// The kind words `commander-copy-limit` reads, before its limit.
pub(crate) const LIMIT_KINDS: &[&str] = &["creature", "planeswalker", "legendary", "basic"];

/// `any` or a copy count from 1 to 255.
fn limit(c: &mut Cur<'_>) -> Result<Arg, Problem> {
    if c.peek_word() == Some("any") {
        c.i += 1;
        return Ok(Arg::Word("any".into()));
    }
    let line = c.line;
    match c.uint("any or a copy count")? {
        n @ 1..=255 => Ok(Arg::Int(i64::from(n))),
        n => Err(Problem {
            line,
            msg: format!("a copy limit is 1 to 255, got {n}"),
        }),
    }
}

/// `"Name" any|N`: the card name and its own copy limit.
fn copy_limit(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let name = Arg::Name(c.string("a card name")?);
    Ok(vec![name, limit(c)?])
}

/// `"Name" KIND... any|N`: the commander's name, the kinds its ability names
/// (at least one) and the copy limit it gives them.
fn commander_copy_limit(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let mut args = vec![Arg::Name(c.string("a card name")?)];
    while let Some(w) = c.peek_word().filter(|w| LIMIT_KINDS.contains(w)) {
        c.i += 1;
        args.push(Arg::Word(w.into()));
    }
    if args.len() == 1 {
        return Err(Problem {
            line: c.line,
            msg: format!("expected a kind ({})", LIMIT_KINDS.join(", ")),
        });
    }
    args.push(limit(c)?);
    Ok(args)
}

/// `SEAT "Name" [N]`: the seat, the card name and the copies.
fn sideboard(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let mut args = vec![Arg::Seat(c.seat()?), Arg::Name(c.string("a card name")?)];
    if !c.done() {
        args.push(Arg::Int(i64::from(c.uint("a copy count")?)));
    }
    Ok(args)
}

/// `SEAT all|N [once]`: the seat, the amount (`all` is the word, N an int) and `once`.
fn shield(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let mut args = vec![Arg::Seat(c.seat()?)];
    if c.peek_word() == Some("all") {
        c.i += 1;
        args.push(Arg::Word("all".into()));
    } else {
        args.push(Arg::Int(i64::from(c.uint("a shield amount or all")?)));
    }
    if c.peek_word() == Some("once") {
        c.i += 1;
        args.push(Arg::Word("once".into()));
    }
    Ok(args)
}

/// `@obj`: the permanent to give a regeneration shield (CR 701.19a).
fn regen(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}
