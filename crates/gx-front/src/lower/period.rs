//! `gx-front::lower::period`: the one reading of a time named on a card: a
//! part of a turn (CR 500.1, 506.8) and whose turn it is (CR 102.1).
//!
//! | Member | Read as |
//! |---|---|
//! | `Window(<name>)` | the part of the turn: a step, a combat phase, a time before or after a point |
//! | `Not(Window(Combat))` | every time but a combat phase's |
//! | `Window(Combat)` with one before or after its blockers | that part of any combat phase ([`part`]) |
//! | `PlayerIsActive(AbilityController)` | your turn |
//! | `ExistsPlayer { OpponentsOf(AbilityController), PlayerIsActive(Bound(0)) }` | an opponent's turn |
//! | an `AllOf` of these | both |
//! | `FirstDrawInOwnDrawStep(EventSubject)` | the first card its player draws in their draw step ([`cond`] alone) |
//!
//! [`window`] is the limit "cast this spell only" and "activate only" hold
//! (`casting::when`, `act_cond`); [`cond`] is the same time as a condition
//! (`flow::condition`). A window name no arm reads refuses in its reader.
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{args, kind};
use crate::json::Value;
use gx_ir::ability::Step;
use gx_ir::casting::{CombatWindow, Period, Turns};
use gx_ir::flow::Cond;

/// The name of a `Window` condition.
fn name(c: &Value) -> Option<&str> {
    (kind(c) == Some("Window")).then(|| args(c).str()).flatten()
}

/// Whose turn a condition asks for, and nothing else (CR 102.1).
fn turns(c: &Value) -> Option<Turns> {
    let a = args(c);
    match kind(c)? {
        "PlayerIsActive" if kind(a) == Some("AbilityController") => Some(Turns::Yours),
        "ExistsPlayer" => {
            let (who, is) = (a.get("players")?, a.get("condition")?);
            // The player the condition is asked of is the one it binds.
            let one = args(args(is)).int();
            let opponents = kind(who) == Some("OpponentsOf")
                && kind(args(who)) == Some("AbilityController")
                && kind(is) == Some("PlayerIsActive")
                && kind(args(is)) == Some("Bound")
                && one.is_some()
                && one == a.get("binding")?.int()
                && a.obj()?.len() == 3;
            opponents.then_some(Turns::Opponents)
        }
        _ => None,
    }
}

/// Whether the condition `c` is that it is an opponent's turn, and nothing else (CR 102.1).
pub(super) fn of_opponents(c: &Value) -> bool {
    turns(c) == Some(Turns::Opponents)
}

/// The part of the turn window `n` names alone (CR 500.1, 506.8).
fn period(n: &str) -> Option<Period> {
    Some(match n {
        "Combat" => Period::Combat,
        "NotCombat" => Period::NotCombat,
        "BeforeBlockersDeclared" => Period::BeforeBlockers,
        "BeforeEndOfCombatStep" => Period::BeforeEndOfCombat,
        "AfterUpkeep" => Period::AfterUpkeep,
        "BeforeEndStep" => Period::BeforeEndStep,
        "MainPhase" => Period::Main,
        "FirstCombat" => Period::FirstCombat,
        "BeforeAttackersDeclared" => Period::BeforeAttackers,
        "BeforeCombat" => Period::BeforeCombat,
        "AfterCombat" => Period::AfterCombat,
        "FirstEndStep" => Period::FirstEndStep,
        "ExtraTurn" => Period::ExtraTurn,
        _ => Period::Step(step(n)?),
    })
}

/// The one part of the turn the windows `names` name together, in the turns `whose` (CR 506.8, 506.8c): "during
/// combat before blockers are declared" is that part of any combat phase, where "before blockers are declared"
/// alone is a time before those of the first one.
fn part(names: &[&str], whose: Turns) -> Option<Period> {
    // Wrong lowering (scenario mutant, CR 506.8c): in a named player's turn the two are asked apart.
    let apart = whose != Turns::Any && crate::toggle::on("combat-part-apart-in-a-named-turn");
    match names {
        [n] => period(n),
        ["BeforeBlockersDeclared", "Combat"] if !apart => Some(Period::CombatBeforeBlockers),
        ["AfterBlockersDeclared", "Combat"] if !apart => Some(Period::CombatAfterBlockers),
        _ => None,
    }
}

