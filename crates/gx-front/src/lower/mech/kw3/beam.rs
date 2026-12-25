//! Beam me up (CR 702.196a): the card may be cast from its owner's graveyard for a mana cost
//! and the return of one creature they control to its owner's hand, and is then exiled. The
//! typed data gives the mana; the return is the keyword's own and is written here. The way to
//! cast is the one flashback has with a cost that is not only mana (`gx-core` pays the move
//! leg as costs are paid, CR 601.2h), under a name of its own: it is no flashback. A cost
//! that is not mana alone refuses `engine:mechanic BeamMeUp`.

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
pub const MECHANICS: &[&str] = &["BeamMeUp"];

/// The lowering of mechanic `name`, or `None` when this module has no such one.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    (name == "BeamMeUp").then(|| beam_me_up(x))
}

fn beam_me_up(x: &Value) -> Result<Ability, Refusal> {
    let refused = || "engine:mechanic BeamMeUp".to_owned();
    if !null(x.get("amount")) || !null(x.get("filter")) {
        return Err(refused());
    }
    let Casting::AlternativeCost(mana) = alternative(x.get("cost").unwrap_or(&Value::Null))? else {
        return Err(refused());
    };
    let [CostPart::Mana(pips)] = mana.parts.as_slice() else {
        return Err(refused());
    };
    // Wrong lowering: any permanent may be returned.
    let filter = if toggle::on("beam-up-any-permanent") {
        Filter::Any
    } else {
        Filter::Type(CardType::Creature)
    };
    let back = CostPart::Move {
        set: ObjSet::Zone {
            zone: Zone::Battlefield,
            players: Some(PlayerSet::One(PlayerRef::You)),
            filter,
        },
        count: 1,
        // Wrong lowering: the creature is exiled.
        to: if toggle::on("beam-up-exiles-the-creature") {
            Destination::Exile
        } else {
            Destination::Hand
        },
    };
    Ok(Ability::Casting(Box::new(Casting::BeamMeUp(Box::new(
        Cost {
            parts: vec![CostPart::Mana(*pips), back],
        },
    )))))
}
