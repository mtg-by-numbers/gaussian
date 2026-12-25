//! `gx-front::lower::library::top_else`: the top card of your library, looked at or revealed,
//! which you may put somewhere, and what happens to it if you do not (CR 701.20a, 701.20e,
//! 608.2c, 608.2d).
//!
//! The release writes "look at the top card of your library. If it is a F, you may put it X. If
//! you do not, Y" as three instructions: the look or reveal of a `Take` of one card, an optional
//! `PayCost` of yours whose one part is the `MoveTopCard` of an F to X, and an `If` on that
//! payment not made with Y in it. The payment is no cost: putting the card X is one pick list of
//! at most one card (CR 608.2d), and Y is where the look leaves the card not taken. The three are
//! one look:
//!
//! | Y | the look's `rest` |
//! |---|---|
//! | the card goes to your hand, the graveyard, the bottom of the library or exile | `Hand`, `Graveyard`, `BottomChosen`, `Exile` |
//! | you may put it into the graveyard, or on the bottom | `MayGraveyard`, `MayBottom` |
//!
//! X is your hand or the battlefield. An "if you do", another player's library and any other
//! step keep the refusal of the payment by its kind.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::look::{const_i64, effect_op, is_you, move_dest};
use crate::fields::consume;
use crate::json::Value;
use crate::lower::lanes::m1p_look::top_take_of;
use crate::lower::{args, kind, null};
use gx_ir::effect::Destination;
use gx_ir::library::Dest;

/// A member of `v`, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The instructions of a body.
fn list(v: &Value) -> &[Value] {
    field(v, "instructions").arr().unwrap_or(&[])
}

/// The count of a take of the top card, alone, of your library.
fn top(v: &Value) -> Option<&Value> {
    top_take_of(v).and_then(|(n, p)| (is_you(p) && const_i64(n) == Some(1)).then_some(n))
}

/// Where the move `v` of the top card puts it, as a look names its rest.
fn put(v: &Value) -> Option<&'static str> {
    let (_, "Move", m) = effect_op(v)? else {
        return None;
    };
    top(field(m, "objects"))?;
    let plain = field(m, "qualifiers").arr().is_none_or(<[Value]>::is_empty);
    let d = field(m, "destination");
    let bare = |d: &Value| {
        let arrival = d.get("arrival").unwrap_or(d);
        ["counters", "states"]
            .iter()
            .all(|k| field(arrival, k).arr().is_none_or(<[Value]>::is_empty))
    };
    if !plain {
        return None;
    }
    if d.get("OwnersHand").is_some_and(bare) {
        return Some("Hand");
    }
    if d.get("OwnersGraveyard").is_some_and(bare) {
        return Some("Graveyard");
    }
    let lib = d.get("Library").filter(|l| bare(l))?;
    consume(
        field(lib, "order"),
        "CR 401.4: one card has no order to choose or to draw at random",
    );
    matches!(
        field(lib, "position").str(),
        Some("Bottom" | "BottomRandom")
    )
    .then_some("BottomChosen")
}

/// The members of the look that the three instructions at `ins[at]` are.
pub(crate) fn read(ins: &[Value], at: usize) -> Option<Vec<(&'static str, Value)>> {
    let (_, head @ ("LookAt" | "Reveal"), h) = effect_op(ins.get(at)?)? else {
        return None;
    };
    let n = top(field(h, "objects"))?;
    if head == "LookAt" && !is_you(field(h, "player")) {
        return None;
    }
    let (Some(paid), "PayCost", pay) = effect_op(ins.get(at + 1)?)? else {
        return None;
    };
    let [part] = field(field(pay, "cost"), "parts").arr()? else {
        return None;
    };
    let act = part.get("PlayerAction")?;
    let [only] = list(field(act, "body")) else {
        return None;
    };
    let (_, "MoveTopCard", m) = effect_op(only)? else {
        return None;
    };
    let yours = matches!(pay.get("optional"), Some(Value::Bool(true)))
        && is_you(field(pay, "player"))
        && is_you(field(act, "player"))
        && kind(field(m, "actor")) == Some("One")
        && is_you(args(field(m, "actor")));
    let (to, tapped) = taken(field(m, "destination"))?;
    let iff = ins.get(at + 2).filter(|i| kind(i) == Some("If"))?;
    let cond = field(args(iff), "condition");
    let not_paid = kind(cond) == Some("Not")
        && kind(args(cond)) == Some("PaymentChosen")
        && args(args(cond)).int() == Some(paid);
    let [step] = list(field(args(iff), "then")) else {
        return None;
    };
    if !yours || !not_paid || !list(field(args(iff), "otherwise")).is_empty() {
        return None;
    }
    let rest = if kind(step) == Some("Optional") {
        let [one] = list(field(args(step), "body")) else {
            return None;
        };
        match put(one).filter(|_| is_you(field(args(step), "decider")))? {
            "Graveyard" => "MayGraveyard",
            "BottomChosen" => "MayBottom",
            _ => return None,
        }
    } else {
        put(step)?
    };
    let s = |v: &str| Value::Str(v.into());
    let shown = matches!(m.get("reveal"), Some(Value::Bool(true)));
    let mut out = vec![
        ("n", n.clone()),
        ("pick", field(m, "cards").clone()),
        ("take", Value::Int(1)),
        ("reveal", Value::Bool(shown)),
        ("to", s(to)),
        ("tapped", Value::Bool(tapped)),
        ("rest", s(rest)),
        ("permanent", Value::Bool(to == "Battlefield")),
    ];
    if head == "Reveal" {
        out.push(("reveal_all", Value::Bool(true)));
    }
    Some(out)
}

/// The place a card you may take goes: your hand, or the battlefield, where its owner, you,
/// controls it (CR 110.2a).
fn taken(d: &Value) -> Option<(&'static str, bool)> {
    if let Some((Dest::Zone(Destination::Hand), t)) = move_dest(d) {
        return Some(("Hand", t));
    }
    let b = d.get("Battlefield")?;
    let who = field(b, "controller");
    let arr = field(b, "arrival");
    let none = |k: &str| field(arr, k).arr().is_none_or(<[Value]>::is_empty);
    let you = who.str() == Some("Owner") || who.get("Player").is_some_and(is_you);
    let tapped = match arr.get("tapped") {
        None | Some(Value::Null | Value::Bool(false)) => false,
        Some(Value::Bool(true)) => true,
        Some(_) => return None,
    };
    (you && null(arr.get("controller")) && none("counters") && none("states"))
        .then_some(("Battlefield", tapped))
}
