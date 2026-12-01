//! `gx-scenario::dsl::ext::cr2_layouts`: the `layouts` lane's expectation and
//! setup words. A row is an [`ExtWord`]; the engine reads the parsed word in
//! `run::engine::ext::cr2_layouts`.

use super::{Arg, Cur, ExtWord, Problem};

fn mana_value(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![
        Arg::Handle(c.handle()?),
        Arg::Int(c.int("a mana value")?),
    ])
}

fn stats(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![
        Arg::Handle(c.handle()?),
        Arg::Int(c.int("a power")?),
        Arg::Int(c.int("a toughness")?),
    ])
}

/// Expectation words of the `layouts` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "stats",
        parse: stats,
        help: "stats @h P T: power and toughness of the card wherever it went (CR 400.7)",
    },
    ExtWord {
        name: "mana-value",
        parse: mana_value,
        help: "mana-value @h N: the object's mana value after layers (CR 202.3), in any zone",
    },
];

/// Setup words of the `layouts` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
