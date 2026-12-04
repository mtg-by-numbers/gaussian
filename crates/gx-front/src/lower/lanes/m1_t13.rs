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

/// One `EventSpec`: this lane's tapped-for-mana event, else the shared arms.
fn event(v: &Value) -> Answer<TriggerEvent> {
    match v.obj() {
        Some([(k, a)]) if k == "TappedForManaOf" => Some(tapped_for_mana(a)),
        _ => None,
    }
}
