//! `gx-front::lower::lanes::m1p_costred`: the M1P-13b lane's lowering: a way
//! to cast that applies only while a condition holds (CR 601.2f, 118.7).
//!
//! A `Casting` ability `If { condition, rule }` (through any presentation
//! wrapper) lowers to `Casting::If(cond, rule)`: the condition by the shared
//! condition lowering (`flow::condition`), the rule by the casting family
//! (`casting::ability`). A condition that does not lower keeps its own
//! refusal; a rule the casting family does not lower (flash, another `If`)
//! keeps `shape:conditional cast cost`. What the engine takes of these is the
//! compile path's (`gx-compile::routine::m1p_costred`), which refuses the rest
//! by name.

use super::super::{Refusal, args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

/// The parser kinds this lane lowers (joined to `lower::lowered`): none past
/// the casting family's own `CastingRule::If`.
pub const KINDS: &[&str] = &[];

/// This lane's hooks: a conditional way to cast.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    ..Hooks::NONE
};

/// A `Casting` ability whose rule is `If`, else `None`.
fn ability(a: &Value) -> Answer<Ability> {
    let mut a = a;
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability")?;
    }
    if kind(a) != Some("Casting") {
        return None;
    }
    let x = args(a).get("If")?;
    Some(conditional(x))
}

/// `If { condition, rule }` to `Casting::If` (CR 601.2f).
fn conditional(x: &Value) -> Result<Ability, Refusal> {
    let bad = || shape("conditional cast cost");
    let cond = super::super::flow::condition(x.get("condition").ok_or_else(bad)?)?;
    let rule = x.get("rule").ok_or_else(bad)?;
    let rule = match super::super::casting::ability(rule) {
        Some(Ok(Ability::Casting(c))) => c,
        Some(Err(e)) => return Err(e),
        Some(Ok(_)) | None => return Err(bad()),
    };
    Ok(Ability::Casting(Box::new(Casting::If(
        Box::new(cond),
        rule,
    ))))
}
