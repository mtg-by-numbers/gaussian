//! `gx-front::lower::counter::picked`: a counter of no named kind (CR 122.1, 608.2d).
//!
//! | Parser | IR | CR |
//! |---|---|---|
//! | `RemoveCounters` of one counter, `kind: null`, on one object ("remove a counter from it") | `Effect::PickedCounter(Remove)` | 122.1, 608.2d |
//! | `MoveCounters` of one counter, `kind: null` | `Effect::PickedCounter(Move)` | 122.5, 608.2d |
//! | `DuplicateCounters` `One` from an object or player to itself ("choose a counter on it, put another of that kind on it") | `Effect::PickedCounter(Another)` | 122.1, 608.2d |
//! | the same with `OneOfEachKind` ("for each kind of counter on it, another") | `AddCounters` or `PutPlayerCounters` of `EachKind`, one | 122.1 |
//! | `DuplicateCounters` `OneMissing` from a battlefield set to one object | `ChoosePermanent`, then `PickedCounter(Missing)` | 122.1, 608.2d |
//!
//! | `RemoveCounters` `Count(UpTo(n) or AnyNumber)` from one object, or `AmongThem(AnyNumber)` from a set | `Effect::PickedCounters`, of the kind named or of any | 122.1, 107.1 |
//! | `MoveCounters` of `AnyNumber`, from one object or a set, to one or a set | `Effect::PickedCounters` with `to` | 122.5, 107.1 |
//! | `DistributeCounters` among any number of objects | `Effect::SharedCounters` | 608.2d |
//!
//! Refused by name: an exact number above one of kinds yet to be picked (`shape:counter removal kind`), and copies put on another object than the
//! one they are counted on (`shape:counter copies elsewhere`).

use super::{args, null, set, shape};
use crate::json::Value;
use crate::lower::{Refusal, filter, kind};
use gx_ir::effect::{
    Counter, CounterAct, CounterHolder, Effect, PickedCounter, PickedCounters, SharedCounters,
};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::value::{Cmp, Value as Num};

/// The effect of `act` on one counter, of a kind picked among those on `on`.
pub(super) fn effect(on: CounterHolder, act: CounterAct) -> Effect {
    Effect::PickedCounter(PickedCounter { on, act })
}

/// "Remove up to three counters from" one object or "any number" of them, of one kind or of any; `None` for a
/// number the text gives.
pub(super) fn some_off(
    on: &ObjSet,
    amount: &Value,
    counter: Option<Counter>,
) -> Option<Result<Effect, Refusal>> {
    let any = |k| amount.get(k).and_then(Value::str) == Some("AnyNumber");
    let up_to = amount.get("Count").and_then(|c| c.get("UpTo"));
    let one = matches!(on, ObjSet::One(_));
    let most = match up_to {
        Some(n) if one => match filter::number(n) {
            Ok(n) => Some(n),
            Err(r) => return Some(Err(r)),
        },
        None if any("Count") && one || any("AmongThem") => None,
        _ => return None,
    };
    Some(Ok(Effect::PickedCounters(Box::new(PickedCounters {
        from: on.clone(),
        to: None,
        kind: counter,
        most,
    }))))
}

/// "Remove a counter from" one object.
pub(super) fn one_off(on: &ObjSet, amount: &Value) -> Result<Effect, Refusal> {
    let n = amount.get("Count").and_then(|c| c.get("Exactly"));
    let one = match n {
        Some(n) => filter::number(n)? == Num::Fixed(1),
        None => false,
    };
    match on {
        ObjSet::One(o) if one => Ok(effect(CounterHolder::Object(*o), CounterAct::Remove)),
        _ => Err(shape("counter removal kind")),
    }
}

