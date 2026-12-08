//! Evoke (CR 702.74a): "Evoke [cost]" means "You may cast this spell by
//! paying [cost] rather than its mana cost" and "When this permanent enters,
//! if its evoke cost was paid, its controller sacrifices it." One printed
//! ability is two: the alternative cost (`Casting::AlternativeCost`, lowered
//! by `lower::casting::alternative`, so a cost part it does not take refuses
//! by that family's name) and an enters trigger whose intervening "if" is
//! [`Cond::AltCostPaid`] (CR 603.4): the alternative cost the spell was cast
//! for is designated on it and carried to the permanent. The wrong compiles
//! (`cr_compile_kw2b`) drop the "if", so a creature cast for its mana cost is
//! sacrificed too, or drop the trigger, so an evoked creature stays.

use super::super::{Refusal, args, kind, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Zone};
use gx_ir::flow::Cond;

/// The mechanic name this module lowers.
pub const NAME: &str = "Evoke";

/// The abilities a printed evoke ability `a` lowers to, or `None` when `a`
/// is not one. A cost the alternative-cost family refuses, or an amount or
/// filter on the node, refuses `engine:mechanic Evoke` or that family's name.
pub fn abilities(a: &Value) -> Option<Result<Vec<Ability>, Refusal>> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    let x = args(a);
    if kind(a) != Some("Mechanic") || x.get("mechanic").and_then(Value::str) != Some(NAME) {
        return None;
    }
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return Some(Err(format!("engine:mechanic {NAME}")));
    }
    let Some(cost) = x.get("cost").filter(|c| !c.is_null()) else {
        return Some(Err(format!("engine:mechanic {NAME}")));
    };
    Some(crate::lower::casting::alternative(cost).map(|c| {
        let mut out = vec![Ability::Casting(Box::new(c))];
        if !toggle::on("evoke-trigger-dropped") {
            out.push(sacrificed());
        }
        out
    }))
}

/// "When this permanent enters, if its evoke cost was paid, its controller
/// sacrifices it" (CR 702.74a, 603.4): the object's current controller, not
/// the trigger's, who differs once control has changed.
fn sacrificed() -> Ability {
    let sacrifice = Effect::Sacrifice {
        players: PlayerSet::One(if toggle::on("evoke-sacrificer-is-you") {
            PlayerRef::You
        } else {
            PlayerRef::ControllerOf(ObjRef::Source)
        }),
        set: ObjSet::One(ObjRef::Source),
        one: false,
    };
    let effects = if toggle::on("evoke-if-dropped") {
        vec![sacrifice]
    } else {
        vec![Effect::Intervening(Cond::AltCostPaid), sacrifice]
    };
    Ability::Triggered {
        event: TriggerEvent::ZoneChange {
            from: None,
            to: Zone::Battlefield,
            objects: Filter::SameObject(ObjRef::Source),
        },
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    }
}
