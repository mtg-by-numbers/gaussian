//! `gx-scenario::dsl::ext::cr2_game`: the `game` lane's expectation and
//! setup words. Seams stub: none yet. A row is an [`ExtWord`]; the engine
//! reads the parsed word in `run::engine::ext::cr2_game`.

use super::ExtWord;
use crate::dsl::{Arg, Cur, Problem};

/// Expectation words of the `game` lane.
pub(super) const EXPECTS: &[ExtWord] = &[];

/// Setup words of the `game` lane.
pub(super) const SETUPS: &[ExtWord] = &[ExtWord {
    name: "shield",
    parse: shield,
    help: "shield SEAT all|N [once]: a prevention shield on a seat's damage, ending at its first use when once (CR 615.7, 615.8)",
}];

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
