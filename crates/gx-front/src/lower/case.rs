//! `gx-front::lower::case`: Case enchantment flattening (CR 720.1, 720.3a,
//! 720.3c).
//!
//! A Case face's ordinary abilities are its top-level abilities; one
//! top-level `Mystery` node (optionally wrapped in `WithPresentation`) holds
//! the "to solve" condition and the "solved" abilities. Lowering flattens
//! them into `Card::abilities` in this order: every ordinary ability, then
//! the to-solve trigger (CR 720.3a), then the solved abilities (CR 720.3c).
//! The indices ride beside the card in [`CaseMarks`].
//!
//! The to-solve trigger is an ordinary end-step trigger with no effect of its
//! own beyond its intervening condition: the engine reads the unsolved half of
//! CR 720.3a from the trigger's gate and solves the Case when it resolves.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, flow, kind, push_ability, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, Step, TriggerEvent};
use gx_ir::card::Card;
use gx_ir::effect::Body;
use gx_ir::filter::{CardType, PlayerRef, PlayerSet};

/// Where a Case face's two gated groups start in the flattened
/// `Lowered::card.abilities` (CR 720.3a, 720.3c).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CaseMarks {
    /// Index of the to-solve trigger (CR 720.3a).
    pub to_solve: u16,
    /// Index of the first solved ability; every ability from here on is
    /// solved-only (CR 720.3c).
    pub solved_first: u16,
}

/// The `Mystery` node's `args` if `a` (through any `WithPresentation`
/// wrapper) is one.
fn unwrap_mystery(mut a: &Value) -> Option<&Value> {
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    (kind(a) == Some("Mystery")).then(|| args(a))
}

/// Whether `card_json` has the Enchantment card type and exactly one
/// top-level `Mystery` node (CR 720.1).
pub(crate) fn is_case_face(card_json: &Value) -> bool {
    let has_enchantment = card_json
        .get("characteristics")
        .and_then(|ch| ch.get("card_types"))
        .and_then(Value::arr)
        .is_some_and(|ts| ts.iter().any(|t| t.str() == Some("Enchantment")));
    if !has_enchantment {
        return false;
    }
    let count = card_json
        .get("abilities")
        .and_then(Value::arr)
        .unwrap_or(&[])
        .iter()
        .filter(|a| unwrap_mystery(a).is_some())
        .count();
    count == 1
}

/// Flattens a Case face: its ordinary abilities, then the to-solve trigger,
/// then the solved abilities (CR 720.3a, 720.3c).
pub(crate) fn flatten_face(
    card: &mut Card,
    one_shot: bool,
    abilities: &[Value],
) -> Result<CaseMarks, Refusal> {
    if !card.is(CardType::Enchantment) {
        return Err("Layout::case".into());
    }
    let mut mystery: Option<&Value> = None;
    for a in abilities {
        if let Some(m) = unwrap_mystery(a) {
            if mystery.replace(m).is_some() {
                return Err("Layout::case".into());
            }
            continue;
        }
        push_ability(card, one_shot, a)?;
    }
    let Some(m) = mystery else {
        return Err("Layout::case".into());
    };
    let condition = m.get("condition").ok_or_else(|| shape("case condition"))?;
    let solved = m
        .get("abilities")
        .and_then(Value::arr)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| shape("case solved abilities"))?;
    let intervening = flow::intervening(condition).ok_or_else(|| shape("case condition"))??;
    let to_solve = u16::try_from(card.abilities.len()).map_err(|_| shape("case ability index"))?;
    card.abilities.push(Ability::Triggered {
        event: TriggerEvent::Step {
            step: Step::End,
            players: PlayerSet::One(PlayerRef::You),
        },
        body: Body {
            targets: Vec::new(),
            effects: vec![intervening],
            ..Default::default()
        },
    });
    let solved_first =
        u16::try_from(card.abilities.len()).map_err(|_| shape("case ability index"))?;
    for a in solved {
        push_ability(card, false, a)?;
    }
    Ok(CaseMarks {
        to_solve,
        solved_first,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn face(abilities: &str) -> Value {
        let src = format!(
            r#"{{"characteristics":{{"card_types":["Enchantment"]}},"abilities":{abilities}}}"#
        );
        crate::json::parse(src.as_bytes()).expect("json parses")
    }

    const MYSTERY: &str = r#"{"kind":"Mystery","args":{"condition":null,"abilities":[]}}"#;

    #[test]
    fn one_mystery_is_a_case_face_and_two_are_not() {
        assert!(is_case_face(&face(&format!("[{MYSTERY}]"))));
        let wrapped = format!(r#"[{{"kind":"WithPresentation","args":{{"ability":{MYSTERY}}}}}]"#);
        assert!(is_case_face(&face(&wrapped)));
        // CR 720.1: a Case has one to-solve condition.
        assert!(!is_case_face(&face(&format!("[{MYSTERY},{MYSTERY}]"))));
        assert!(!is_case_face(&face("[]")));
    }
}
