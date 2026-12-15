//! Transfigure (CR 702.71a): "Transfigure [cost]" means "[Cost], Sacrifice this
//! permanent: Search your library for a creature card with the same mana value
//! as this permanent and put it onto the battlefield. Then shuffle your
//! library. Activate only as a sorcery."
//!
//! Lowers to a sorcery [`Ability::Activated`] whose cost is `[Mana, Sacrifice
//! (Source)]`; the body is a search whose filter is a creature card of the
//! mana value the source had (read as it last existed, CR 608.2h), a put onto
//! the battlefield and a shuffle. Only a plain mana cost lowers; anything else
//! refuses `engine:mechanic Transfigure`. Wrong compiles sit behind
//! `gx_front::toggle` for the scenario mutants (`transfigure`).

use super::super::{Refusal, cost, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Limits};
use gx_ir::arith::Expr;
use gx_ir::cost::{Cost, CostPart, ManaCost};
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{CardType, Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::library::{Chosen, Dest, Library};
use gx_ir::value::{Cmp, Value as Num};

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: [&str; 1] = ["Transfigure"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let mana = x.get("cost").map(cost).and_then(Result::ok);
    Some(match mana.as_ref().and_then(mana_only) {
        Some(m) if plain => Ok(transfigure(m)),
        _ => Err(format!("engine:mechanic {name}")),
    })
}

/// The battlefield ability for mana cost `m` (CR 702.71a).
fn transfigure(m: ManaCost) -> Ability {
    let mut parts = vec![CostPart::Mana(m)];
    // Mutant: the permanent is not sacrificed.
    if !toggle::on("transfigure-no-sacrifice") {
        parts.push(CostPart::Sacrifice {
            set: ObjSet::One(ObjRef::Source),
            count: 1,
        });
    }
    let same = Expr::Of(Prop::ManaValue, ObjRef::Source);
    // Mutant: any card of equal or lower mana value qualifies.
    let cmp = if toggle::on("transfigure-at-most") {
        Cmp::Le
    } else {
        Cmp::Eq
    };
    let mut want = vec![
        Filter::Type(CardType::Creature),
        Filter::Compare(Prop::ManaValue, cmp, Num::Expr(Box::new(same))),
    ];
    // Mutant: any card, not only a creature card, may be found.
    if toggle::on("transfigure-any-card") {
        want.remove(0);
    }
    let mut effects = vec![
        Effect::Library(Box::new(Library::Search {
            searcher: PlayerRef::You,
            owner: PlayerRef::You,
            filter: Filter::AllOf(want),
            max: 1,
            exact: false,
            into: 0,
        })),
        Effect::Library(Box::new(Library::Put {
            from: Chosen::Selected(0),
            to: Dest::Battlefield,
            tapped: false,
            controller: PlayerRef::You,
        })),
    ];
    // Mutant: the library is left in the order it was searched.
    if !toggle::on("transfigure-no-shuffle") {
        effects.push(Effect::Library(Box::new(Library::Shuffle(PlayerSet::One(
            PlayerRef::You,
        )))));
    }
    Ability::Activated {
        cost: Cost { parts },
        limits: Limits {
            // Mutant: no sorcery timing.
            sorcery: !toggle::on("transfigure-any-time"),
            ..Limits::default()
        },
        body: Body {
            targets: Vec::new(),
            effects,
            ..Default::default()
        },
    }
}
