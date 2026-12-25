//! `gx-front::lower::lanes::skip_step`: lasting step-skip static abilities on
//! permanents (CR 614.10; #7324, PR 2).
//!
//! Lowers an `Ordinary` static whose subject is its controller, that player's
//! opponents, or every player and whose sole change is `PlayerRule::Skip` of
//! `Untap`, `Upkeep`, or `Draw` into [`Repl::SkipStep`], as well as a
//! `Conditional` wrapper (optionally under `WithPresentation`, e.g. Hellbent)
//! around such a static gated on a pure game-state condition into
//! [`Repl::When`].
//!
//! Other `PlayerRule::Skip` shapes (multi-change statics, turn-bounded
//! `CreateContinuousEffect` skips, combat/main phases) return `None` and keep
//! their exact `PlayerRule::Skip` / `TurnSection::*` refusals.
//!
//! Design: [02-ir-program-filters.md](../../../../../docs/hld/02-ir-program-filters.md),
//! [07-replacement.md](../../../../../docs/hld/07-replacement.md); module map row
//! in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{Answer, Hooks};
use crate::json::Value;
use crate::lower::{args, kind};
use gx_ir::ability::{Ability, Repl, Step};
use gx_ir::arith::Expr;
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::flow::Cond as FlowCond;
use gx_ir::value::Value as Num;

/// No parser kind is globally claimed: `PlayerRule::Skip` and `TurnSection::*`
/// are exempted only inside abilities lowered by [`form`].
pub const KINDS: &[&str] = &[];

/// This lane's hooks.
pub const HOOKS: Hooks = Hooks {
    ability: Some(ability),
    exempt: Some(exempt),
    ..Hooks::NONE
};

/// Unwraps any outer `WithPresentation` wrappers.
fn unwrap_presentation(mut a: &Value) -> &Value {
    while kind(a) == Some("WithPresentation") {
        let Some(inner) = args(a).get("ability") else {
            break;
        };
        a = inner;
    }
    a
}

/// The one key of `v` and its value.
fn only(v: &Value) -> Option<(&str, &Value)> {
    match v.obj()? {
        [(k, x)] => Some((k.as_str(), x)),
        _ => None,
    }
}

/// The players a step skip binds: "you", "your opponents", or "each player".
fn who(p: &Value) -> Option<PlayerSet> {
    let you = || kind(args(p)) == Some("AbilityController");
    match kind(p)? {
        "One" if you() => Some(PlayerSet::One(PlayerRef::You)),
        "OpponentsOf" if you() => Some(PlayerSet::Opponents(PlayerRef::You)),
        "All" => Some(PlayerSet::All),
        _ => None,
    }
}

/// The beginning-phase step a `TurnSection` string names (CR 501-504).
fn step_of(s: &str) -> Option<Step> {
    match s {
        "Untap" => Some(Step::Untap),
        "Upkeep" => Some(Step::Upkeep),
        "Draw" => Some(Step::Draw),
        _ => None,
    }
}

/// Whether `v` is null or empty (for checking `Conditional.otherwise`).
fn is_inert(v: &Value) -> bool {
    matches!(v, Value::Null) || v.arr().is_some_and(<[Value]>::is_empty)
}

/// Pure game-state condition accepted on a conditional step skip (CR 611.3a, 614.10).
fn state_cond(c: &FlowCond) -> bool {
    match c {
        FlowCond::Compare(Num::Count(s), _, Num::Fixed(_))
        | FlowCond::Compare(Num::Fixed(_), _, Num::Count(s)) => matches!(&**s, ObjSet::Zone { .. }),
        FlowCond::Compare(Num::Expr(e), _, Num::Fixed(_))
        | FlowCond::Compare(Num::Fixed(_), _, Num::Expr(e)) => matches!(
            &**e,
            Expr::TurnHistory(PlayerSet::One(PlayerRef::You), _)
                | Expr::Life(PlayerRef::You)
                | Expr::LowestLife
                | Expr::Sum(Prop::Power, _)
                | Expr::Of(_, ObjRef::Source)
                | Expr::Players(PlayerSet::Opponents(PlayerRef::You))
        ),
        FlowCond::Is(ObjRef::Source | ObjRef::AttachedToSource, _)
        | FlowCond::MaxSpeed(PlayerRef::You)
        | FlowCond::Monarch(PlayerRef::You)
        | FlowCond::Renowned => true,
        FlowCond::Not(inner) => state_cond(inner),
        _ => false,
    }
}

/// An unconditional `Ordinary` static skipping a beginning-phase step.
fn static_form(a: &Value) -> Option<Repl> {
    if kind(a) != Some("Static") {
        return None;
    }
    let s = args(a);
    if s.obj()?.len() != 3 || kind(s) != Some("Ordinary") {
        return None;
    }
    let ("Players", players) = only(s.get("affected")?)? else {
        return None;
    };
    let [change] = s.get("changes")?.arr()? else {
        return None;
    };
    if kind(change) != Some("PlayerRule") {
        return None;
    }
    let ("Skip", section) = only(args(change))? else {
        return None;
    };
    Some(Repl::SkipStep {
        who: who(players)?,
        step: step_of(section.str()?)?,
    })
}

/// An unconditional or conditional lasting step skip.
fn form(a: &Value) -> Option<Repl> {
    let a = unwrap_presentation(a);
    if let Some(r) = static_form(a) {
        return Some(r);
    }
    if kind(a) != Some("Conditional") {
        return None;
    }
    let x = args(a);
    let entries = x.obj()?;
    if entries
        .iter()
        .any(|(k, v)| !matches!(k.as_str(), "condition" | "then" | "otherwise") && !is_inert(v))
    {
        return None;
    }
    if !is_inert(x.get("otherwise").unwrap_or(&Value::Null)) {
        return None;
    }
    let [one] = x.get("then")?.arr()? else {
        return None;
    };
    let inner = static_form(unwrap_presentation(one))?;
    let cond = crate::lower::flow::condition(x.get("condition")?).ok()?;
    state_cond(&cond).then(|| Repl::When {
        cond: Box::new(cond),
        repl: Box::new(inner),
    })
}

fn ability(a: &Value) -> Answer<Ability> {
    form(a).map(|r| Ok(Ability::Replacement(r)))
}

fn exempt(a: &Value, k: &str) -> bool {
    matches!(
        k,
        "PlayerRule::Skip" | "TurnSection::Untap" | "TurnSection::Upkeep" | "TurnSection::Draw"
    ) && form(a).is_some()
}
