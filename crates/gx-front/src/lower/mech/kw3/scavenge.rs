//! Scavenge (CR 702.97a): "Scavenge [cost]" means "[Cost], Exile this card
//! from your graveyard: Put a number of +1/+1 counters equal to the power of
//! the card you exiled on target creature. Activate only as a sorcery."
//!
//! Lowers to [`Ability::Scoped`] with [`ScopeZone::Graveyard`] around an
//! [`Ability::Activated`] with sorcery timing, cost `[Mana, Move(Source ->
//! Exile)]`, one creature target, and [`Effect::AddCounters`] of `+1/+1`
//! counters equal to [`super::source_power`] (`Expr::Of(Prop::Power,
//! ObjRef::Source)`). Because the self-exile cost moves the card out of the
//! graveyard while the ability is already on the stack, resolution reads the
//! source's held LKI record as it last existed in the graveyard (CR 608.2h).
//!
//! Only a mana cost without `{X}`, and with no `filter` or `amount`, lowers;
//! any other shape refuses `engine:mechanic Scavenge`. Each wrong-compile
//! branch sits behind `gx_front::toggle` for the scenario mutants
//! (`cr_compile_kw2b`).

use super::super::{Refusal, cost, mana_only, null};
use super::source_power;
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Limits};
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Counter, Destination, Effect, Players, Target, TargetKind};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, Zone};
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::value::Value as Num;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Scavenge"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let refused = || format!("engine:mechanic {name}");
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let mana = x.get("cost").map(cost).and_then(Result::ok);
    Some(match mana.as_ref().and_then(mana_only) {
        Some(m) if plain => Ok(scavenge(m)),
        _ => Err(refused()),
    })
}

/// The graveyard-scoped scavenge ability for mana cost `m` (CR 702.97a,
/// 608.2h).
fn scavenge(m: ManaCost) -> Ability {
    let mut parts = vec![CostPart::Mana(m)];
    // Mutant: drops the self-exile cost so the card stays in the graveyard.
    if !toggle::on("scavenge-no-exile") {
        parts.push(CostPart::Move {
            set: ObjSet::One(ObjRef::Source),
            count: 1,
            to: Destination::Exile,
        });
    }
    // Mutant: works from hand instead of the owner's graveyard.
    let zone = if toggle::on("scavenge-from-hand") {
        ScopeZone::Hand
    } else {
        ScopeZone::Graveyard
    };
    // Mutant: puts one +1/+1 counter instead of the exiled card's power.
    let count = if toggle::on("scavenge-one-counter") {
        Num::Fixed(1)
    } else {
        source_power()
    };
    Ability::Scoped(Box::new(Scoped {
        zone,
        cycling: false,
        reinforce: false,
        ability: Ability::Activated {
            cost: Cost { parts },
            limits: Limits {
                // Mutant: drops sorcery timing so it may be activated any time.
                sorcery: !toggle::on("scavenge-any-time"),
                ..Limits::default()
            },
            body: Body {
                targets: vec![Target {
                    kind: TargetKind::Object(Zone::Battlefield),
                    filter: Filter::Type(CardType::Creature),
                    players: Players::All,
                }],
                effects: vec![Effect::AddCounters {
                    on: ObjSet::One(ObjRef::Target(0)),
                    counter: Counter::PlusOne,
                    count,
                }],
                ..Default::default()
            },
        },
    }))
}
