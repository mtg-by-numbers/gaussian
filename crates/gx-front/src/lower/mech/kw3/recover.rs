//! Recover (CR 702.59a): "When a creature is put into your graveyard from the
//! battlefield, you may pay [cost]. If you do, return this card from your
//! graveyard to your hand. Otherwise, exile this card."
//!
//! Lowers to [`Ability::Scoped`] with [`ScopeZone::Graveyard`] around an
//! [`Ability::Triggered`] on a creature owned by the card's controller going from the
//! battlefield to a graveyard, with a [`Effect::Pay`] and an [`Effect::If`] on
//! [`Cond::Paid`] that moves the source to the hand, or else to exile. Only a
//! plain mana cost lowers; anything else refuses `engine:mechanic Recover`.
//! Wrong compiles sit behind `gx_front::toggle` for the scenario mutants
//! (`recover`).

use super::super::{Refusal, cost, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, TriggerEvent};
use gx_ir::cost::{Cost, CostPart, ManaCost};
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
    let mana = x.get("cost").map(cost).and_then(Result::ok);
    Some(match mana.as_ref().and_then(mana_only) {
        Some(m) if plain => Ok(recover(m)),
        _ => Err(format!("engine:mechanic {name}")),
    })
}

/// The graveyard-scoped trigger for mana cost `m` (CR 702.59a, 113.6b).
fn recover(m: ManaCost) -> Ability {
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
                cost: Cost {
                    parts: vec![CostPart::Mana(m)],
                },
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
