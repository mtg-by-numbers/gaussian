//! The colours of the mana symbols in a card's abilities (CR 903.4), for
//! [`super::identity`], and a printed mana cost's colours and mana value
//! (CR 202.2d, 202.3f, 202.3g).

use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, FlashCost};
use gx_ir::cost::{CostPart, FlexList, FlexPip, ManaCost};
use gx_ir::effect::Body;
use gx_ir::keyword::Keyword;

use super::cost_colours;

/// The WUBRG bits of a mana cost: its coloured pips and every colour of its
/// hybrid and Phyrexian symbols (CR 202.2d).
pub(super) fn cost_mask(m: &ManaCost) -> u8 {
    if crate::toggle::on("hybrid-symbols-give-no-colour") {
        return ManaCost {
            flex: FlexList::EMPTY,
            ..*m
        }
        .colour_mask();
    }
    m.colour_mask()
}

/// A printed mana cost's mana value, X as 0: each hybrid symbol is its
/// largest component (CR 202.3f) and each Phyrexian symbol is 1 (CR 202.3g).
pub(super) fn mana_value(m: ManaCost) -> u8 {
    let of = |f: fn(&FlexPip) -> bool| u8::try_from(m.flex.iter().filter(f).count()).unwrap_or(0);
    if crate::toggle::on("hybrid-mana-value-smallest") {
        return m
            .value()
            .saturating_sub(of(|p| matches!(p, FlexPip::TwoGeneric(_))));
    }
    if crate::toggle::on("phyrexian-mana-value-zero") {
        return m.value().saturating_sub(of(|p| {
            !matches!(p, FlexPip::Hybrid(..) | FlexPip::TwoGeneric(_))
        }));
    }
    m.value()
}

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
                gx_ir::effect::Effect::PayPerCounter(p, _) => id | parts_colours(&p.cost.parts),
                gx_ir::effect::Effect::PayBy(p) => id | parts_colours(&p.pay.cost.parts),
                gx_ir::effect::Effect::ModalPick(p) => id | cost_colours(&p.surcharge),
                gx_ir::effect::Effect::Continuous(x) => id | granted_colours(&x.changes),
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
            | Keyword::Unearth(m)
            | Keyword::Foretell(m)
            | Keyword::Plot(m)
            | Keyword::Madness(m)
            | Keyword::Suspend(_, m),
        ) => cost_colours(m),
        Ability::Scoped(x) => ability_colours(&x.ability),
        Ability::Casting(x) => casting_colours(x),
        Ability::Prototype { cost, .. } => cost_colours(cost),
        // CR 204.2, 903.4: a colour indicator's colours count.
        Ability::ColourIndicator(bits) => *bits & 0x1F,
        Ability::Static(s) => granted_colours(&s.changes),
        _ => 0,
    }
}

/// The colours of the mana symbols in the abilities `changes` grant (CR
/// 903.4: a granted ability's text is the granting card's rules text).
fn granted_colours(changes: &[gx_ir::change::Change]) -> u8 {
    changes.iter().fold(0, |id, c| match c {
        gx_ir::change::Change::GrantAbility(a) => id | ability_colours(a),
        _ => id,
    })
}

/// The colours of a way to cast's mana symbols (CR 903.4).
fn casting_colours(c: &Casting) -> u8 {
    match c {
        Casting::Flashback(FlashCost::Mana(m))
        | Casting::ReduceSelf(m)
        | Casting::AdditionalMana(m)
        | Casting::Kicker(m)
        | Casting::Multikicker(m)
        | Casting::FlashFor(m) => m
            .iter()
            .filter_map(|(c, _)| c.filter(|m| (*m as u8) < 5))
            .fold(0, |b, m| b | 1 << (m as u8)),
        Casting::Flashback(FlashCost::Printed)
        | Casting::Affinity(_)
        | Casting::AffinitySubtype(_)
        | Casting::ReduceByPower(_)
        | Casting::ReduceByCount(_)
        | Casting::FromGraveyardWhileControl(_)
        | Casting::Convoke
        | Casting::Improvise
        | Casting::OnlyAfterTurn(_)
        | Casting::DashRider
        | Casting::BlitzRider
        | Casting::BuybackRider => 0,
        // CR 903.4: the alternative cost's mana symbols count, as they do
        // in the other cast costs above (the Bringer cycle's five colours).
        Casting::AlternativeCost(c) | Casting::KickerCost(c) | Casting::AdditionalCost(c) => {
            parts_colours(&c.parts)
        }
        // M1P-13b: a condition on a way to cast adds no symbol.
        Casting::If(_, inner) => casting_colours(inner),
    }
}

/// Whether ability `a` is the intrinsic mana ability of one of the basic
/// land types in `lands` (CR 305.6): `{T}` for one mana of that type's
/// colour, which is reminder text and gives no identity (CR 903.4c).
pub(super) fn intrinsic(a: &Ability, lands: u8) -> bool {
    if crate::toggle::on("reminder-mana-ability-counts") {
        return false;
    }
    use gx_ir::effect::Effect;
    let Ability::Activated { cost, body, .. } = a else {
        return false;
    };
    match body.effects.as_slice() {
        [Effect::AddMana(v)] if cost.parts == [CostPart::Tap] => match v.as_slice() {
            [(m, 1)] => (*m as u8) < 5 && lands & 1 << (*m as u8) != 0,
            _ => false,
        },
        _ => false,
    }
}
