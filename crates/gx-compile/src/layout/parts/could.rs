//! `gx-compile::layout::parts::could`: the activation leg of "any type that a
//! permanent passing a filter could produce" (`ActCond::CouldProduce`, CR
//! 106.7, 602.5b): `spell_legs::COULD_PRODUCE`, `n` the one mana type the
//! ability's body adds, the filter compiled as a filter of any other leg.
//! The engine tests it as the ability is offered (`gx-core::control::
//! activate::costs::could`). [`among`] is the leg of "any colour among" some objects.

use super::Refusal;
use crate::filter::{self, Site, Subtypes};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::{Filter, Zone};
use gx_prog::{spell, spell_legs};

/// The type nibble of a fixed mana type: W U B R G C = 0..5.
const fn ty(m: Mana) -> Option<u16> {
    match m {
        Mana::W => Some(0),
        Mana::U => Some(1),
        Mana::B => Some(2),
        Mana::R => Some(3),
        Mana::G => Some(4),
        Mana::C => Some(5),
        Mana::Chosen | Mana::Any => None,
    }
}

/// What the body of an ability that a choice of types was split into adds.
enum Adds {
    /// One mana of this type.
    One(u16),
    /// Nothing, for the source that has no type to choose (CR 106.5, 106.7): the types that it stands for.
    None(u16),
}

/// What `body` adds, if it is one that [`crate::routine::mana_choices`] splits "any type" into; any
/// other keeps its refusal by name.
fn adds(body: &Body) -> Result<Adds, Refusal> {
    let refused = || Refusal::from("engine:could-produce body");
    let [Effect::AddMana(v)] = body.effects.as_slice() else {
        return Err(refused());
    };
    if let &[(m, 1)] = v.as_slice() {
        return ty(m).map(Adds::One).ok_or_else(refused);
    }
    if v.is_empty() || v.iter().any(|&(_, k)| k != 0) {
        return Err(refused());
    }
    let bits = v.iter().map(|&(m, _)| Some(1 << ty(m)?));
    let all = bits.sum::<Option<u16>>().ok_or_else(refused)?;
    Ok(Adds::None(all))
}

/// The leg for a body that adds one mana of a type that a permanent passing `f` could produce.
pub(super) fn leg(f: &Filter, body: &Body, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    Ok(spell::Leg {
        kind: spell_legs::COULD_PRODUCE,
        n: match adds(body)? {
            Adds::One(ty) => ty,
            Adds::None(all) => spell_legs::COULD_NONE | all,
        },
        filter: filter::compile(f, Site::Other, st)?,
    })
}

/// The leg for a body that adds one mana of a colour among the objects of `zone` passing `f` (CR 105.2,
/// 106.1).
pub(super) fn among(
    (zone, f): (Zone, &Filter),
    body: &Body,
    st: &Subtypes,
) -> Result<spell::Leg, Refusal> {
    let (kind, fills) = match zone {
        Zone::Battlefield => (spell_legs::REQUIRES_POWERS, filter::fills::ACTIVATION),
        Zone::Graveyard => (spell_legs::REQUIRES_YARD, filter::fills::ACTIVATION),
        // CR 607.2a: the cards exiled with the source, whatever they are.
        Zone::Exile if matches!(f, Filter::ExiledWith { .. }) => {
            (spell_legs::REQUIRES_YARD, gx_prog::filter::needs::MARK)
        }
        _ => return Err("engine:mana colours among".into()),
    };
    Ok(spell::Leg {
        kind,
        n: spell_legs::AMONG
            | match adds(body)? {
                Adds::One(ty) => 1 << ty,
                Adds::None(all) => spell_legs::AMONG_NONE | all,
            },
        filter: filter::compile_with(f, Site::Other, st, fills)?,
    })
}
