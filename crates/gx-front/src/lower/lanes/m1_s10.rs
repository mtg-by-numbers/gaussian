//! `gx-front::lower::lanes::m1_s10`: the M1S-10 lane's lowering. A cast
//! restriction "cast only from your `n`-th turn on": a `CastingRule::Require`
//! of the negation of the caster's turns begun being `1..=m` lowers to
//! `Casting::OnlyAfterTurn(1 + m)` (CR 601.3, 117.1a). The lane keeps its
//! lowering in this one file (SEAM-M1); every other shape falls through to the
//! shared lowering and its refusal.
//!
//! Lowered, to `Casting::OnlyAfterTurn`: the card's `Casting` rule
//! `Require(Not(Compare(PlayerNumber { number: TurnsBegun, player:
//! AbilityController }, AnyOf([Compare Equal Constant k]*))))` when the k are
//! exactly `1..=m`, `m >= 1`: `1 + m`.
//!
//! "Cast this spell only during the declare attackers step and only if you've
//! been attacked this step" is the `Require` of exactly those two conditions,
//! `AllOf([Window(DeclareAttackers), PlayerState(AbilityController,
//! BeingAttacked)])` in either order: `Casting::OnlyWhenAttacked` (CR 601.3,
//! 508.1).
//!
//! Refused by shape, each counted under its own name: `shape:cast require
//! polarity` (a `Require` of the comparison itself, which requires those turns
//! instead of refusing them) and `shape:cast require` (another player, number,
//! test or a set with a gap).
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{Refusal, args, kind, shape};
use gx_ir::ability::Ability;
use gx_ir::casting::{Casting, CombatWindow};

/// The parser kinds this lane lowers (joined to `lower::lowered`): the rule
/// and the caster's turns-begun number. The `NumberTest::AnyOf` its own test
/// carries is exempted only inside the exact ability ([`exempt`]).
pub const KINDS: &[&str] = &["CastingRule::Require", "PlayerNumber::TurnsBegun"];

/// This lane's hooks: each set hook is asked before the shared lowering,
/// and its `None` leaves today's lowering and refusal.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// The one member of an object, and its value.
fn one(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k.as_str(), x)),
        _ => None,
    }
}

/// The ability under any presentation wrappers (CR 207.2c), as the shared
/// `ability` unwraps it after this hook.
pub(super) fn presented(mut a: &Value) -> &Value {
    while kind(a) == Some("WithPresentation") {
        a = args(a).get("ability").unwrap_or(&Value::Null);
    }
    a
}

/// The value of a field, or null.
fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether kind `k` inside ability `a` must not be refused: the
/// `NumberTest::AnyOf` the lane parses itself is lowered only here, so it is
/// exempted only inside this exact ability (CR 601.3, 117.1a).
fn exempt(a: &Value, k: &str) -> bool {
    let a = presented(a);
    if WINDOW_KINDS.contains(&k) {
        return kind(a) == Some("Casting")
            && one(args(a)).is_some_and(|(r, c)| r == "Require" && combat_window(c).is_some());
    }
    if matches!(k, "Condition::PlayerState" | "PlayerState::BeingAttacked") {
        return kind(a) == Some("Casting")
            && one(args(a)).is_some_and(|(r, c)| r == "Require" && when_attacked(c));
    }
    if k != "NumberTest::AnyOf" {
        return false;
    }
    if kind(a) != Some("Casting") {
        return false;
    }
    let Some(("Require", condition)) = one(args(a)) else {
        return false;
    };
    kind(condition) == Some("Not") && kind(args(condition)) == Some("Compare")
}

/// Lowered `TurnWindow::*` kind names exempted inside `Casting` / `Activated` limits.
pub(super) const WINDOW_KINDS: &[&str] = &[
    "TurnWindow::Combat",
    "TurnWindow::BeforeBlockersDeclared",
    "TurnWindow::BeforeCombatDamage",
    "TurnWindow::BeforeAttackersDeclared",
    "TurnWindow::AfterBlockersDeclared",
];

/// Lowered combat timing window (CR 506.8, 506.8a-506.8e, 506.8g), shared with `m1_t2`.
pub(super) fn combat_window(c: &Value) -> Option<CombatWindow> {
    let win = |v: &Value, n: &str| kind(v) == Some("Window") && args(v).str() == Some(n);
    let own =
        |v: &Value| kind(v) == Some("PlayerIsActive") && kind(args(v)) == Some("AbilityController");
    if win(c, "Combat") {
        return Some(CombatWindow::DuringCombat);
    }
    if win(c, "BeforeCombatDamage") {
        return Some(CombatWindow::BeforeCombatDamage);
    }
    let [a, b] = (kind(c) == Some("AllOf")).then(|| args(c).arr()).flatten()? else {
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

/// One ability: this lane's turns-begun cast restriction, else `None`.
fn ability(a: &Value) -> Answer<Ability> {
    let a = presented(a);
    if kind(a) != Some("Casting") {
        return None;
    }
    // The `CastingRule` is a serde-style one-member object, unlike the
    // `kind`/`args` nodes inside it (the pinned release's own encoding).
    let Some(("Require", condition)) = one(args(a)) else {
        // Every other cast rule is the shared casting family's.
        return None;
    };
    if when_attacked(condition) {
        return Some(Ok(Ability::Casting(Box::new(Casting::OnlyWhenAttacked))));
    }
    if let Some(w) = combat_window(condition) {
        return Some(Ok(Ability::Casting(Box::new(Casting::OnlyCombatWindow(w)))));
    }
    // `Not` is what makes it a refusal of those turns; a bare comparison
    // requires them, and any other condition is not this shape.
    match kind(condition) {
        Some("Not") => {}
        Some("Compare") => return Some(Err(shape("cast require polarity"))),
        _ => return Some(Err(shape("cast require"))),
    }
    let test = args(condition);
    if kind(test) != Some("Compare") {
        return Some(Err(shape("cast require")));
    }
    Some(after_turn(args(test)).map(|n| Ability::Casting(Box::new(Casting::OnlyAfterTurn(n)))))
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
