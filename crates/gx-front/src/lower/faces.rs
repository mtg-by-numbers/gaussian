//! `gx-front::lower::faces`: two-faced cards judged as whole cards, and the
//! colour indicator.
//!
//! CR 712.1: a double-faced card has a face on each side. CR 712.6 and 712.8:
//! the back face is its own set of characteristics, so each face lowers as a
//! normal face and the card carries the back face in [`Lowered::faces`].
//! The `transform`, `modal_dfc`, `adventure` (CR 716.1) and `split` (CR 709,
//! [`super::split`]) layouts with exactly two faces lower, a split card of two
//! Room enchantments as [`Layout::Room`] (CR 709.5), an `adventure` whose
//! inset carries the Omen subtype as [`Layout::Omen`] (CR 721.1); every other
//! multi-face layout keeps its one `Layout::<layout>` refusal. A `meld` record lowers as
//! [`Layout::Meld`] (CR 701.42, 712.1) with its partner and melded card named
//! ([`Lowered::meld`]).
//! A `flip` layout with two faces lowers as [`Layout::Flip`] (CR 710.1): face 1 is
//! the lower half, with the card's own mana cost (CR 710.1c).
//! A `prepare` layout with two faces lowers as [`Layout::Prepare`] (CR 723.1): the
//! card is its main face, and face 1 is the prepare spell, never cast from the
//! card (CR 723.3, 723.4).
//! CR 204.2: a colour indicator sets its face's colour; it lowers to
//! [`Ability::ColourIndicator`] as a WUBRG bit set.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md).

use super::{Lowered, Refusal, judge_as, shape, split};
use crate::census::Schema;
use crate::json::Value;
use crate::ogram::FaceRec;
use gx_ir::card::Layout;
use std::collections::BTreeSet;

/// The kinds that refuse one card, else its lowering. `faces` are the card's
/// face records in ascending `face_index` order.
pub fn judge_card(schema: &Schema, faces: &[&FaceRec]) -> Result<Lowered, Vec<Refusal>> {
    let [front, rest @ ..] = faces else {
        return Err(vec!["Layout::missing".into()]);
    };
    // CR 701.42b, 201.2a: the one name a lowered card may test is its meld partner's, since
    // the compiler reads that name from the program's pair and holds no other.
    // Another card's name test lowers as before: the compiler refuses a name outside a meld set.
    let partner = front.meld.as_ref().map(|m| m.0.as_str());
    if front.layout == "meld"
        && faces
            .iter()
            .any(|f| super::meld::foreign_name(&f.card, partner))
    {
        return Err(vec![shape("name filter")]);
    }
    if rest.is_empty() {
        // CR 701.42, 712.1: a meld card, and the card two of them make, is one record each;
        // the partner and the melded card come from the record's context.
        let meld = front.layout == "meld";
        let mut one = judge_as(schema, front, meld)?;
        mark_own_name(&mut one);
        if meld {
            one.layout = Layout::Meld;
            one.meld = front.meld.clone();
        }
        return Ok(one);
    }
    let layout = match (front.layout.as_str(), rest.len()) {
        ("transform", 1) => Layout::Transforming,
        ("modal_dfc", 1) => Layout::Modal,
        ("flip", 1) => Layout::Flip,
        ("adventure", 1) => {
            let inset = subtypes(&rest[0].card);
            // CR 721.1: an Omen's inset carries the Omen subtype.
            if inset.contains(&"Omen") {
                Layout::Omen
            } else if inset.contains(&"Adventure") {
                // CR 716.1: an Adventurer's inset is an Adventure.
                Layout::Adventure
            } else {
                return Err(vec![shape("adventure inset")]);
            }
        }
        ("adventure", _) => return Err(vec![shape("adventure faces")]),
        // CR 723.1: a prepare card's second face is its prepare spell.
        ("prepare", 1) => {
            if !is_spell(&rest[0].card) {
                return Err(vec![shape("prepare spell")]);
            }
            Layout::Prepare
        }
        ("prepare", _) => return Err(vec![shape("prepare faces")]),
        // CR 709.5: a split card whose halves are Room enchantments is a Room.
        ("split", 1) => match faces
            .iter()
            .filter(|f| split::has_permanent_type(&f.card))
            .count()
        {
            0 => Layout::Split,
            2 if faces.iter().all(|f| split::is_room(&f.card)) => Layout::Room,
            _ => return Err(vec![shape("room halves")]),
        },
        ("split", _) => return Err(vec![shape("split faces")]),
        _ => return Err(vec![format!("Layout::{}", front.layout)]),
    };
    // CR 712.1: judge both faces, report the union of their refusals.
    let judged: Vec<_> = faces.iter().map(|f| judge_as(schema, f, true)).collect();
    let mut refusals = BTreeSet::new();
    for j in &judged {
        if let Err(ks) = j {
            refusals.extend(ks.iter().cloned());
        }
    }
    if !refusals.is_empty() {
        return Err(refusals.into_iter().collect());
    }
    let mut judged = judged.into_iter().flatten();
    let mut out = judged.next().expect("a front face");
    for back in judged {
        out.face_names.push(back.name);
        out.kinds.extend(back.kinds);
        out.faces.push(back.card);
    }
    out.layout = layout;
    keep_cost(&mut out);
    if matches!(layout, Layout::Split | Layout::Room) {
        return split::combine_card(out);
    }
    Ok(out)
}

