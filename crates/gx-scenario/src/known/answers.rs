//! The `answers` of a step of `gx-known`, and the choice a case leaves
//! unanswered ([docs/compliance.md](../../../../docs/compliance.md), "Known results").
//!
//! ```text
//! {"op": "resolve", "answers": [{"seat": 1, "kind": "choose", "pick": ["A"]}, {"pick": ["yes"]}]}
//! ```
//!
//! A `cast`, `activate`, `play` or `resolve` step may carry `answers`: each is
//! one `choose` action, said after the step's own lines, in order. `seat` is
//! the seat that answers (default: the seat that acted last); `kind` is the
//! source's name for the choice and is not read; `pick` is exactly one item,
//! a card of the case or a word. An answer the engine does not offer is a
//! difference. A choice the case does not answer is no verdict on the engine:
//! [`unanswered`] names it and the case is refused.

use super::{Handles, Res, only_keys};
use crate::dsl::{Lined, Problem, Step, Verb};
use gx_front::json::Value;
use std::fmt::Write;

/// The `choose` lines of a step's `answers`; `acting` is the seat that acted last (`pN`).
pub(super) fn lines(step: &Value, h: &Handles, acting: &str, t: &mut String) -> Res<()> {
    let Some(answers) = step.get("answers") else {
        return Ok(());
    };
    for a in answers.arr().ok_or("`answers` is not a list")? {
        only_keys(a, &["seat", "kind", "pick"], "an answer")?;
        let who = if a.get("seat").is_some() {
            h.seat(a, "seat")?
        } else {
            acting.to_string()
        };
        let pick = a.get("pick").and_then(Value::arr);
        let [pick] = pick.ok_or("an answer has no `pick` list")? else {
            return Err("an answer picks other than one item".into());
        };
        let pick = pick.str().ok_or("a pick is not a word")?;
        writeln!(t, "{who} choose {}", what(h, pick)?).unwrap();
    }
    Ok(())
}

/// What an answer says: a card of the case by its handle, else a word.
pub(super) fn what(h: &Handles, pick: &str) -> Res<String> {
    let word = !pick.is_empty()
        && pick
            .chars()
            .all(|c| c.is_alphanumeric() || c == '-' || c == ' ');
    match h.get(pick) {
        Ok(handle) => Ok(handle),
        Err(_) if word => Ok(pick.to_string()),
        Err(e) => Err(e),
    }
}

/// The seat of a step, as `pN`, when it names one.
pub(super) fn seat_of(step: &Value, h: &Handles) -> Option<String> {
    h.seat(step, "seat").ok()
}

/// Names the choice a run met and the case did not answer, from the first
/// problem's text: a decision left open at the end, a `pass-to` over one, or
/// an action other than `choose` at a decision that is not priority.
pub(super) fn unanswered(msg: &str) -> Option<String> {
    let named = |kind: &str| format!("the case gives no answer to the open {kind} decision");
    if let Some(rest) = msg.strip_prefix("ends with an open ") {
        return Some(named(rest.split(" decision").next()?));
    }
    let refused = msg.split("action refused: ").nth(1)?;
    if let Some(rest) = refused.strip_prefix("pass-to met a ") {
        return Some(named(rest.split(" decision").next()?));
    }
    let (verb, rest) = refused.split_once(" is not legal at this ")?;
    let kind = rest.strip_suffix(" decision")?;
    if verb == "Choose" || kind == "Priority" || verb.contains(' ') {
        return None;
    }
    Some(named(kind))
}

/// When another seat tried to act (`pN acts but pM decides`) with a verb other
/// than `choose` while a non-priority decision `open` was pending, names that
/// open decision; a priority mismatch (`open == None`) or a `choose` stays a
/// difference.
pub(super) fn unanswered_seat(
    p: &Problem,
    steps: &[Lined<Step>],
    open: Option<&str>,
) -> Option<String> {
    let open = open?;
    let refused = p.msg.split("action refused: ").nth(1)?;
    if !refused.contains(" acts but ") || !refused.ends_with(" decides") {
        return None;
    }
    let act = steps.iter().find_map(|s| match &s.item {
        Step::Act(a) if s.line == p.line => Some(a),
        _ => None,
    })?;
    if act.verb == Verb::Choose {
        return None;
    }
    Some(format!(
        "the case gives no answer to the open {open} decision"
    ))
}
