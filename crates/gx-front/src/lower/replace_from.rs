//! `gx-front::lower::replace_from`: "prevent that damage" from a source you
//! control to an opponent, and then do something by the amount prevented
//! (CR 615.1, 615.5, 615.12).
//!
//! The event is a `Damage` of a source filter (any source, a permanent or a
//! spell, of the controller's) to an opponent, the body two instructions: a
//! `ModifyEvent` `PreventDamage` of `All`, then each opponent milling that
//! many cards (a constant times) or the controller creating that many tokens
//! of one recipe. It lowers to
//! [`Repl::PreventDamageFrom`](gx_ir::ability::Repl::PreventDamageFrom); any
//! other recipient, amount or player keeps the refusal.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::dmgtrig::by_hit;
use super::replace_then::{Much, much, times};
use super::{args, field, filter, kind, replace};
use crate::json::Value;
use gx_ir::ability::{DamageClass, FromThen, Repl};
use gx_ir::filter::{PlayerRef, PlayerSet};

/// Whether `v` is the opponents of the controller.
fn opponents(v: &Value) -> bool {
    filter::player_set(v).ok() == Some(PlayerSet::Opponents(PlayerRef::You))
}

/// The "then" of the second instruction `op`.
fn then(op: &Value, result: Option<i64>) -> Option<FromThen> {
    let a = args(op);
    match kind(op)? {
        "Mill" => {
            let n = times(field(a, "amount"))?;
            opponents(field(a, "players")).then_some(FromThen::EachOpponentMills(n))
        }
        "CreateTokens" => {
            let entry = field(a, "entry");
            let plain = field(entry, "controller").is_null()
                && field(entry, "counters")
                    .arr()
                    .is_some_and(<[Value]>::is_empty)
                && field(entry, "states")
                    .arr()
                    .is_some_and(<[Value]>::is_empty)
                && matches!(field(entry, "tapped"), Value::Bool(false));
            let [made] = field(a, "tokens").arr()? else {
                return None;
            };
            let you =
                filter::player_set(field(a, "players")).ok()? == PlayerSet::One(PlayerRef::You);
            (plain && you && much(field(made, "amount"), result) == Some(Much::Prevented))
                .then_some(())?;
            let token = replace::change_token(made, PlayerRef::You).ok()?;
            Some(FromThen::Tokens(token))
        }
        _ => None,
    }
}

/// The replacement a `Damage` event `damage` with body `x` lowers to, if it
/// is one of the shapes above.
pub(super) fn prevent_from(damage: &Value, x: &Value) -> Option<Repl> {
    let [first, second] = x.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    if !replace::prevents_all(replace::change(first)?)
        || !by_hit(damage, true)
        || field(damage, "subject").str() != Some("Recipient")
        || kind(second) != Some("Effect")
        || !opponents(field(damage, "recipients").get("Players")?)
    {
        return None;
    }
    let dk = match field(damage, "kind").str()? {
        "Any" => DamageClass::Any,
        "Combat" => DamageClass::Combat,
        "Noncombat" => DamageClass::Noncombat,
        _ => return None,
    };
    let sources = replace::damage_sources(damage)?;
    let result = field(args(first), "result").int();
    let then = then(field(args(second), "operation"), result)?;
    Some(Repl::PreventDamageFrom {
        sources,
        kind: dk,
        then,
    })
}
