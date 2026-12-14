//! Transmute (CR 702.53a): "Transmute [cost]" means "[Cost], Discard this card:
//! Search your library for a card with the same mana value as the discarded
//! card, reveal it, put it into your hand, then shuffle. Activate only as a
//! sorcery."
//!
//! Lowers to [`Ability::Scoped`] with [`ScopeZone::Hand`] around a sorcery
//! [`Ability::Activated`] whose cost is `[Mana, Discard(Source)]`; the body is
//! a search whose filter compares mana value with the source's (the discarded
//! card, read as it last existed, CR 608.2h), a reveal, a put into the hand and
//! a shuffle. Only a plain mana cost lowers; anything else refuses
//! `engine:mechanic Transmute`. Wrong compiles sit behind `gx_front::toggle`
//! for the scenario mutants (`transmute`).

use super::super::{Refusal, cost, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Limits};
use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Filter, ObjRef, PlayerRef, PlayerSet, Prop};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::value::{Cmp, Value as Num};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Transmute"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let mana = x.get("cost").map(cost).and_then(Result::ok);
    Some(match mana.as_ref().and_then(mana_only) {
        Some(m) if plain => Ok(transmute(m)),
        _ => Err(format!("engine:mechanic {name}")),
    })
}

/// The hand-scoped ability for mana cost `m` (CR 702.53a, 113.6b).
fn transmute(m: ManaCost) -> Ability {
    let parts = vec![
        CostPart::Mana(m),
        CostPart::Discard {
            count: 1,
            filter: Filter::SameObject(ObjRef::Source),
            random: false,
        },
    ];
    let same = Expr::Of(Prop::ManaValue, ObjRef::Source);
    // Mutant: any card of equal or lower mana value qualifies.
    let cmp = if toggle::on("transmute-at-most") {
        Cmp::Le
    } else {
        Cmp::Eq
    };
    let filter = Filter::Compare(Prop::ManaValue, cmp, Num::Expr(Box::new(same)));
    let mut effects = vec![
        Effect::Library(Box::new(Library::Search {
            searcher: PlayerRef::You,
            owner: PlayerRef::You,
            filter,
            max: 1,
            exact: false,
            into: 0,
        })),
        Effect::Library(Box::new(Library::RevealFound(0))),
        Effect::Library(Box::new(Library::Put {
            from: Chosen::Selected(0),
            to: Dest::Zone(Destination::Hand),
            tapped: false,
            controller: PlayerRef::You,
        })),
    ];
    // Mutant: the library is left in the order it was searched.
    if !toggle::on("transmute-no-shuffle") {
        effects.push(Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(
            PlayerRef::You,
        )))));
    }
    Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Hand,
        cycling: false,
        reinforce: false,
        ability: Ability::Activated {
            cost: Cost { parts },
            limits: Limits {
                // Mutant: no sorcery timing.
                sorcery: !toggle::on("transmute-any-time"),
                ..Limits::default()
            },
            body: Body {
                targets: Vec::new(),
                effects,
                ..Default::default()
            },
        },
    }))
}
