//! `gx-front::lower::replace_then`: "prevent that damage" and then do
//! something by the amount prevented (CR 615.1, 615.5, 615.12).
//!
//! The event is a `Damage` of any source to you or to this permanent, the
//! body two instructions: a `ModifyEvent` `PreventDamage` of `All`, then
//! gaining that much life, milling a constant times that many cards, or
//! exiling that many cards from the top of your library. It lowers to
//! [`Repl::PreventDamageThen`](gx_ir::ability::Repl::PreventDamageThen); any
//! other amount, player or pile keeps the refusal. Gaining that much life
//! refuses by name (`shape:life for all the damage prevented at once`): damage
//! of several sources at one time is one gain, and the engine makes one for
//! each source.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::dmgtrig::by_hit;
use super::{Refusal, args, filter, kind, replace, shape};
use crate::json::Value;
use gx_ir::ability::{DamageClass, DamageThen, Repl};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};

pub(super) fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Which damage an instruction after a prevention counts (CR 615.5, 615.12).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Much {
    /// "That much": the damage there was, also when none of it can be prevented.
    There,
    /// "Prevented this way": none when it can't be prevented.
    Prevented,
}

/// Which damage `v` counts: the event's amount, or the amount the first
/// instruction (whose result is `result`) prevented.
pub(super) fn much(v: &Value, result: Option<i64>) -> Option<Much> {
    match kind(v)? {
        "EventAmount" => Some(Much::There),
        "Performed" => (result.is_some() && args(v).int() == result).then_some(Much::Prevented),
        _ => None,
    }
}

/// The constant `n` of "`n` times that many", `1` for "that many", of the damage there was.
pub(super) fn times(v: &Value) -> Option<u8> {
    let there = |v| much(v, None) == Some(Much::There);
    if there(v) {
        return Some(1);
    }
    if kind(v) != Some("Multiply") {
        return None;
    }
    let [a, b] = args(v).arr()? else {
        return None;
    };
    let (n, rest) = if kind(a) == Some("Constant") {
        (a, b)
    } else {
        (b, a)
    };
    if kind(n) != Some("Constant") || !there(rest) {
        return None;
    }
    u8::try_from(args(n).int()?).ok().filter(|&n| n > 0)
}

/// Whether `v` is the controller alone.
pub(super) fn you(v: &Value) -> bool {
    filter::player_set(v).ok() == Some(PlayerSet::One(PlayerRef::You))
}

/// The "then" of the second instruction `op`, an operation on the top of the
/// controller's library or on their life.
fn then(op: &Value, result: Option<i64>) -> Option<DamageThen> {
    let a = args(op);
    match kind(op)? {
        "GainLife" => (you(field(a, "players"))
            && much(field(a, "amount"), result) == Some(Much::Prevented))
        .then_some(DamageThen::GainLife),
        "Mill" => {
            let n = times(field(a, "amount"))?;
            you(field(a, "players")).then_some(DamageThen::Mill(n))
        }
        "Move" => {
            let take = field(a, "objects");
            let from = field(args(take), "objects");
            let ok = kind(take) == Some("Take")
                && field(args(take), "from").str() == Some("Top")
                && kind(field(args(take), "count")) == Some("EventAmount")
                && kind(from) == Some("Zone")
                && field(args(from), "scope").get("Players").is_some_and(|p| {
                    you(field(p, "players")) && field(p, "zone").str() == Some("Library")
                })
                && field(a, "destination").get("Exile").is_some()
                && field(a, "qualifiers")
                    .arr()
                    .is_some_and(<[Value]>::is_empty);
            ok.then_some(DamageThen::ExileTop)
        }
        _ => None,
    }
}

/// The replacement a `Damage` event `damage` with body `x` lowers to, if it
/// is one of the shapes above.
pub(super) fn prevent_then(damage: &Value, x: &Value) -> Option<Result<Repl, Refusal>> {
    let [first, second] = x.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    if !replace::prevents_all(replace::change(first)?)
        || field(damage, "subject").str() != Some("Recipient")
        || field(damage, "source_kind").str() != Some("Any")
        || filter::filter(field(damage, "sources")).ok()? != Filter::Any
        || kind(second) != Some("Effect")
    {
        return None;
    }
    let dk = match field(damage, "kind").str()? {
        "Any" => DamageClass::Any,
        "Combat" => DamageClass::Combat,
        "Noncombat" => DamageClass::Noncombat,
        _ => return None,
    };
    let recipients = field(damage, "recipients");
    let you_recipient = if let Some(p) = recipients.get("Players") {
        you(p).then_some(true)?
    } else {
        let o = filter::filter(recipients.get("Objects")?).ok()?;
        (o == Filter::SameObject(ObjRef::Source)).then_some(false)?
    };
    let result = field(args(first), "result").int();
    let then = then(field(args(second), "operation"), result)?;
    if !by_hit(damage, true) {
        return None;
    }
    // CR 615.5, 615.13: damage of several sources at one time is prevented once, so its
    // life is one gain. The engine gains once for each source.
    if then == DamageThen::GainLife {
        return Some(Err(shape("life for all the damage prevented at once")));
    }
    Some(Ok(Repl::PreventDamageThen {
        you: you_recipient,
        kind: dk,
        then,
    }))
}
