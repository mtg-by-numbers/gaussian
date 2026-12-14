//! `gx-compile::layout::parts::could`: the activation leg of "any type that a
//! permanent passing a filter could produce" (`ActCond::CouldProduce`, CR
//! 106.7, 602.5b): `spell_legs::COULD_PRODUCE`, `n` the one mana type the
//! ability's body adds, the filter compiled as a filter of any other leg.
//! The engine tests it as the ability is offered (`gx-core::control::
//! activate::costs::could`).

use super::Refusal;
use crate::filter::{self, Site, Subtypes};
use gx_ir::effect::{Body, Effect, Mana};
use gx_ir::filter::Filter;
use gx_prog::spell;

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

/// The leg for a body that adds exactly one unrestricted mana of one fixed
/// type (what [`crate::routine::mana_choices`] splits "any type" into); any
/// other body keeps its refusal by name.
pub(super) fn leg(f: &Filter, body: &Body, st: &Subtypes) -> Result<spell::Leg, Refusal> {
    let [Effect::AddMana(v)] = body.effects.as_slice() else {
        return Err("engine:could-produce body".into());
    };
    // The twin for a source with nothing to produce (CR 106.7): every amount
    // is zero, and `n` is the set of types it stands for.
    if !v.is_empty() && v.iter().all(|&(_, k)| k == 0) {
        let mut n = gx_prog::spell_legs::COULD_NONE;
        for &(m, _) in v {
            n |= 1 << ty(m).ok_or_else(|| "engine:could-produce body".to_owned())?;
        }
        return Ok(spell::Leg {
            kind: gx_prog::spell_legs::COULD_PRODUCE,
            n,
            filter: filter::compile(f, Site::Other, st)?,
        });
    }
    let &[(m, 1)] = v.as_slice() else {
        return Err("engine:could-produce body".into());
    };
    let n = ty(m).ok_or_else(|| "engine:could-produce body".to_owned())?;
    Ok(spell::Leg {
        kind: gx_prog::spell_legs::COULD_PRODUCE,
        n,
        filter: filter::compile(f, Site::Other, st)?,
    })
}
