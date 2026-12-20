//! `gx-front::lower::lanes::m1_t13`: the M1T-13 lane's lowering. A trigger on
//! a permanent being tapped for colourless mana (CR 106.12a, 605.1b, 605.4a):
//! `EventSpec::TappedForManaOf` whose `mana` term is `ManaProduceC` lowers to
//! [`TriggerEvent::TappedForMana`]. The lane keeps its lowering in this one
//! file (SEAM-M1); every other shape falls through to the shared lowering.

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::filter::{filter, player_set};
use crate::lower::{Refusal, shape};
use gx_ir::ability::TriggerEvent;
use gx_ir::effect::Mana;

/// The parser kinds this lane lowers (joined to `lower::lowered`): the event,
/// and the mana term its `mana` slot reads.
pub const KINDS: &[&str] = &[
    "EventSpec::TappedForManaOf",
    "ObjectEvent::TappedForMana",
    "Operand::Term[ManaProduce/ManaProduceC]",
];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    trigger_event: Some(event),
    ..Hooks::NONE
};

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// The mana type the `mana` operand names: `ManaProduceC` alone is the
/// colourless shape this lane lowers (CR 106.1b). A term of any other family
/// or form — `ManaProduce` of a colour, of any type — is a later shape, never
/// an approximation of this one.
fn produced(m: &Value) -> Result<Mana, Refusal> {
    let a = crate::lower::args(m);
    let term = crate::lower::kind(m) == Some("Term")
        && field(a, "family").str() == Some("ManaProduce")
        && field(a, "form").str() == Some("ManaProduceC");
    if !term {
        return Err(shape("tapped for mana kind"));
    }
    Ok(Mana::C)
}

/// `{"TappedForManaOf":{"by":...,"mana":...,"objects":...}}` (CR 106.12a):
/// the tapper's set, the permanent's filter and the mana type produced.
fn tapped_for_mana(a: &Value) -> Result<TriggerEvent, Refusal> {
    Ok(TriggerEvent::TappedForMana {
        by: player_set(field(a, "by"))?,
        objects: filter(field(a, "objects"))?,
        produced: produced(field(a, "mana"))?,
    })
}

/// Whether `v` is the object event "tapped for mana" (CR 106.12a).
fn any_tap(v: &Value) -> Option<&Value> {
    match v.obj() {
        Some([(k, a)]) if k == "Object" && field(a, "event").str() == Some("TappedForMana") => {
            Some(a)
        }
        _ => None,
    }
}

/// "Whenever a land is tapped for mana" (CR 106.12a, 605.1b): every player's
/// tap of a permanent passing `objects`, any mana type (`Mana::Any`).
fn tapped_any(a: &Value) -> Result<TriggerEvent, Refusal> {
    Ok(TriggerEvent::TappedForMana {
        by: gx_ir::filter::PlayerSet::All,
        objects: filter(field(a, "objects"))?,
        produced: Mana::Any,
    })
}

/// `lower` of `x`, the body of a trigger on `ev`, with "its controller" read as
/// "you" when `ev` is [`tapped_any`] (CR 106.12a, 605.4a): the row runs for the
/// seat that tapped, so the one who adds the mana is the ability's controller.
/// Once the rewritten copy lowers, each member of `x` is read where the
/// lowering read its counterpart in the copy (#3536): "its controller" counts
/// as read only where the copy's "you" was.
pub fn tapper_lowered<T, E>(x: &Value, ev: &Value, lower: impl FnOnce(&Value) -> Result<T, E>) -> Result<T, E> {
    if any_tap(ev).is_none() {
        return lower(x);
    }
    let items = x.obj().unwrap_or_default();
    let copy = Value::Obj(
        items
            .iter()
            .map(|(k, v)| (k.clone(), crate::lower::enter::subject_is_you(v)))
            .collect(),
    );
    let since = crate::fields::mark();
    let lowered = lower(&copy);
    if lowered.is_ok() {
        crate::fields::read_rewritten(since, x, &copy);
    }
    lowered
}

/// One `EventSpec`: this lane's tapped-for-mana events, else the shared arms.
fn event(v: &Value) -> Answer<TriggerEvent> {
    if let Some(a) = any_tap(v) {
        return Some(tapped_any(a));
    }
    match v.obj() {
        Some([(k, a)]) if k == "TappedForManaOf" => Some(tapped_for_mana(a)),
        _ => None,
    }
}