/// The one step window `n` names (CR 500.1).
fn step(n: &str) -> Option<Step> {
    Some(match n {
        "UntapStep" => Step::Untap,
        "Upkeep" => Step::Upkeep,
        "DrawStep" => Step::Draw,
        "DeclareAttackers" => Step::DeclareAttackers,
        "DeclareBlockers" => Step::DeclareBlockers,
        "EndOfCombatStep" => Step::EndCombat,
        "EndStep" => Step::End,
        _ => return None,
    })
}

/// The windows condition `c` names, sorted, and whose turn it asks for: all
/// of them must hold. `None` when it asks anything else.
fn read(c: &Value) -> Option<(Vec<&str>, Turns)> {
    let all = match kind(c) {
        Some("AllOf") => args(c).arr()?,
        _ => std::slice::from_ref(c),
    };
    let (mut names, mut whose) = (Vec::new(), Turns::Any);
    for c in all {
        if let Some(n) = name(c) {
            names.push(n);
        } else if kind(c) == Some("Not") && name(args(c)) == Some("Combat") {
            names.push("NotCombat");
        } else if whose == Turns::Any {
            whose = turns(c)?;
        } else {
            return None;
        }
    }
    names.sort_unstable();
    Some((names, whose))
}

/// Whether `c` is `AnyOf([Window("BeforeCombat"), AllOf([Window("BeforeBlockersDeclared"), Window("Combat")])])`
/// in either order (CR 506.8b, 506.8c, 506.8e).
fn before_combat_or_blockers(c: &Value) -> bool {
    let Some([a, b]) = args(c).arr().filter(|_| kind(c) == Some("AnyOf")) else {
        return false;
    };
    let is_before = |v: &Value| name(v) == Some("BeforeCombat");
    let is_cb = |v: &Value| {
        read(v).is_some_and(|(ns, t)| {
            t == Turns::Any && ns.as_slice() == ["BeforeBlockersDeclared", "Combat"]
        })
    };
    (is_before(a) && is_cb(b)) || (is_before(b) && is_cb(a))
}

/// The time a cast or an activation is limited to (CR 506.8, 506.8a-506.8g,
/// 601.3, 602.5b), or `None` for a condition that asks anything else.
pub(super) fn window(c: &Value) -> Option<CombatWindow> {
    if before_combat_or_blockers(c) {
        return Some(CombatWindow::During(
            Period::BeforeCombatOrBeforeBlockers,
            Turns::Any,
        ));
    }
    let (names, whose) = read(c)?;
    Some(match (names.as_slice(), whose) {
        (["Combat"], Turns::Any) => CombatWindow::DuringCombat,
        (["BeforeCombatDamage"], Turns::Any) => CombatWindow::BeforeCombatDamage,
        (["BeforeAttackersDeclared"], Turns::Yours) => CombatWindow::YourTurnBeforeAttackers,
        ([], t) if t != Turns::Any => CombatWindow::During(Period::Turn, t),
        (_, t) => CombatWindow::During(part(&names, t)?, t),
    })
}

/// A window (with optional turn owner) for a static condition (`StaticCond::DuringWindow`).
pub(super) fn static_window(c: &Value) -> Option<(Period, Turns)> {
    let (names, whose) = read(c)?;
    let p = part(&names, whose)?;
    Some((p, whose))
}

/// "If it's your combat phase", "during your main phase" (CR 500.1, 603.4):
/// the condition of one window, alone or with whose turn it is, or `None` for
/// a condition without one. A step in any turn is [`Cond::DuringStep`].
pub(super) fn cond(c: &Value) -> Option<Cond> {
    // CR 504.1, 603.2: a time of the player who draws, not of a window.
    if kind(c) == Some("FirstDrawInOwnDrawStep") {
        return (kind(args(c)) == Some("EventSubject")).then_some(Cond::FirstStepDraw);
    }
    let (names, whose) = read(c)?;
    Some(match (part(&names, whose)?, whose) {
        (Period::Step(s), Turns::Any) => Cond::DuringStep(s),
        (p, t) => Cond::During(p, t),
    })
}
