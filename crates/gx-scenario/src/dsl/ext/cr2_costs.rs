//! `gx-scenario::dsl::ext::cr2_costs`: the `costs` lane's expectation and
//! setup words. Seams stub: none yet. A row is an [`ExtWord`]; the engine
//! reads the parsed word in `run::engine::ext::cr2_costs`.

use super::{Arg, Cur, ExtWord, Problem};

/// Expectation words of the `costs` lane.
pub(super) const EXPECTS: &[ExtWord] = &[
    ExtWord {
        name: "mana-value",
        parse: mana_value,
        help: "mana-value @card N: the card's mana value now (CR 202.3)",
    },
    ExtWord {
        name: "castable-yard",
        parse: handle,
        help: "castable-yard @h: the pending decision lists casting the card from its owner's graveyard at its own cost (CR 601.3)",
    },
    ExtWord {
        name: "not-castable-yard",
        parse: handle,
        help: "not-castable-yard @h: the pending decision does not list casting the card from its owner's graveyard (CR 601.3)",
    },
];

fn handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

fn mana_value(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let n = c.int("a mana value")?;
    Ok(vec![Arg::Handle(h), Arg::Int(n)])
}

/// Setup words of the `costs` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
