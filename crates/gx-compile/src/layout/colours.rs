//! The colours of the mana symbols in a card's abilities (CR 903.4), for
//! [`super::identity`].

use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::CostPart;
use gx_ir::effect::Body;
use gx_ir::keyword::Keyword;

use super::cost_colours;

pub(super) fn parts_colours(parts: &[CostPart]) -> u8 {
    parts
        .iter()
        .filter_map(|p| match p {
            CostPart::Mana(m) => Some(cost_colours(m)),
            _ => None,
        })
        .fold(0, |a, b| a | b)
}

/// The colours of the mana symbols in an ability's cost and inline pays (CR 903.4).
pub(super) fn ability_colours(a: &Ability) -> u8 {
    let pay = |b: &Body| {
        crate::walk::all(&b.effects)
            .iter()
            .fold(0, |id, e| match e {
                gx_ir::effect::Effect::Pay(p) => id | parts_colours(&p.cost.parts),
                gx_ir::effect::Effect::PayMust(p) => id | parts_colours(&p.cost.parts),
                gx_ir::effect::Effect::ModalPick(p) => id | cost_colours(&p.surcharge),
                _ => id,
            })
    };
    match a {
        Ability::Activated { cost, body, .. } => parts_colours(&cost.parts) | pay(body),
        Ability::Spell(body) | Ability::Triggered { body, .. } => pay(body),
        Ability::Keyword(
            Keyword::Equip(m)
            | Keyword::Fortify(m)
            | Keyword::Morph(m)
            | Keyword::Disguise(m)
            | Keyword::Ward(m)
            | Keyword::Mutate(m)
            | Keyword::Unearth(m),
        ) => cost_colours(m),
        Ability::Scoped(x) => ability_colours(&x.ability),
        Ability::Casting(x) => match &**x {
            Casting::Flashback(FlashCost::Mana(m))
            | Casting::ReduceSelf(m)
            | Casting::AdditionalMana(m)
            | Casting::Kicker(m)
            | Casting::Multikicker(m) => m
                .iter()
                .filter_map(|(c, _)| c.filter(|m| (*m as u8) < 5))
                .fold(0, |b, m| b | 1 << (m as u8)),
            Casting::Flashback(FlashCost::Printed)
            | Casting::Affinity(_)
            | Casting::AffinitySubtype(_)
            | Casting::ReduceByPower(_)
            | Casting::FromGraveyardWhileControl(_)
            | Casting::Convoke
            | Casting::Improvise
            | Casting::OnlyAfterTurn(_) => 0,
            // CR 903.4: the alternative cost's mana symbols count, as they do
            // in the other cast costs above (the Bringer cycle's five colours).
            Casting::AlternativeCost(c) => parts_colours(&c.parts),
        },
        Ability::Prototype { cost, .. } => cost_colours(cost),
        // CR 204.2, 903.4: a colour indicator's colours count.
        Ability::ColourIndicator(bits) => *bits & 0x1F,
        _ => 0,
    }
}
