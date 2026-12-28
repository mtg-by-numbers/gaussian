//! `gx-front::lower::lanes::m1p_addcost`: the M1P-13a lane's lowering: a
//! cost the payer pays one way of several (CR 118.8, 601.2b).
//!
//! A spell's required additional cost whose
//! one part is such a choice (an additional cost of a sacrifice or a mana
//! payment) lowers to `Casting::AdditionalCost`
//! with that one part; what the engine takes of it is the compile path's
//! (`gx-compile::routine::m1p_addcost`), which refuses the rest by name.

use super::super::ability::one_of;
use super::super::{args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;
use gx_ir::cost::Cost;

/// This lane's hook: a spell's additional cost that is a choice of costs.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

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
