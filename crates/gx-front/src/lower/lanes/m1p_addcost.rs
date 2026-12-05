//! `gx-front::lower::lanes::m1p_addcost`: the M1P-13a lane's lowering: a
//! cost the payer pays one way of several (CR 118.8, 601.2b).
//!
//! A `Choice` cost part lowers to `CostPart::OneOf`, each option by the shared
//! cost lowering (`ability::cost`), so an option with a part that does not
//! lower keeps that part's refusal. A spell's required additional cost whose
//! one part is such a choice ("as an additional cost to cast this spell,
//! sacrifice a creature or pay {3}{B}") lowers to `Casting::AdditionalCost`
//! with that one part; what the engine takes of it is the compile path's
//! (`gx-compile::routine::m1p_addcost`), which refuses the rest by name.

use super::super::{Refusal, args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::{Cost, CostPart};

/// The parser kinds this lane lowers (joined to `lower::lowered`).
pub const KINDS: &[&str] = &["CostPart::Choice"];

/// This lane's hooks: a choice of costs, and a spell's additional cost that
/// is one.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    cost_part: Some(cost_part),
    ..Hooks::NONE
};

/// `Choice [cost, ..]` to `CostPart::OneOf` (CR 118.8), else `None`.
fn cost_part(k: &str, a: &Value) -> Answer<CostPart> {
    (k == "Choice").then(|| one_of(a))
}

/// The options of a `Choice`, each a `Cost`; fewer than two refuse.
fn one_of(a: &Value) -> Result<CostPart, Refusal> {
    let opts = a
        .arr()
        .filter(|o| o.len() >= 2)
        .ok_or_else(|| shape("cost choice"))?;
    let opts = opts
        .iter()
        .map(super::super::ability::cost)
        .collect::<Result<Vec<Cost>, _>>()?;
    Ok(CostPart::OneOf(opts))
}

/// A `Casting` ability whose rule is a required additional cost, once, whose
/// one part is a `Choice`, else `None`.
fn ability(a: &Value) -> Answer<Ability> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Casting") {
        return None;
    }
    let x = args(a).get("AdditionalCost")?;
    let [part] = x.get("cost")?.get("parts")?.arr()? else {
        return None;
    };
    let (k, choice) = part.obj()?.first()?;
    if k != "Choice" {
        return None;
    }
    let once = x.get("repetition").and_then(Value::str) == Some("Once")
        && x.get("optional") == Some(&Value::Bool(false));
    Some(if once {
        one_of(choice).map(|p| {
            Ability::Casting(Box::new(Casting::AdditionalCost(Box::new(Cost {
                parts: vec![p],
            }))))
        })
    } else {
        Err(shape("additional cost parts"))
    })
}
