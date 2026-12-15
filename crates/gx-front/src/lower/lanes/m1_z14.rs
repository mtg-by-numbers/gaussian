//! `gx-front::lower::lanes::m1_z14`: the M1Z-14 lane's lowering. A player's
//! declaration of attackers, counted (CR 508.1, 508.3a, 508.3d): a trigger on
//! you attacking with two or more creatures, on another player doing so, or on
//! you attacking with one or more Elves. The
//! release spells it `Batch { count, event: Attack { attackers, by, defenders:
//! Any }, per: Whole, including: null }` with `by` set; it lowers to
//! [`TriggerEvent::AttacksWith`] with `min` the count (1 when the count is
//! null, "one or more"). A count other than at least a constant, any other
//! defender, `per` or `including`, refuses by shape; a batch whose `by` is
//! null (any player's creatures) is not this lane's and keeps today's
//! lowering.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::TriggerEvent;

/// The parser kinds this lane lowers (joined to `lower::lowered`): none new.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: the counted attack declaration.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(event),
    ..Hooks::NONE
};

/// The member `k` of object `v`, null when absent.
fn at<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The least number of attackers: null is "one or more", else
/// `["GreaterOrEqual", Constant n]` with `n` from 1 to 255.
fn min(count: &Value) -> Result<u8, Refusal> {
    if count.is_null() {
        return Ok(1);
    }
    let pair = count.arr().unwrap_or(&[]);
    let n = match pair {
        [cmp, n] if cmp.str() == Some("GreaterOrEqual") && kind(n) == Some("Constant") => {
            args(n).int()
        }
        _ => None,
    };
    n.and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n >= 1)
        .ok_or_else(|| shape("attacks with count"))
}

/// `{"Batch":{...}}` around an `Attack` whose `by` is set: this lane's event.
fn event(v: &Value) -> Answer<TriggerEvent> {
    let b = v.get("Batch")?;
    let a = at(b, "event").get("Attack")?;
    if at(a, "by").is_null()
        || super::m1p_combat::single_defender_batch(b).is_some()
        || super::m1p_combat::per_player(b)
    {
        return None;
    }
    Some(attacks_with(b, a))
}

/// The counted declaration (CR 508.1, 508.3a): who attacks, what each counted
/// attacker is, and how many at least.
fn attacks_with(b: &Value, a: &Value) -> Result<TriggerEvent, Refusal> {
    if at(b, "per").str() != Some("Whole") || !at(b, "including").is_null() {
        return Err(shape("attacks with batch"));
    }
    if at(a, "defenders").str() != Some("Any") {
        return Err(shape("attacks with defenders"));
    }
    Ok(TriggerEvent::AttacksWith {
        players: player_set(at(a, "by"))?,
        attackers: filter(at(a, "attackers"))?,
        min: min(at(b, "count"))?,
    })
}
