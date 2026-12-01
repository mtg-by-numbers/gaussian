//! `gx-scenario::dsl::ext::cr2_layouts`: the `layouts` lane's expectation and
//! setup words. A row is an [`ExtWord`]; the engine reads the parsed word in
//! `run::engine::ext::cr2_layouts`.

use super::{Arg, Cur, ExtWord, Problem};

fn stats(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![
        Arg::Handle(c.handle()?),
        Arg::Int(c.int("a power")?),
        Arg::Int(c.int("a toughness")?),
    ])
}

fn handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

/// Expectation words of the `layouts` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "card-stats",
        parse: stats,
        help: "card-stats @h P T: power and toughness of the card wherever it went (CR 400.7)",
    },
    ExtWord {
        name: "back-face-up",
        parse: handle,
        help: "back-face-up @h: the card's object has its back face up (CR 712.11a)",
    },
    ExtWord {
        name: "front-face-up",
        parse: handle,
        help: "front-face-up @h: the card's object has its front face up (CR 712.6a)",
    },
];

/// Setup words of the `layouts` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
