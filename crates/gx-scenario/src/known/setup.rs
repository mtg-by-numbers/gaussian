//! The setup and step words of `gx-known` for a planeswalker's loyalty, a start
//! before the first main phase, and a combat damage assignment
//! ([docs/compliance.md](../../../../docs/compliance.md), "Known results").
//!
//! ```text
//! "start": "upkeep"                       // the game begins at that step of seat 0's turn
//! "setup": {"p0": {"battlefield": ["Walker"], "loyalty": {"Walker": 3}}}
//! {"op": "assign", "seat": 0, "amounts": [2, 4]}   // one amount per decision, in order
//! {"op": "order", "seat": 0, "row": 0}             // the trigger order decision (CR 603.3b)
//! ```
//!
//! `start` is a step of the turn (default `main1`); a step before the draw gives
//! no priority, so the case passes to the step it means. `loyalty` puts that
//! many loyalty counters on a permanent the setup placed (a permanent put onto
//! the battlefield by the setup did not enter, so CR 306.5b did not apply; with
//! none, CR 704.5i puts it into the graveyard). `assign` answers the combat
//! damage assignment decision (CR 510.1c) as `choose` with the amount.

use super::{Handles, Res};
use crate::dsl;
use gx_front::json::Value;
use std::fmt::Write;

/// The `turn` line (and the priority line when the step gives priority) of a case.
pub(super) fn start_lines(case: &Value, t: &mut String) -> Res<()> {
    let step = match case.get("start") {
        None => "main1",
        Some(s) => s
            .str()
            .filter(|s| dsl::STEPS.contains(s))
            .ok_or("`start` is not a step")?,
    };
    writeln!(t, "turn p1 {step}").unwrap();
    if !matches!(step, "untap" | "cleanup") {
        t.push_str("priority p1\n");
    }
    Ok(())
}

/// `loyalty`: card key to the loyalty counters it starts with, as flag text.
pub(super) fn loyalty_flags(
    setup: &Value,
    flags: &mut std::collections::BTreeMap<String, String>,
) -> Res<()> {
    for (card, n) in setup.get("loyalty").and_then(Value::obj).unwrap_or(&[]) {
        let n = n.int().filter(|n| *n >= 0);
        let f = flags.entry(card.clone()).or_default();
        if f.contains(" counter loyalty ") {
            return Err(format!("`{card}` has its loyalty given twice"));
        }
        write!(
            f,
            " counter loyalty {}",
            n.ok_or("a loyalty is not a number")?
        )
        .unwrap();
    }
    Ok(())
}

/// An `assign` step: one `choose` with an amount per entry of `amounts`.
pub(super) fn assign_lines(step: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let who = h.seat(step, "seat")?;
    let amounts = step.get("amounts").and_then(Value::arr);
    let amounts = amounts.filter(|a| !a.is_empty());
    for a in amounts.ok_or("`amounts` is not a list of amounts")? {
        let n = a.int().filter(|n| *n >= 0);
        writeln!(t, "{who} choose {}", n.ok_or("an amount is not a number")?).unwrap();
    }
    Ok(())
}

/// An `order` step: the seat answers a trigger order decision (CR 603.3b) with the row its pending trigger takes.
pub(super) fn order_line(step: &Value, h: &Handles, t: &mut String) -> Res<()> {
    let row = step.get("row").and_then(Value::int).filter(|n| *n >= 0);
    writeln!(
        t,
        "{} order {}",
        h.seat(step, "seat")?,
        row.ok_or("`row` is not a row of the pending triggers")?
    )
    .unwrap();
    Ok(())
}
