//! `gx-front::lower::casting::when`: when a spell may be cast, and what a way to cast it asks
//! (CR 601.3, 601.2f, 118.7).
//!
//! | Parser kind | IR | CR |
//! |---|---|---|
//! | `Require` of `Not` of the caster's turns begun being `1..=m` | `Casting::OnlyAfterTurn(1 + m)` | 601.3, 117.1a |
//! | `Require` of the declare attackers step and "you've been attacked this step" | `Casting::OnlyWhenAttacked` | 601.3, 508.1 |
//! | `Require` of a window of the combat phase ([`window`]) | `Casting::OnlyCombatWindow` | 506.8 |
//! | `If { condition, rule }` | `Casting::If`, the condition by `flow::condition` and the rule by [`super::ability`] | 601.2f, 118.7 |
//! | such a condition `TargetsMatch` of the spell itself | `Cond::Is(Target(0), filter)`; the program refuses a spell with another target count | 601.2c |
//!
//! A `Require` of the comparison itself refuses `shape:cast require polarity`, any other
//! `shape:cast require`; a rule the family does not lower refuses `shape:conditional cast cost`.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use crate::json::Value;
use crate::lower::{Refusal, args, filter, flow, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, CombatWindow};

/// The value of a field, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Lowered combat timing window (CR 506.8, 506.8a-506.8e, 506.8g), a cast's and an activation's alike.
pub(in crate::lower) fn window(c: &Value) -> Option<CombatWindow> {
    let win = |v: &Value, n: &str| kind(v) == Some("Window") && args(v).str() == Some(n);
    let own =
        |v: &Value| kind(v) == Some("PlayerIsActive") && kind(args(v)) == Some("AbilityController");
    if win(c, "Combat") {
        return Some(CombatWindow::DuringCombat);
    }
    if win(c, "BeforeCombatDamage") {
        return Some(CombatWindow::BeforeCombatDamage);
    }
    let [a, b] = (kind(c) == Some("AllOf"))
        .then(|| args(c).arr())
        .flatten()?
    else {
        return None;
    };
    if (win(a, "AfterBlockersDeclared") && win(b, "Combat"))
        || (win(a, "Combat") && win(b, "AfterBlockersDeclared"))
    {
        return Some(CombatWindow::DuringCombatAfterBlockers);
    }
    if (win(a, "BeforeBlockersDeclared") && win(b, "Combat"))
        || (win(a, "Combat") && win(b, "BeforeBlockersDeclared"))
    {
        return Some(CombatWindow::DuringCombatBeforeBlockers);
    }
    ((win(a, "BeforeAttackersDeclared") && own(b)) || (own(a) && win(b, "BeforeAttackersDeclared")))
        .then_some(CombatWindow::YourTurnBeforeAttackers)
}

/// Whether `c` is "during the declare attackers step and you've been attacked
/// this step", nothing more and nothing less (CR 601.3, 508.1).
fn when_attacked(c: &Value) -> bool {
    let step = |v: &Value| kind(v) == Some("Window") && args(v).str() == Some("DeclareAttackers");
    let attacked = |v: &Value| {
        kind(v) == Some("PlayerState")
            && field(args(v), "state").str() == Some("BeingAttacked")
            && kind(field(args(v), "player")) == Some("AbilityController")
    };
    kind(c) == Some("AllOf")
        && matches!(args(c).arr(), Some([a, b])
            if (step(a) && attacked(b)) || (attacked(a) && step(b)))
}

/// `Require(condition)` (CR 601.3).
pub(super) fn require(condition: &Value) -> Result<Casting, Refusal> {
    if when_attacked(condition) {
        return Ok(Casting::OnlyWhenAttacked);
    }
    if let Some(w) = window(condition) {
        return Ok(Casting::OnlyCombatWindow(w));
    }
    // `Not` is what makes it a refusal of those turns; a bare comparison
    // requires them, and any other condition is not this shape.
    match kind(condition) {
        Some("Not") if kind(args(condition)) == Some("Compare") => {
            after_turn(args(args(condition))).map(Casting::OnlyAfterTurn)
        }
        Some("Compare") => Err(shape("cast require polarity")),
        _ => Err(shape("cast require")),
    }
}

/// The first turn the caster may cast from, from the `Compare` condition's
/// `{left, test}`: `1 + m` when `left` is the caster's turns begun and `test`
/// names exactly the turns `1..=m`, `m >= 1` (CR 601.3, 117.1a).
fn after_turn(c: &Value) -> Result<u8, Refusal> {
    let bad = || shape("cast require");
    let left = field(c, "left");
    if kind(left) != Some("PlayerNumber") {
        return Err(bad());
    }
    let pn = args(left);
    if field(pn, "number").str() != Some("TurnsBegun") {
        return Err(bad());
    }
    if kind(field(pn, "player")) != Some("AbilityController") {
        return Err(bad());
    }
    let test = field(c, "test");
    if kind(test) != Some("AnyOf") {
        return Err(bad());
    }
    let mut turns = Vec::new();
    for alt in args(test).arr().ok_or_else(bad)? {
        if kind(alt) != Some("Compare") {
            return Err(bad());
        }
        let a = args(alt);
        if field(a, "comparison").str() != Some("Equal") {
            return Err(bad());
        }
        let value = field(a, "value");
        if kind(value) != Some("Constant") {
            return Err(bad());
        }
        turns.push(
            args(value)
                .int()
                .and_then(|n| u8::try_from(n).ok())
                .ok_or_else(bad)?,
        );
    }
    turns.sort_unstable();
    let Some(&max) = turns.last() else {
        return Err(bad());
    };
    if turns != (1..=max).collect::<Vec<u8>>() {
        return Err(bad());
    }
    max.checked_add(1).ok_or_else(bad)
}

/// `If { condition, rule }` to `Casting::If` (CR 601.2f).
pub(super) fn conditional(x: &Value) -> Result<Casting, Refusal> {
    let bad = || shape("conditional cast cost");
    let c = x.get("condition").ok_or_else(bad)?;
    let cond = match kind(c) {
        Some("TargetsMatch") => targets_match(args(c))?,
        _ => flow::condition(c)?,
    };
    let rule = x.get("rule").ok_or_else(bad)?;
    let rule = match super::ability(rule) {
        _ if free_flash(rule) => Casting::FlashFor(Vec::new()).into(),
        Some(Ok(Ability::Casting(c))) => c,
        Some(Err(e)) => return Err(e),
        Some(Ok(_)) | None => return Err(bad()),
    };
    Ok(Casting::If(Box::new(cond), rule))
}

/// Whether `rule` is a flash permission with no added cost (CR 601.3d), which means something
/// only under the condition around it.
fn free_flash(rule: &Value) -> bool {
    let cost = rule.get("Flash").map(|f| f.get("additional_cost"));
    matches!(cost, Some(None | Some(Value::Null)))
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
    let f = filter::filter(a.get("filter").ok_or_else(|| shape("targets match"))?)?;
    Ok(gx_ir::flow::Cond::Is(ObjRef::Target(0), f))
}
