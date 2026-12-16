//! `gx-front::lower::lanes::put_attached`: "put an Aura or Equipment card from
//! your hand or graveyard onto the battlefield attached to this" (CR 608.2d,
//! 303.4h, 303.4i, 301.5e), a shape of #3755's `Operation::ChooseObjects`.
//!
//! | Instructions | Lowers to |
//! |---|---|
//! | `ChooseObjects { player: you, objects: cards of your hand or graveyard, count: AsManyAsCan 1 }`, then `Move { Selected, Battlefield under you, arrival states: [AttachedTo(Source)] }` | `Effect::ChooseCards { to: Some(Destination::BattlefieldAttached(Source)) }` |
//!
//! The pair is matched by `m1_t15::matched` (the hand-or-graveyard pick) and
//! lowered by its `cards`; this file holds the arrival's test ([`arrival`]) and
//! the census exemption of the `AttachedTo` state ([`only_in_arrival`]). The
//! pick is one pick list over both zones, never a yes or no first.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md).

use super::Hooks;
use crate::json::Value;
use crate::lower::{args, kind};

/// The parser kinds this lane lowers: none (the pair is `m1_t15`'s).
pub const KINDS: &[&str] = &[];

/// No hooks: `m1_t15` asks [`arrival`] and [`only_in_arrival`].
pub const HOOKS: Hooks = Hooks::NONE;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

fn blank(v: Option<&Value>) -> bool {
    v.is_none_or(|x| matches!(x, Value::Null) || x.arr().is_some_and(<[Value]>::is_empty))
}

/// Whether `dest` is a battlefield arrival under the ability controller's
/// control, untapped, whose one state is "attached to the source" and nothing
/// else about how it enters (CR 303.4h).
pub(crate) fn arrival(dest: &Value) -> bool {
    let Some(b) = dest.get("Battlefield") else {
        return false;
    };
    let a = field(b, "arrival");
    kind(field(field(b, "controller"), "Player")) == Some("AbilityController")
        && field(a, "controller").is_null()
        && blank(a.get("counters"))
        && matches!(a.get("tapped"), None | Some(Value::Null | Value::Bool(false)))
        && matches!(
            field(a, "states").arr(),
            Some([s]) if kind(field(s, "AttachedTo")) == Some("Source") && args(field(s, "AttachedTo")).is_null()
        )
}

/// Whether every `AttachedTo` state in `v` is in the `entry` of a `CreateTokens`
/// operation, which `tokens::effects` lowers (`Effect::CreateTokensAttached`),
/// or in a destination [`arrival`] takes.
pub(crate) fn only_in_arrival(v: &Value) -> bool {
    if let Some(xs) = v.arr() {
        return xs.iter().all(only_in_arrival);
    }
    if arrival(v) {
        return true;
    }
    let token_op = kind(v) == Some("CreateTokens");
    v.obj().is_none_or(|kv| {
        kv.iter().all(|(k, x)| match k.as_str() {
            "AttachedTo" => false,
            _ if token_op && k == "args" => args_only_in_token_entry(x),
            _ => only_in_arrival(x),
        })
    })
}

/// A `CreateTokens` operation's arguments: its `entry` may name the state, its
/// `tokens` may not.
fn args_only_in_token_entry(a: &Value) -> bool {
    a.obj().is_none_or(|kv| {
        kv.iter()
            .all(|(k, x)| k == "entry" || only_in_arrival(x))
    })
}
