//! `gx-front::lower::opening`: what a player may do with a card in their opening hand (CR 103.6).
//!
//! | `Ability::OpeningHand` body | IR | CR |
//! |---|---|---|
//! | `Optional { BeginOnBattlefield, entering normally }` | `TriggerEvent::OpeningHand { reveal: false }`, no body | 103.6a |
//! | `PayCost` of revealing this card, then `If PaymentChosen` | `TriggerEvent::OpeningHand { reveal: true }`, the `then` as its body | 103.6b |
//!
//! Any other shape (with a counter, only for a player who is not the starting player, an action
//! during the mulligans) refuses by name. Which bodies the engine can run off the stack is the
//! compiler's to say (`gx-compile::layout::trigger`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::ability::{announcement, body};
use super::{Refusal, args, kind};
use crate::json::Value;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::Body;

/// `Ability::OpeningHand` (the payload `x`).
pub(super) fn ability(x: &Value) -> Result<Ability, Refusal> {
    let other = || Refusal::from("Ability::OpeningHand");
    if !announcement(x.get("announcement"))?.is_empty() {
        return Err(other());
    }
    let ins = instructions(x).ok_or_else(other)?;
    if begins(ins).is_some() {
        return Ok(Ability::Triggered {
            event: TriggerEvent::OpeningHand { reveal: false },
            body: Body::default(),
        });
    }
    let then = revealed(ins).ok_or_else(other)?;
    Ok(Ability::Triggered {
        event: TriggerEvent::OpeningHand { reveal: true },
        body: body(Some(then), Vec::new())?,
    })
}

/// The instructions of `x`'s body.
fn instructions(x: &Value) -> Option<&[Value]> {
    x.get("body")?.get("instructions")?.arr()
}

/// The operation of an `Effect` instruction: its kind and payload, and its result's number.
fn operation(ins: &Value) -> Option<(&str, &Value, Option<i64>)> {
    let op = (kind(ins) == Some("Effect")).then(|| args(ins).get("operation"))??;
    let result = args(ins).get("result").and_then(Value::int);
    Some((kind(op)?, args(op), result))
}

/// Whether `p` is the player who has the card in hand.
fn holder(p: Option<&Value>) -> Option<()> {
    (kind(p?) == Some("AbilityController")).then_some(())
}

/// The card may be on the battlefield as the game begins (CR 103.6a).
fn begins(ins: &[Value]) -> Option<()> {
    let [may] = ins else { return None };
    let o = (kind(may) == Some("Optional")).then(|| args(may))?;
    holder(o.get("decider"))?;
    let [one] = instructions(o)? else { return None };
    let (k, a, _) = operation(one)?;
    let actor = a.get("actor")?;
    if k != "BeginOnBattlefield" || kind(actor) != Some("One") {
        return None;
    }
    holder(Some(args(actor)))?;
    let flags = a.get("flags")?;
    let [flag] = (kind(flags) == Some("List")).then(|| args(flags).arr())?? else {
        return None;
    };
    let t = (kind(flag) == Some("Term")).then(|| args(flag))?;
    let is = |k: &str, want: &str| t.get(k).and_then(Value::str) == Some(want);
    let plain = t.get("operands")?.arr()?.is_empty();
    (is("family", "EnterFlag") && is("form", "EntersNormally") && plain).then_some(())
}

/// The card may be revealed from the opening hand (CR 103.6b): what follows when it is.
fn revealed(ins: &[Value]) -> Option<&Value> {
    let [pay, then] = ins else { return None };
    let (k, a, result) = operation(pay)?;
    if k != "PayCost" || a.get("optional") != Some(&Value::Bool(true)) {
        return None;
    }
    holder(a.get("player"))?;
    let [part] = a.get("cost")?.get("parts")?.arr()? else {
        return None;
    };
    let act = part.get("PlayerAction")?;
    holder(act.get("player"))?;
    let [show] = instructions(act)? else {
        return None;
    };
    let (k, r, _) = operation(show)?;
    let of = r.get("objects")?;
    let this = kind(of) == Some("One") && kind(args(of)) == Some("Source");
    if k != "Reveal" || !this || kind(then) != Some("If") {
        return None;
    }
    let (cond, t) = (args(then).get("condition")?, args(then));
    let paid = kind(cond) == Some("PaymentChosen") && args(cond).int() == result;
    let none = t.get("otherwise")?.get("instructions")?.arr()?.is_empty();
    (paid && none).then(|| t.get("then"))?
}
