//! `gx-front::lower::split`: split cards (CR 709) as whole cards.
//!
//! CR 709.1: a split card has two halves, each its own set of characteristics;
//! they lower as normal faces and ride in [`Lowered::faces`]. CR 709.4: off
//! the stack a split card has the combined characteristics of both halves;
//! face 0 is that combination ([`combine`]). CR 709.3: a half's spell ability
//! is that half's, so face 0 keeps none. CR 709.5: a Room's halves are
//! permanents; a Room lowers the same way, as `Layout::Room`. CR 702.127a: Aftermath
//! on the left half refuses (it is a right-half ability).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Lowered, Refusal, shape};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::card::Card;
use gx_ir::cost::ManaCost;
use gx_ir::keyword::Keyword;

/// CR 709.5: whether a face's reading has a permanent card type.
pub(super) fn has_permanent_type(card: &Value) -> bool {
    card.get("characteristics")
        .and_then(|c| c.get("card_types"))
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter_map(Value::str)
        .any(|t| {
            matches!(
                t,
                "Artifact" | "Creature" | "Enchantment" | "Land" | "Planeswalker" | "Battle"
            )
        })
}

/// CR 709.5: whether a face's reading is an enchantment with the Room subtype.
pub(super) fn is_room(card: &Value) -> bool {
    let has = |key: &str, want: &str| {
        card.get("characteristics")
            .and_then(|c| c.get(key))
            .and_then(Value::arr)
            .unwrap_or(&[])
            .iter()
            .filter_map(Value::str)
            .any(|t| t == want)
    };
    has("card_types", "Enchantment") && has("subtypes", "Room")
}

/// A judged split card (`out.card` is the left half, `out.faces` the right,
/// named `right_name`): the halves become `faces`, face 0 their combination.
pub(super) fn combine_card(mut out: Lowered) -> Result<Lowered, Vec<Refusal>> {
    let left = out.card.clone();
    let right = out.faces.pop().expect("a right half");
    // CR 702.127a: Aftermath is the right half's ability.
    if left
        .abilities
        .iter()
        .any(|a| matches!(a, Ability::Keyword(Keyword::Aftermath)))
    {
        return Err(vec![shape("aftermath left half")]);
    }
    out.card = combine(&left, &right).map_err(|r| vec![r])?;
    let right_name = out.face_names.pop().expect("a right half");
    let name = format!("{} // {right_name}", out.name);
    out.face_names = vec![core::mem::replace(&mut out.name, name), right_name];
    out.faces = vec![left, right];
    Ok(out)
}

fn union<T: PartialEq + Clone>(a: &[T], b: &[T]) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(a.len() + b.len());
    for x in a.iter().chain(b) {
        if !out.contains(x) {
            out.push(x.clone());
        }
    }
    out
}

/// Sums two halves' mana costs (CR 709.4b), `None` when neither has one.
/// Any u8 field or the flex side-list overflowing refuses `shape:split cost`.
fn sum_cost(a: Option<&ManaCost>, b: Option<&ManaCost>) -> Result<Option<ManaCost>, Refusal> {
    let (a, b) = match (a, b) {
        (None, None) => return Ok(None),
        (Some(a), None) => return Ok(Some(*a)),
        (None, Some(b)) => return Ok(Some(*b)),
        (Some(a), Some(b)) => (a, b),
    };
    let bad = || shape("split cost");
    let mut out = *a;
    for (o, p) in out.pips.iter_mut().zip(b.pips) {
        *o = o.checked_add(p).ok_or_else(bad)?;
    }
    out.generic = out.generic.checked_add(b.generic).ok_or_else(bad)?;
    out.snow = out.snow.checked_add(b.snow).ok_or_else(bad)?;
    out.x = out.x.checked_add(b.x).ok_or_else(bad)?;
    for pip in b.flex.iter() {
        if !out.flex.push(pip) {
            return Err(bad());
        }
    }
    Ok(Some(out))
}

/// Face 0 of a split card (CR 709.4): both halves' types, supertypes and
/// subtypes (left's first, no repeats, 709.4c), no power or toughness, the
/// summed cost (709.4b), and the halves' abilities in printed order without
/// either half's spell ability (709.3) or Fuse and Aftermath, a keyword once.
///
/// 709.4b's "sees the separate symbols" sentence has no reader today (no
/// effect counts a card's individual generic symbols off the battlefield); a
/// future reader of symbols reads the halves.
pub fn combine(left: &Card, right: &Card) -> Result<Card, Refusal> {
    let mut abilities: Vec<Ability> = Vec::new();
    for a in left.abilities.iter().chain(&right.abilities) {
        match a {
            Ability::Spell(_) => {}
            // Fuse and aftermath are the halves' (702.102a, 702.127a); the
            // compiler carries them as face 0's `split` byte, read off the halves.
            Ability::Keyword(Keyword::Fuse | Keyword::Aftermath) => {}
            Ability::Keyword(_) if abilities.contains(a) => {}
            _ => abilities.push(a.clone()),
        }
    }
    Ok(Card {
        types: if crate::toggle::on("split-types-left-only") {
            left.types.clone()
        } else {
            union(&left.types, &right.types)
        },
        supertypes: union(&left.supertypes, &right.supertypes),
        subtypes: union(&left.subtypes, &right.subtypes),
        cost: sum_cost(left.cost.as_ref(), right.cost.as_ref())?,
        pt: None,
        abilities,
        // The halves' paragraph numbers collide: none is kept (CR 709.3).
        paragraphs: Vec::new(),
        lights: 0,
        stickers: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_ir::cost::FlexPip;
    use gx_ir::filter::Colour;

    fn half(cost: Option<ManaCost>) -> Card {
        Card {
            cost,
            ..Card::default()
        }
    }

    #[test]
    fn a_costs_sum_and_overflow_refuses() {
        let a = ManaCost {
            generic: 200,
            ..ManaCost::default()
        };
        let b = ManaCost {
            generic: 55,
            ..ManaCost::default()
        };
        let c = combine(&half(Some(a)), &half(Some(b))).expect("fits").cost;
        assert_eq!(c.map(|m| m.generic), Some(255));
        let b = ManaCost {
            generic: 56,
            ..ManaCost::default()
        };
        assert_eq!(
            combine(&half(Some(a)), &half(Some(b))).unwrap_err(),
            "shape:split cost"
        );
        assert_eq!(combine(&half(None), &half(None)).expect("none").cost, None);
        assert_eq!(
            combine(&half(None), &half(Some(a))).expect("one").cost,
            Some(a)
        );
    }

    #[test]
    fn a_full_flex_list_refuses() {
        let mut m = ManaCost::default();
        for _ in 0..gx_ir::cost::MAX_FLEX {
            assert!(m.flex.push(FlexPip::Phyrexian(Colour::W)));
        }
        let one = {
            let mut o = ManaCost::default();
            o.flex.push(FlexPip::Phyrexian(Colour::U));
            o
        };
        assert_eq!(
            combine(&half(Some(m)), &half(Some(one))).unwrap_err(),
            "shape:split cost"
        );
    }
}
