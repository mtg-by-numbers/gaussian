//! Embalm (CR 702.128a) and eternalize (CR 702.129a): a card in its owner's
//! graveyard is exiled, with a mana payment and at sorcery speed, for a token
//! copy of itself that is also a Zombie and has no mana cost; the copy is white
//! for embalm, black and 4/4 for eternalize.
//!
//! Lowers to [`Ability::Scoped`] with [`ScopeZone::Graveyard`] around an
//! [`Ability::Activated`] with sorcery timing, cost `[Mana, Move(Source ->
//! Exile)]`, no target and one [`Effect::CreateTokenCopies`] of the source for
//! its controller, with a [`CopyExcept`] (the exceptions are copiable values,
//! CR 707.9b). The self-exile cost moves the card out of the graveyard while
//! the ability is on the stack, so resolution copies the source's held LKI as
//! it last existed in the graveyard (CR 608.2h, 707.2); a countered ability
//! makes no token.
//!
//! Only a mana cost without `{X}`, or the cost of the card itself (which an
//! effect gives), with no `filter` or `amount`, lowers; any other shape (an
//! embalm cost with a non-mana part) refuses `engine:mechanic <name>`. Each wrong-compile branch sits
//! behind `gx_front::toggle` for the scenario mutants (`cr_compile_kw2b`).

use super::super::{Refusal, cost, mana_only, null};
use crate::json::Value;
use crate::toggle;
use gx_ir::ability::{Ability, Limits};
use gx_ir::cost::{Cost, CostPart};
use gx_ir::effect::{Body, Destination, Effect};
use gx_ir::filter::{Colour, ObjRef, ObjSet, PlayerRef};
use gx_ir::scoped::{ScopeZone, Scoped};
use gx_ir::tokens::{CopyExcept, CopyTokens};
use gx_ir::value::Value as Num;

/// The `Ability::Mechanic` names this module lowers.
pub const MECHANICS: &[&str] = &["Embalm", "Eternalize"];

/// The lowering of mechanic `name` (`x` is the node's `args`), or `None` when
/// this module does not lower it.
pub(super) fn mechanic(name: &str, x: &Value) -> Option<Result<Ability, Refusal>> {
    if !MECHANICS.contains(&name) {
        return None;
    }
    let plain = null(x.get("filter")) && null(x.get("amount"));
    let written = x.get("cost").map(cost).and_then(Result::ok);
    // CR 118.9, 702.128a: a cost that is the card's own mana cost, as an effect gives it.
    let part = written.as_ref().and_then(|c| match c.parts.as_slice() {
        [own @ CostPart::ManaCostOf(ObjRef::Source)] => Some(own.clone()),
        _ => mana_only(c).map(CostPart::Mana),
    });
    Some(match part {
        Some(m) if plain => Ok(graveyard_copy(m, name == "Eternalize")),
        _ => Err(format!("engine:mechanic {name}")),
    })
}

/// The copy exceptions of embalm (white) or eternalize (black, 4/4): a Zombie
/// in addition to the other types, and no mana cost (CR 702.128a, 702.129a,
/// 707.9b).
fn exceptions(eternalize: bool) -> CopyExcept {
    // Mutant: the token keeps the card's colours.
    let colours = if toggle::on("embalm-colour-kept") {
        None
    } else if eternalize && toggle::on("eternalize-colour-white") {
        // Mutant (CR 702.129a): eternalize makes the white token of embalm.
        Some(vec![Colour::W])
    } else if eternalize {
        Some(vec![Colour::B])
    } else {
        Some(vec![Colour::W])
    };
    // Mutant: eternalize leaves the card's printed size.
    let set_pt = if eternalize && !toggle::on("eternalize-size-kept") {
        Some((4, 4))
    } else {
        None
    };
    CopyExcept {
        set_colours: colours,
        // Mutant (CR 702.128a): the token is no Zombie.
        add_subtypes: if toggle::on("embalm-no-zombie") {
            Vec::new()
        } else {
            vec!["Zombie".to_owned()]
        },
        set_pt,
        // Mutant: the token keeps the card's mana cost.
        no_mana_cost: !toggle::on("embalm-cost-kept"),
        embalmed: !eternalize,
        ..CopyExcept::default()
    }
}

/// The graveyard-scoped ability for the mana part `mana` of its cost (CR 702.128a, 702.129a).
fn graveyard_copy(mana: CostPart, eternalize: bool) -> Ability {
    let mut parts = vec![mana];
    // Mutant: the card stays in the graveyard (it is no cost).
    if !toggle::on("embalm-no-exile") {
        parts.push(CostPart::Move {
            set: ObjSet::One(ObjRef::Source),
            count: 1,
            to: Destination::Exile,
        });
    }
    Ability::Scoped(Box::new(Scoped {
        zone: ScopeZone::Graveyard,
        cycling: false,
        reinforce: false,
        ability: Ability::Activated {
            cost: Cost { parts },
            limits: Limits {
                // Mutant: may be activated any time.
                sorcery: !toggle::on("embalm-any-time"),
                ..Limits::default()
            },
            body: Body {
                effects: vec![Effect::CreateTokenCopies(Box::new(CopyTokens {
                    count: Num::Fixed(1),
                    who: PlayerRef::You,
                    of: ObjRef::Source,
                    except: exceptions(eternalize),
                    tapped: false,
                }))],
                ..Default::default()
            },
        },
    }))
}
