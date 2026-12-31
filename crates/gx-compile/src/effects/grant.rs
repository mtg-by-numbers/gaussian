//! `gx-compile::effects::grant`: the parts of an effect that grants a keyword
//! or an ability (CR 113.10, 611.2a, 613.1f).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md), [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{EffectPart, SLOT};
use crate::filter::{Refusal, Subtypes};
use crate::layout::granted::Granted;
use crate::layout::granted_bits;
use crate::layout::types;
use crate::statics::Op;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cda::CdaChange;
use gx_ir::change::Change;
use gx_ir::continuous::{Continuous, Duration};
use gx_ir::effect::{Effect, Recipient};
use gx_ir::filter::{ObjRef, ObjSet};
use gx_ir::keyword::Keyword;

/// The first part of a granted ability (CR 113.10, 611.2a): it compiles onto
/// the card's granted list and the part names it (rebased by
/// `granted::finish`). A granted mana ability with a choice of types is one
/// row per type (CR 605.1a): the parts past the first go to `more`. A text that names its giver names
/// the effect's source, which `lasts` says is an object there for as long as the effect is (CR 113.10):
/// the engine reads the giver by the source's slot.
pub(super) fn grant_part(
    (a, lasts): (&Ability, Duration),
    st: &Subtypes,
    granted: &mut Vec<Granted>,
    more: &mut Vec<EffectPart>,
) -> Result<EffectPart, Refusal> {
    // CR 118.9: a written flashback cost is given by a static only; one given by an effect is not offered yet.
    if let Ability::Casting(c) = a
        && matches!(
            **c,
            gx_ir::casting::Casting::Flashback(gx_ir::casting::FlashCost::Mana(_))
        )
    {
        return Err("engine:granted flashback cost".into());
    }
    let was = granted.len();
    let mut ops = crate::layout::granted::grant_all(a, st, granted)?.into_iter();
    if lasts != Duration::WhileSourceInExile {
        crate::layout::granted::no_giver(granted, was)?;
    }
    let op = ops.next().ok_or("engine:granted ability kind")?;
    more.extend(ops.map(|op| EffectPart::new(op, false)));
    Ok(EffectPart::new(op, false))
}

/// CR 303.4, 702.5a: the change of an effect by which its own source, made an Aura by
/// the same effect, gains "enchant creature" for as long as it is there. It is no part of the
/// effect: the face carries what it enchants ([`self_aura`]), which counts once the layer-4
/// subtype is there (`gx-view`'s `effective_attach`).
pub(super) fn is_self_enchant(x: &Continuous, c: &Change) -> bool {
    let Change::GrantAbility(a) = c else {
        return false;
    };
    let Ability::Keyword(Keyword::Enchant(h)) = &**a else {
        return false;
    };
    h.types == types::CREATURE
        && h.controller.is_none()
        && matches!(x.duration, Duration::Indefinite | Duration::UntilPaid(_))
        && x.on == Recipient::Objects(ObjSet::One(ObjRef::Source))
        && x.changes.iter().any(adds_aura)
}

/// Layer 4: "becomes an Aura" (CR 205.1b, 303.4).
fn adds_aura(c: &Change) -> bool {
    let Change::Cda(x) = c else {
        return false;
    };
    matches!(&x.change, CdaChange::OtherTypes { types, .. } if types.iter().eq(["Aura"]))
}

/// Whether an effect of the face makes it an Aura that enchants creatures.
pub(crate) fn self_aura(c: &Card) -> bool {
    c.abilities
        .iter()
        .filter_map(|a| match a {
            Ability::Triggered { body, .. } | Ability::Activated { body, .. } => Some(body),
            _ => None,
        })
        .flat_map(|b| crate::walk::all(&b.effects))
        .any(|e| matches!(e, Effect::Continuous(x) if x.changes.iter().any(|c| is_self_enchant(x, c))))
}

/// CR 116.2c, 611.2a: the cost that ends the effect `x`, on its first part. The engine asks for it by the
/// object in the effect's scope, and has that object lose the ability that made it.
pub(super) fn ends_when_paid(
    x: &Continuous,
    m: &gx_ir::cost::ManaCost,
    out: &mut [EffectPart],
) -> Result<(), Refusal> {
    if x.on != Recipient::Objects(ObjSet::One(ObjRef::Source)) {
        return Err("engine:effect on another object until paid".into());
    }
    if m.x != 0 || m.snow != 0 || !m.flex.is_empty() {
        return Err("engine:cost to end an effect".into());
    }
    let first = out.first_mut().ok_or("engine:effect parts")?;
    first.end_cost = Some(crate::layout::pips(m));
    Ok(())
}

/// `out` and then `more`, within one effect's [`SLOT`] parts.
pub(super) fn with_more(
    mut out: Vec<EffectPart>,
    mut more: Vec<EffectPart>,
) -> Result<Vec<EffectPart>, Refusal> {
    out.append(&mut more);
    // Wrong compile (scenario mutant): an effect that fills its places loses its last part.
    if out.len() == SLOT && crate::toggle::on("effect-last-part-dropped") {
        out.pop();
    }
    if out.len() > SLOT {
        return Err("engine:effect parts".into());
    }
    Ok(out)
}

/// The layer-6 part of an effect's keyword grant (CR 613.1f): a keyword
/// with no signature bit, or one the part cannot carry, refuses by name.
pub(super) fn granted_keyword(k: Keyword, st: &Subtypes) -> Result<EffectPart, Refusal> {
    match k {
        Keyword::Devoid => return Err("engine:granted devoid".to_owned()),
        // CR 702.16n: the static of an Aura alone says it.
        Keyword::ProtectionKeeps(..) | Keyword::ProtectionOutsideIdentity => {
            return Err("engine:granted protection quality".to_owned());
        }
        // CR 702.16a, 613.1f: a quality's filter id rides in the part.
        Keyword::ProtectionFrom(ref q) => {
            return Ok(EffectPart::new(
                Op::AddKeywords(crate::granted_protection::bits(q, st)?),
                false,
            ));
        }
        _ => {}
    }
    let m = granted_bits(k);
    if m == 0 {
        return Err("engine:keyword bit".to_owned());
    }
    Ok(EffectPart::new(Op::AddKeywords(m), false))
}
