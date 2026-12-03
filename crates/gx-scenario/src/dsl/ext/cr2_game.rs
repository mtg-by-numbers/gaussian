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
];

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
