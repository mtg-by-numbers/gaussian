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
    ExtWord {
        name: "castable-turn",
        parse: handle,
        help: "castable-turn @h: the pending decision lists casting the card from its owner's graveyard by a permission granted this turn (CR 601.3)",
    },
    ExtWord {
        name: "not-castable-turn",
        parse: handle,
        help: "not-castable-turn @h: the pending decision does not list casting the card from its owner's graveyard by a permission granted this turn (CR 601.3)",
    },
    ExtWord {
        name: "castable-impulse",
        parse: handle,
        help: "castable-impulse @h: the pending decision lists casting the card from exile by the permission an impulse exile left it (CR 601.2, 601.3)",
    },
    ExtWord {
        name: "not-castable-impulse",
        parse: handle,
        help: "not-castable-impulse @h: the pending decision does not list casting the card from exile by an impulse exile's permission (CR 601.2, 601.3)",
    },
    ExtWord {
        name: "gift-promised",
        parse: handle,
        help: "gift-promised @h: the object's spell had its gift promised (CR 702.174b)",
    },
    ExtWord {
        name: "not-gift-promised",
        parse: handle,
        help: "not-gift-promised @h: the object's spell did not have its gift promised (CR 702.174b)",
    },
    ExtWord {
        name: "gifted",
        parse: gifted,
        help: "gifted @h pN: the gift was promised to that seat (CR 702.174a)",
    },
];

fn handle(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![Arg::Handle(c.handle()?)])
}

fn gifted(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let s = c.seat()?;
    Ok(vec![Arg::Handle(h), Arg::Seat(s)])
}

fn mana_value(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let n = c.int("a mana value")?;
    Ok(vec![Arg::Handle(h), Arg::Int(n)])
}

/// Setup words of the `costs` lane.
pub(super) const SETUPS: &[ExtWord] = &[];
