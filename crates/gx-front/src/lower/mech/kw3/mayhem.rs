//! Mayhem (CR 702.187b): the card may be cast from its owner's graveyard for its mayhem cost
//! if they discarded it this turn. It is a graveyard cast for a cost of its own
//! ([`Casting::Mayhem`]), so nothing exiles the spell after. A cost that is not mana alone
//! refuses `engine:mechanic Mayhem`.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::lower::casting::alternative;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::CostPart;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["Mayhem"];

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    (name == "Mayhem").then(|| mayhem(x))
}

fn mayhem(x: &Value) -> Result<Ability, Refusal> {
    let refused = || "engine:mechanic Mayhem".to_owned();
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return Err(refused());
    }
    match alternative(x.get("cost").unwrap_or(&Value::Null))? {
        Casting::AlternativeCost(c) if matches!(c.parts.as_slice(), [CostPart::Mana(_)]) => {
            Ok(Ability::Casting(Box::new(Casting::Mayhem(c))))
        }
        _ => Err(refused()),
    }
}
