//! `gx-front::lower::lanes::m1p_costred`: the M1P-13b lane's lowering: a way
//! to cast that applies only while a condition holds (CR 601.2f, 118.7).
//!
//! A `Casting` ability `If { condition, rule }` (through any presentation
//! wrapper) lowers to `Casting::If(cond, rule)`: the condition by the shared
//! condition lowering (`flow::condition`), the rule by the casting family
//! (`casting::ability`), and flash with no additional cost by [`free_flash`].
//! A condition that does not lower keeps its own refusal; a rule the casting
//! family does not lower (another `If`) keeps `shape:conditional cast cost`. A `TargetsMatch` condition on the
//! spell itself ("if it targets a tapped creature") lowers to
//! `Cond::Is(Target(0), filter)`: target 0 of this spell passes the filter
//! (CR 601.2c, 601.2f); the compile path refuses a spell with another target
//! count. What the engine takes of these is the
//! compile path's (`gx-compile::routine::m1p_costred`), which refuses the rest
//! by name.

use super::super::{Refusal, args, kind, shape};
use super::{Answer, Hooks};
use crate::json::Value;
use gx_ir::ability::Ability;
use gx_ir::casting::Casting;

/// The parser kinds this lane lowers (joined to `lower::lowered`) past the
/// casting family's own `CastingRule::If`: the target condition, whose other
/// shapes keep `Condition::TargetsMatch` ([`targets_match`]).
pub const KINDS: &[&str] = &["Condition::TargetsMatch"];

/// This lane's hooks: a conditional way to cast, and census exemption for
/// "reveal your hand" inside a casting cost (`CostPart::RevealHand`).
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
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
    let c = x.get("condition").ok_or_else(bad)?;
    let cond = match kind(c) {
        Some("TargetsMatch") => targets_match(args(c))?,
        _ => super::super::flow::condition(c)?,
    };
    let rule = x.get("rule").ok_or_else(bad)?;
    let rule = match free_flash(rule) {
        Some(c) => c,
        None => match super::super::casting::ability(rule) {
            Some(Ok(Ability::Casting(c))) => c,
            Some(Err(e)) => return Err(e),
            Some(Ok(_)) | None => return Err(bad()),
        },
    };
    Ok(Ability::Casting(Box::new(Casting::If(
        Box::new(cond),
        rule,
    ))))
}

/// A flash permission with no added cost (CR 601.3d): flash for no pips, which
/// means something only under the condition around it.
fn free_flash(rule: &Value) -> Option<Box<Casting>> {
    let cost = rule.get("Flash")?.get("additional_cost");
    matches!(cost, None | Some(Value::Null)).then(|| Box::new(Casting::FlashFor(Vec::new())))
}

/// "If it targets a tapped creature" (CR 601.2c, 601.2f): the spell's own
/// target 0 passes the filter. Only the spell itself as the subject and a
/// permanent target lower; a spell target ("if it targets a blue spell") and
/// another subject keep their refusal.
fn targets_match(a: &Value) -> Result<gx_ir::flow::Cond, Refusal> {
    use gx_ir::filter::ObjRef;
    if kind(a.get("object").ok_or_else(|| shape("targets match"))?) != Some("Source")
        || kind(a) != Some("Permanent")
    {
        return Err("Condition::TargetsMatch".into());
    }
    let f = super::super::filter::filter(a.get("filter").ok_or_else(|| shape("targets match"))?)?;
    Ok(gx_ir::flow::Cond::Is(ObjRef::Target(0), f))
}

/// Exempts `Operation::Reveal` inside a `Casting`
/// ability when every occurrence belongs to a lowered `CostPart::RevealHand`.
fn exempt(mut cur: &Value, k: &str) -> bool {
    if k != "Operation::Reveal" {
        return false;
    }
    while kind(cur) == Some("WithPresentation") {
        let Some(inner) = args(cur).get("ability") else {
            return false;
        };
        cur = inner;
    }
    let rule = args(cur)
        .get("If")
        .and_then(|x| x.get("rule"))
        .unwrap_or_else(|| args(cur));
    let parts = rule
        .get("AlternativeCost")
        .or_else(|| rule.get("AdditionalCost").and_then(|c| c.get("cost")))
        .and_then(|c| c.get("parts"))
        .and_then(Value::arr);
    let Some(parts) = parts.filter(|_| kind(cur) == Some("Casting")) else {
        return false;
    };
    let is_rh = super::super::ability::is_reveal_hand_action;
    let m = parts
        .iter()
        .filter(|p| p.get("PlayerAction").is_some_and(is_rh))
        .count();
    let mut seen = [0usize; 2];
    if m > 0 {
        count_reveal_actions(cur, &mut seen);
    }
    m > 0 && seen == [m, m]
}

fn count_reveal_actions(v: &Value, seen: &mut [usize; 2]) {
    match v {
        Value::Arr(xs) => xs.iter().for_each(|x| count_reveal_actions(x, seen)),
        Value::Obj(kv) => {
            seen[1] += usize::from(kind(v) == Some("Reveal"));
            for (k, val) in kv {
                seen[0] += usize::from(k == "PlayerAction");
                count_reveal_actions(val, seen);
            }
        }
        _ => {}
    }
}
