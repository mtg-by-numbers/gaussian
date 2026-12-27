//! `gx-front::lower::replace_less`: replacements that make less of an event (CR
//! 614.1a): damage minus a number or halved, which prevents nothing, and a gain
//! of life that becomes no gain or a loss of that much. Beside them a loss of life
//! made a number of times as much.
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::replace::{DamageChange, change, is_event_amount, times_constant};
use super::{args, filter, kind};
use crate::json::Value;
use gx_ir::ability::Repl;
use gx_ir::filter::{PlayerRef, PlayerSet};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// `v` as a constant from 1.
fn constant(v: &Value) -> Option<u8> {
    (kind(v) == Some("Constant"))
        .then(|| args(v).int())
        .flatten()
        .and_then(|n| u8::try_from(n).ok())
        .filter(|n| *n > 0)
}

/// The change of a `SetAmount` of the event's amount minus a constant, or of half
/// of it rounded down (CR 107.1a, 614.1a).
pub(crate) fn damage(v: &Value) -> Option<DamageChange> {
    if kind(v) == Some("Subtract") {
        let [n, by] = args(v).arr()? else { return None };
        return is_event_amount(n)
            .then(|| constant(by))
            .flatten()
            .map(DamageChange::Minus);
    }
    let a = args(v);
    (kind(v) == Some("Divide")
        && is_event_amount(field(a, "numerator"))
        && field(a, "rounding").str() == Some("Down")
        && constant(field(a, "denominator")) == Some(2))
    .then_some(DamageChange::HalfDown)
}

/// A replacement of a life gain with no gain or with a loss of the same amount by
/// the affected player (CR 119.3, 614.1a): the event is cancelled and at most a
/// loss of its amount by the same player takes its place.
pub(super) fn gain_instead(player: &Value, x: &Value) -> Option<Repl> {
    if field(player, "event").str() != Some("GainLife") {
        return None;
    }
    let players = filter::player_set(field(player, "players")).ok()?;
    let known = [
        PlayerSet::All,
        PlayerSet::Opponents(PlayerRef::You),
        PlayerSet::One(PlayerRef::You),
    ];
    if !known.contains(&players) {
        return None;
    }
    let (cancel, rest) = x.get("body")?.get("instructions")?.arr()?.split_first()?;
    if change(cancel)?.str() != Some("Cancel") {
        return None;
    }
    let lose = match rest {
        [] => false,
        [one] if kind(one) == Some("Effect") => {
            let op = field(args(one), "operation");
            let a = args(op);
            let who = field(a, "players");
            let same = kind(who) == Some("One") && kind(args(who)) == Some("EventSubject");
            if kind(op) != Some("LoseLife") || !same || !is_event_amount(field(a, "amount")) {
                return None;
            }
            true
        }
        _ => return None,
    };
    Some(Repl::GainLifeInstead { players, lose })
}

/// A loss of life made a number of times as much for the player who loses it (CR 119.3,
/// 614.1a): the event is cancelled and a loss of its amount times a constant takes its place.
pub(super) fn lose_times(player: &Value, x: &Value) -> Option<Repl> {
    if field(player, "event").str() != Some("LoseLife") {
        return None;
    }
    let players = filter::player_set(field(player, "players")).ok()?;
    let [cancel, lose] = x.get("body")?.get("instructions")?.arr()? else {
        return None;
    };
    let op = field(args(lose), "operation");
    let who = field(args(op), "players");
    let ok = change(cancel)?.str() == Some("Cancel")
        && kind(lose) == Some("Effect")
        && kind(op) == Some("LoseLife")
        && kind(who) == Some("One")
        && kind(args(who)) == Some("EventSubject");
    let factor = ok.then(|| times_constant(field(args(op), "amount")))??;
    (factor > 1).then_some(Repl::LoseLifeTimes { players, factor })
}