/// CR 710.1c: flipping changes neither colour nor mana cost, and the lower half of a
/// flip card prints none: it has the card's.
fn keep_cost(l: &mut Lowered) {
    if l.layout == Layout::Flip && !crate::toggle::on("lower-half-has-no-cost") {
        for lower in &mut l.faces {
            lower.cost.clone_from(&l.card.cost);
        }
    }
}

/// How many release face records `l` lowered from: a split card's face 0 is
/// built from its halves (CR 709.4) and has none of its own.
pub fn records(l: &Lowered) -> usize {
    if matches!(l.layout, Layout::Split | Layout::Room) {
        l.faces.len()
    } else {
        l.faces.len() + 1
    }
}

/// Rewrites `Filter::Named(card.name)` inside `GainKeywordsOf` to `SharesNameWith(Source)`
/// so the compiler knows the exclusion names the source's own printed name.
fn mark_own_name(one: &mut Lowered) {
    use gx_ir::ability::Ability;
    use gx_ir::change::Change;
    use gx_ir::filter::{Filter, ObjRef, ObjSet};
    fn rewrite(f: &mut Filter, own: &str) {
        match f {
            Filter::Named(n) if n == own => *f = Filter::SharesNameWith(ObjRef::Source),
            Filter::Not(inner) => rewrite(inner, own),
            Filter::AllOf(v) | Filter::AnyOf(v) => v.iter_mut().for_each(|x| rewrite(x, own)),
            _ => {}
        }
    }
    let own = one.name.clone();
    for a in &mut one.card.abilities {
        if let Ability::Static(s) = a {
            for c in &mut s.changes {
                if let Change::GainKeywordsOf(of) = c
                    && let ObjSet::Zone { filter, .. } = &mut of.set
                {
                    rewrite(filter, &own);
                }
            }
        }
    }
}

/// Whether a face's reading is an instant or a sorcery (CR 723.1, 716.1).
fn is_spell(card: &Value) -> bool {
    card.get("characteristics")
        .and_then(|c| c.get("card_types"))
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter_map(Value::str)
        .any(|t| matches!(t, "Instant" | "Sorcery"))
}

/// The subtype names of a face's reading.
fn subtypes(card: &Value) -> Vec<&str> {
    card.get("characteristics")
        .and_then(|c| c.get("subtypes"))
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter_map(Value::str)
        .collect()
}

/// CR 204.2: the WUBRG bit set of a face's colour indicator, `None` when it
/// has none. The release writes colour names or letters.
pub(super) fn indicator_bits(card: &Value) -> Result<Option<u8>, Refusal> {
    let ind = card
        .get("characteristics")
        .and_then(|c| c.get("color_indicator"));
    let Some(arr) = ind.and_then(Value::arr).filter(|a| !a.is_empty()) else {
        return match ind {
            None => Ok(None),
            Some(v) if v.is_null() || v.arr().is_some_and(<[_]>::is_empty) => Ok(None),
            Some(_) => Err(shape("colour indicator")),
        };
    };
    let mut bits = 0u8;
    for c in arr {
        bits |= match c.str() {
            Some("White" | "W") => 1,
            Some("Blue" | "U") => 1 << 1,
            Some("Black" | "B") => 1 << 2,
            Some("Red" | "R") => 1 << 3,
            Some("Green" | "G") => 1 << 4,
            _ => return Err(shape("colour indicator")),
        };
    }
    Ok(Some(bits))
}
