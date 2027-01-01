//! Mayhem (CR 702.187b): the card may be cast from its owner's graveyard for its mayhem cost
//! if they discarded it this turn. It is a graveyard cast for a cost of its own
//! ([`Casting::Mayhem`]), so nothing exiles the spell after. A cost that is not mana alone
//! refuses `engine:mechanic Mayhem`. Disturb (CR 702.146a) and harmonize (CR 702.180a) are
//! read here too: the same kind of permission, the one for the card's back face, the other with a
//! creature tapped to make it cheaper.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::lower::casting::alternative;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::filter::ObjRef;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &[
    "Mayhem",
    "BasicMayhem",
    "Disturb",
    "Harmonize",
    "MoreThanMeetsTheEye",
];

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    // CR 702.187c: mayhem without a cost.
    if name == "BasicMayhem" {
        let bare = ["amount", "filter", "cost"].iter().all(|k| null(x.get(k)));
        return Some(match bare {
            true => Ok(Ability::Casting(Box::new(Casting::MayhemLand))),
            false => Err(format!("engine:mechanic {name}")),
        });
    }
    let to = match name {
        "Mayhem" => Casting::Mayhem,
        "Disturb" => Casting::Disturb,
        "Harmonize" => Casting::Harmonize,
        "MoreThanMeetsTheEye" => Casting::MoreThanMeetsTheEye,
        _ => return None,
    };
    Some(yard_mana(name, to, x))
}

/// The graveyard cast `to` of mechanic `name` for a cost of mana alone.
fn yard_mana(name: &str, to: fn(Box<Cost>) -> Casting, x: &Value) -> Result<Ability, Refusal> {
    let refused = || format!("engine:mechanic {name}");
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return Err(refused());
    }
    match alternative(x.get("cost").unwrap_or(&Value::Null))? {
        Casting::AlternativeCost(c)
            if matches!(
                c.parts.as_slice(),
                [CostPart::Mana(_) | CostPart::ManaCostOf(ObjRef::Source)]
            ) =>
        {
            Ok(Ability::Casting(Box::new(to(c))))
        }
        _ => Err(refused()),
    }
}