/// `DistributeCounters`: a number of counters shared out among any number of objects as it resolves, `required`
/// one of them (CR 608.2d). Among a fixed number of objects stays refused (`shape:shared counters`).
pub(super) fn shared(a: &Value) -> Result<Effect, Refusal> {
    let field = |k| a.get(k).unwrap_or(&Value::Null);
    if !matches!(field("any_number"), Value::Bool(true)) {
        return Err(shape("shared counters"));
    }
    let always = match field("required") {
        Value::Null => None,
        r => match set(r)? {
            ObjSet::One(o) => Some(o),
            _ => return Err(shape("shared counters")),
        },
    };
    Ok(Effect::SharedCounters(Box::new(SharedCounters {
        on: set(field("objects"))?,
        kind: super::object_kind(field("kind"))?,
        total: filter::number(field("amount"))?,
        always,
    })))
}

/// "Choose a counter on a permanent you control. Put a counter of that kind on target permanent if it doesn't
/// have one" (`DuplicateCounters` `OneMissing`, CR 608.2d): the permanent whose counter it is, then its kind.
/// `None` for any other operation.
pub(in crate::lower) fn missing(op: &Value) -> Option<Result<Vec<Effect>, Refusal>> {
    let a = args(op);
    (kind(op) == Some("DuplicateCounters")
        && a.get("copies").and_then(Value::str) == Some("OneMissing"))
    .then(|| {
        let copies = || shape("counter copies");
        let (Some(from), Some(to)) = (a.get("from").and_then(|f| f.get("On")), a.get("to")) else {
            return Err(copies());
        };
        if !null(a.get("kind")) || [from, to].iter().any(|v| kind(v) != Some("Objects")) {
            return Err(copies());
        }
        let (
            ObjSet::One(to),
            ObjSet::Zone {
                zone: Zone::Battlefield,
                players: None,
                filter,
            },
        ) = (set(args(to))?, set(args(from))?)
        else {
            return Err(copies());
        };
        let counted = Filter::Counters {
            kind: Counter::EachKind,
            cmp: Cmp::Ge,
            value: Num::Fixed(1),
        };
        let from = ObjSet::Zone {
            zone: Zone::Battlefield,
            players: None,
            filter: Filter::AllOf(vec![counted, filter]),
        };
        Ok(vec![
            Effect::ChoosePermanent(PlayerRef::You, from),
            effect(
                CounterHolder::Object(ObjRef::Picked(u8::MAX)),
                CounterAct::Missing(to),
            ),
        ])
    })
}

/// `DuplicateCounters` of one counter, or of one of each kind, of those on one object or player,
/// put on that same object or player.
pub(super) fn more(a: &Value) -> Result<Effect, Refusal> {
    let (Some(from), Some(to)) = (a.get("from").and_then(|f| f.get("On")), a.get("to")) else {
        return Err(shape("counter copies"));
    };
    if !null(a.get("kind")) {
        return Err(shape("counter copies"));
    }
    let each = match a.get("copies").and_then(Value::str) {
        Some("OneOfEachKind") => true,
        Some("One") => false,
        _ => return Err(shape("counter copies")),
    };
    let elsewhere = || shape("counter copies elsewhere");
    if kind(from) != kind(to) {
        return Err(elsewhere());
    }
    match kind(to) {
        Some("Objects") => match set(args(to))? {
            on if on != set(args(from))? => Err(elsewhere()),
            on if each => Ok(Effect::AddCounters {
                on,
                counter: Counter::EachKind,
                count: Num::Fixed(1),
            }),
            ObjSet::One(o) => Ok(effect(CounterHolder::Object(o), CounterAct::Another)),
            _ => Err(elsewhere()),
        },
        Some("Players") => match filter::player_set(args(to))? {
            players if players != filter::player_set(args(from))? => Err(elsewhere()),
            players if each => Ok(Effect::PutPlayerCounters {
                players,
                counter: Counter::EachKind,
                count: Num::Fixed(1),
            }),
            PlayerSet::One(p) => Ok(effect(CounterHolder::Player(p), CounterAct::Another)),
            _ => Err(elsewhere()),
        },
        _ => Err(shape("counter copies")),
    }
}
