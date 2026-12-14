//! Recover (CR 702.59a): when a creature of yours goes from the battlefield to
//! the graveyard, pay the cost to return this card to hand, or else exile it.
//!
//! Lowers to [`Ability::Scoped`] with [`ScopeZone::Graveyard`] around an
//! [`Ability::Triggered`] on a creature owned by the card's controller going from the
//! battlefield to a graveyard, with a [`Effect::Pay`] and an [`Effect::If`] on
//! [`Cond::Paid`] that moves the source to the hand, or else to exile. A plain
//! mana cost or one life payment lowers; anything else refuses
//! `engine:mechanic Recover`.
//! Wrong compiles sit behind `gx_front::toggle` for the scenario mutants
//! (`recover`).

use super::super::{Refusal, cost, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Relation, Zone};
use gx_ir::flow::Cond;
use gx_ir::pay::Pay;
use gx_ir::scoped::{ScopeZone, Scoped};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Recover"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let paid = x.get("cost").map(cost).and_then(Result::ok);
    let part = paid.as_ref().and_then(|c| match c.parts.as_slice() {
        [CostPart::PayLife(_)] => c.parts.first().cloned(),
        _ => mana_only(c).map(CostPart::Mana),
    });
    Some(match part {
        Some(p) if plain => Ok(recover(p)),
        _ => Err(format!("engine:mechanic {name}")),
    })
}

/// The graveyard-scoped trigger for the one cost part `part` (CR 702.59a, 113.6b).
fn recover(part: CostPart) -> Ability {
    let mut who = vec![Filter::Type(CardType::Creature)];
    // Mutant: a creature of any owner counts, not only yours.
    if !toggle::on("recover-any-owner") {
        who.push(Filter::Owner(Relation::You));
    }
    // Mutant: an unpaid recover leaves the card where it is.
    let otherwise = if toggle::on("recover-unpaid-stays") {
        Vec::new()
    } else {
        vec![Effect::Move(
            ObjSet::One(ObjRef::Source),
            Destination::Exile,
        )]
    };
    let back = Effect::Move(ObjSet::One(ObjRef::Source), Destination::Hand);
    let effects = if toggle::on("recover-no-payment") {
        // Mutant: the card returns with no payment asked.
        vec![back]
    } else {
        vec![
            Effect::Pay(Box::new(Pay {
                cost: Cost { parts: vec![part] },
            })),
            Effect::If {
                cond: Cond::Paid(0),
                then: vec![back],
                otherwise,
            },
        ]
    };
    Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Graveyard,
        cycling: false,
        reinforce: false,
        ability: Ability::Triggered {
            event: TriggerEvent::ZoneChange {
                from: Some(Zone::Battlefield),
                to: Zone::Graveyard,
                objects: Filter::AllOf(who),
            },
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        },
    }))
}
