//! `gx-front::lower::class`: Class enchantment flattening (CR 717.1, 717.2a).
//!
//! A Class face's level-1 abilities are its ordinary top-level abilities; one
//! top-level `Ability::Class` node (optionally wrapped in `WithPresentation`)
//! holds levels 2..=N with each level's level-up cost and abilities. Lowering
//! flattens all abilities into `Card::abilities` in level order and records
//! each post-level-1 level's mana cost and starting ability index in
//! [`ClassLevel`] beside the card in [`super::Lowered`].
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, ability, args, kind, push_ability, shape};
use crate::json::Value;
use gx_ir::card::Card;
use gx_ir::cost::{CostPart, ManaCost};
use gx_ir::filter::CardType;

/// One Class level beyond level 1 (CR 717.2a): its level-up mana cost and the
/// index in `Lowered::card.abilities` where its abilities start.
///
/// Ability ranges in the flattened `card.abilities`:
/// - level 1: `0..levels[0].first`
/// - level `N` (`2 <= N <= levels.len()`):
///   `levels[N - 2].first..levels[N - 1].first`
/// - last level (`N == levels.len() + 1`):
///   `levels[N - 2].first..card.abilities.len()`
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClassLevel {
    /// Mana cost to activate this level bar.
    pub cost: ManaCost,
    /// Index of this level's first ability in the flattened `card.abilities`.
    pub first: u16,
}

/// Returns the `Class` node's `args` if `a` (through any `WithPresentation`
/// wrapper) is an `Ability::Class` node.
pub(crate) fn unwrap_class(mut a: &Value) -> Option<&Value> {
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    (kind(a) == Some("Class")).then(|| args(a))
}

/// Whether `card_json` has the Enchantment card type and exactly one
/// top-level `Ability::Class` node (CR 717.1).
pub(crate) fn is_class_face(card_json: &Value) -> bool {
    let has_enchantment = card_json
        .get("characteristics")
        .and_then(|ch| ch.get("card_types"))
        .and_then(Value::arr)
        .is_some_and(|ts| ts.iter().any(|t| t.str() == Some("Enchantment")));
    if !has_enchantment {
        return false;
    }
    let class_count = card_json
        .get("abilities")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter(|a| unwrap_class(a).is_some())
        .count();
    class_count == 1
}

/// Flattens a Class face's top-level abilities: all non-`Class` abilities form
/// level 1, and the single `Ability::Class` node's levels append levels `2..=N`
/// onto `card.abilities`, returning their [`ClassLevel`] descriptors.
pub(crate) fn flatten_face(
    card: &mut Card,
    one_shot: bool,
    abilities: &[Value],
) -> Result<Vec<ClassLevel>, Refusal> {
    if !card.is(CardType::Enchantment) {
        return Err("Layout::class".into());
    }
    let mut class_node: Option<&Value> = None;
    for a in abilities {
        if let Some(ca) = unwrap_class(a) {
            if class_node.replace(ca).is_some() {
                return Err("Layout::class".into());
            }
            continue;
        }
        push_ability(card, one_shot, a)?;
    }
    let Some(ca) = class_node else {
        return Err("Layout::class".into());
    };
    flatten(card, ca)
}

/// Flattens one `Ability::Class` node's levels onto `card.abilities` (after
/// level 1's abilities) and returns the [`ClassLevel`] entries for levels
/// `2..=N`.
fn flatten(card: &mut Card, class_args: &Value) -> Result<Vec<ClassLevel>, Refusal> {
    let raw_levels = class_args
        .get("levels")
        .and_then(Value::arr)
        .ok_or_else(|| shape("class levels"))?;
    if raw_levels.is_empty() {
        return Err(shape("class levels"));
    }
    let mut levels = Vec::with_capacity(raw_levels.len());
    for lv in raw_levels {
        let cost = level_cost(lv.get("cost").unwrap_or(&Value::Null))?;
        let first =
            u16::try_from(card.abilities.len()).map_err(|_| shape("class ability index"))?;
        let abs = lv
            .get("abilities")
            .and_then(Value::arr)
            .ok_or_else(|| shape("class level abilities"))?;
        for a in abs {
            push_ability(card, false, a)?;
        }
        levels.push(ClassLevel { cost, first });
    }
    Ok(levels)
}

fn level_cost(c: &Value) -> Result<ManaCost, Refusal> {
    let cost = ability::cost(c)?;
    match cost.parts.as_slice() {
        [CostPart::Mana(mana)] => Ok(*mana),
        _ => Err("engine:class cost".into()),
    }
}
