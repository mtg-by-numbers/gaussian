//! `gx-scenario::dsl::ext::cr2_costs`: the `costs` lane's expectation and
//! setup words. Seams stub: none yet. A row is an [`ExtWord`]; the engine
//! reads the parsed word in `run::engine::ext::cr2_costs`.

use super::{Arg, Cur, ExtWord, Problem};

/// Expectation words of the `costs` lane.
pub(super) const EXPECTS: &[ExtWord] = &[ExtWord {
    name: "mana-value",
    parse: mana_value,
    help: "mana-value @card N: the card's mana value now (CR 202.3)",
}];

fn mana_value(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let n = c.int("a mana value")?;
    Ok(vec![Arg::Handle(h), Arg::Int(n)])
}

/// Setup words of the `costs` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
