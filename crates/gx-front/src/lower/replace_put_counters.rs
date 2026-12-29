//! `gx-front::lower::replace_put_counters`: another number of counters put on a
//! permanent or a player than would be put (CR 122.1, 122.6, 614.1a).
//!
//! | `ReplacementEvent::Counters` with one `ModifyEvent` `SetAmount` | Lowers to |
//! |---|---|
//! | `Add(EventAmount, Constant n)` | [`CounterChange::Plus`] |
//! | `Subtract(EventAmount, Constant 1)` | [`CounterChange::Minus`] |
//! | `Multiply(Constant n, EventAmount)` | [`CounterChange::Times`] |
//! | `Divide(EventAmount, Constant 2)`, rounded down | [`CounterChange::HalfDown`] |
//!
//! `players` beside or in place of `objects` are the players who get the counters.
//! `effect_only` hears only what an effect puts (CR 614.16). Refused by name: any
//! other number (`shape:replaced counter number`).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, counter, filter, kind, shape};
use crate::json::Value;
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet};
use gx_ir::put_counters::{CounterChange, PutCounters, Putter};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The replacement of event `ev` (a `Counters`) by the body of `x`.
pub(super) fn repl(ev: &Value, x: &Value) -> Result<PutCounters, Refusal> {
    let players = match field(ev, "players") {
        Value::Null => None,
        p => Some(filter::player_set(p)?),
    };
    let Value::Bool(by_effect) = field(ev, "effect_only") else {
        return Err(shape("replaced counters of an effect"));
    };
    let named = match field(ev, "kind") {
        Value::Null => None,
        k => Some(counter::object_kind(k)?),
    };
    Ok(PutCounters {
        kind: named,
        objects: objects(field(ev, "objects"))?,
        players,
        by_effect: *by_effect,
        by: putter(field(ev, "by"))?,
        change: change(x)?,
    })
}

/// The permanents the counters are put on: this one, those of a filter over
/// the battlefield, or none ("no object").
fn objects(v: &Value) -> Result<Option<Filter>, Refusal> {
    if kind(v) == Some("Not") && kind(args(v)) == Some("Any") {
        return Ok(None);
    }
    if kind(v) == Some("SameObject") && kind(args(v)) == Some("Source") {
        return Ok(Some(Filter::SameObject(ObjRef::Source)));
    }
    let zone = args(args(v));
    let whole = kind(v) == Some("InSet")
        && kind(args(v)) == Some("Zone")
        && field(zone, "kind").str() == Some("Permanent")
        && field(field(zone, "scope"), "Shared").str() == Some("Battlefield");
    if !whole {
        return Err(shape("replaced counters objects"));
    }
    filter::filter(field(zone, "filter")).map(Some)
}

fn putter(v: &Value) -> Result<Putter, Refusal> {
    if matches!(v, Value::Null) {
        return Ok(Putter::Any);
    }
    match filter::player_set(v)? {
        PlayerSet::One(PlayerRef::You) => Ok(Putter::You),
        PlayerSet::Opponents(PlayerRef::You) => Ok(Putter::Opponent),
        _ => Err(shape("replaced counters player")),
    }
}

/// The one change of the event's amount in the body of `x`.
fn change(x: &Value) -> Result<CounterChange, Refusal> {
    let bad = || shape("replaced counter number");
    let [one] = field(field(x, "body"), "instructions").arr().unwrap_or(&[]) else {
        return Err(bad());
    };
    let op = field(args(one), "operation");
    if kind(one) != Some("Effect") || kind(op) != Some("ModifyEvent") {
        return Err(bad());
    }
    let to = field(field(args(op), "change"), "SetAmount");
    let event = |v: &Value| kind(v) == Some("EventAmount");
    let fixed = |v: &Value| {
        (kind(v) == Some("Constant"))
            .then(|| args(v).int().and_then(|n| u8::try_from(n).ok()))
            .flatten()
            .filter(|n| *n > 0)
    };
    // A number on either side of the event's own.
    let pair = || match args(to).arr() {
        Some([a, b]) if event(a) => fixed(b),
        Some([a, b]) if event(b) => fixed(a),
        _ => None,
    };
    let got = match kind(to) {
        Some("Add") => pair().map(CounterChange::Plus),
        Some("Multiply") => pair().map(CounterChange::Times),
        Some("Subtract") => match args(to).arr() {
            Some([a, b]) if event(a) => fixed(b).map(CounterChange::Minus),
            _ => None,
        },
        Some("Divide") => {
            let half = args(to);
            (event(field(half, "numerator"))
                && fixed(field(half, "denominator")) == Some(2)
                && field(half, "rounding").str() == Some("Down"))
            .then_some(CounterChange::HalfDown)
        }
        _ => None,
    };
    got.ok_or_else(bad)
}
