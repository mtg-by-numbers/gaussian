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
        name: "castable-as",
        parse: handle_word,
        help: "castable-as @h top|top-granted|top-rider|free|grave-TYPE|grave-limited[-free]|top-limited[-free]|hand-limited[-free] (each with -left, -right, -fused, or -other for a back face or an inset)|grave-other-N (the Nth permanent type of its other faces)|foretold|plotted, held-any, held-colour, airbent (each with -left, -right or -other too)|prepared|aftermath: the pending decision lists casting the card by the static play permission of that name, a foretold card for its foretell cost, a plotted card free, a held card with mana of any type or colour, or (prepared, naming the permanent) the copy of its prepare spell (CR 601.3, 118.9, 702.143a, 702.170d, 609.4b, 723.3c)",
    },
    ExtWord {
        name: "not-castable-as",
        parse: handle_word,
        help: "not-castable-as @h top|top-granted|top-rider|free|grave-TYPE|grave-limited[-free]|top-limited[-free]|hand-limited[-free] (each with -left, -right, -fused, or -other for a back face or an inset)|grave-other-N (the Nth permanent type of its other faces)|foretold|plotted, held-any, held-colour, airbent (each with -left, -right or -other too)|prepared: the pending decision does not list that cast (CR 601.3, 118.9, 702.143a, 702.170d, 609.4b, 723.3c)",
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

fn handle_word(c: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    let h = c.handle()?;
    let w = c.word("top, free or grave-TYPE")?;
    Ok(vec![Arg::Handle(h), Arg::Word(w.to_owned())])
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
pub(super) const SETUPS: &[ExtWord] = &[ExtWord {
    name: "autopay",
    parse: nothing,
    help: "autopay: the game runs with automatic payment, whose rule activates mana abilities itself and poses the mana window only when it does not pay (CR 601.2g, 605.3a)",
}];

fn nothing(_: &mut Cur<'_>) -> Result<Vec<Arg>, Problem> {
    Ok(vec![])
}
