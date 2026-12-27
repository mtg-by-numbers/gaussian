//! Costs of mana and the return of a creature its caster controls to its owner's hand.
//!
//! Web-slinging (CR 702.188a) is an alternative cost with that return, of a tapped creature.
//!
//! Beam me up (CR 702.196a): the card may be cast from its owner's graveyard for a mana cost
//! and the return of one creature they control to its owner's hand, and is then exiled. The
//! typed data gives the mana; the return is the keyword's own and is written here. The way to
//! cast is the one flashback has with a cost that is not only mana (`gx-core` pays the move
//! leg as costs are paid, CR 601.2h), under a name of its own: it is no flashback. A cost
//! that is not mana alone refuses `engine:mechanic <name>`.

use super::super::{Refusal, null};
use crate::json::Value;
use crate::lower::casting::alternative;
use crate::toggle;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::Destination;
use gx_ir::filter::{CardType, Filter, ObjSet, PlayerRef, PlayerSet, Zone};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["BeamMeUp", "WebSlinging"];

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    match name {
        "BeamMeUp" => Some(beam_me_up(x)),
        "WebSlinging" => Some(web_slinging(x)),
        _ => None,
    }
}

/// CR 702.188a, 118.9: the mana and the return of one tapped creature.
fn web_slinging(x: &Value) -> Result<Ability, Refusal> {
    let tapped = Filter::AllOf(vec![Filter::Type(CardType::Creature), Filter::Tapped]);
    let cost = with_return(x, "WebSlinging", tapped, Destination::Hand)?;
    Ok(Ability::Casting(Box::new(Casting::AlternativeCost(
        Box::new(cost),
    ))))
}

/// The mana cost of node `x` of mechanic `name`, with the move of one permanent its caster
/// controls that passes `filter`.
pub(in super::super) fn with_return(
    x: &Value,
    name: &str,
    filter: Filter,
    to: Destination,
) -> Result<Cost, Refusal> {
    let refused = || format!("engine:mechanic {name}");
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let Casting::AlternativeCost(mana) = alternative(x.get("cost").unwrap_or(&Value::Null))? else {
        return Err(refused());
    };
    let [CostPart::Mana(pips)] = mana.parts.as_slice() else {
        return Err(refused());
    };
    let back = CostPart::Move {
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter,
        },
        count: 1,
        to,
    };
    Ok(Cost {
        parts: vec![CostPart::Mana(*pips), back],
    })
}

fn beam_me_up(x: &Value) -> Result<Ability, Refusal> {
    // Wrong lowering: any permanent may be returned.
    let filter = if toggle::on("beam-up-any-permanent") {
        Filter::Any
    } else {
        Filter::Type(CardType::Creature)
    };
    // Wrong lowering: the creature is exiled.
    let to = if toggle::on("beam-up-exiles-the-creature") {
        Destination::Exile
    } else {
        Destination::Hand
    };
    let cost = with_return(x, "BeamMeUp", filter, to)?;
    Ok(Ability::Casting(Box::new(Casting::BeamMeUp(Box::new(
        cost,
    )))))
}
