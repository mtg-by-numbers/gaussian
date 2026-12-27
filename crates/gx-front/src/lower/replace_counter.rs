//! `gx-front::lower::replace_counter`: a counter-rider prevention that applies
//! "while it has a +1/+1 counter on it" (CR 615.1, 122.1).
//!
//! The ability is a `Conditional` whose `then` holds one `Replacement` and
//! whose condition is `ObjectMatches` of this permanent having more than 0
//! +1/+1 counters. The replacement lowers as it does unconditionally
//! ([`replace::ability`]); the condition then narrows its recipients to this
//! permanent while it has one, so it is tested as the damage would be dealt
//! (an `AllOf` of `SameObject(Source)` and `Counters`). Any other condition,
//! recipient or rider keeps the refusal. "During your turn" is a `Conditional`
//! of `PlayerIsActive` of the ability's controller around a prevention of all
//! damage to you or to this permanent: [`Repl::OnYourTurn`].
//!
//! Design: [02-ir-program-filters.md](../../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use super::{Refusal, args, kind, replace, shape};
use crate::json::Value;
use gx_ir::ability::{Ability, Repl};
use gx_ir::arith::{Expr, History};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerRef, PlayerSet, Prop};
use gx_ir::flow::Cond as FlowCond;
use gx_ir::value::{Cmp, Value as Num};

/// The counter-pool id of the +1/+1 counter (`gx_view::sba_cand::counter::PLUS_ONE`).
const PLUS_ONE: u8 = 1;

fn field<'a>(v: &'a Value, k: &str) -> &'a Value {
    v.get(k).unwrap_or(&Value::Null)
}

/// Whether `c` is "this permanent has a +1/+1 counter on it".
fn has_counter(c: &Value) -> bool {
    let f = field(args(c), "filter");
    let k = field(args(f), "kind")
        .get("PowerToughness")
        .and_then(Value::arr);
    kind(c) == Some("ObjectMatches")
        && kind(field(args(c), "object")) == Some("Source")
        && kind(f) == Some("Counters")
        && field(args(f), "comparison").str() == Some("Greater")
        && k.is_some_and(|a| a.len() == 2 && a.iter().all(|n| n.int() == Some(1)))
        && kind(field(args(f), "value")) == Some("Constant")
        && args(field(args(f), "value")).int() == Some(0)
}

/// Whether `c` is "it is your turn" (the ability's controller is the active player).
fn your_turn(c: &Value) -> bool {
    kind(c) == Some("PlayerIsActive") && kind(args(c)) == Some("AbilityController")
}

/// Whether `c` is an `ExistsPlayer` condition (some opponent did a thing this turn).
fn exists_player(c: &Value) -> bool {
    kind(c) == Some("ExistsPlayer")
}

/// A conditional battlefield entry grant gated on some opponent having lost life this turn: the
/// one grant `one` of a constant amount, the condition read as the object enters (CR 614.1c,
/// 614.12, 102.2, 119.3), so the amount is `Value::When`.
fn entry_while(c: &Value, one: &Value) -> Result<Ability, Refusal> {
    let cond = crate::lower::flow::condition(c)?;
    if !matches!(
        cond,
        FlowCond::OpponentHistory(History::LifeLost, Cmp::Ge, Num::Fixed(1))
    ) {
        return Err(shape("conditional entry"));
    }
    match super::enter::ability(args(one)) {
        Some(Ok(Ability::Enter(mut e))) => match e.grants.as_mut_slice() {
            [g] if matches!(g.amount, Num::Fixed(_)) => {
                g.amount = Num::When(Box::new(cond), Box::new(g.amount.clone()));
                Ok(Ability::Enter(e))
            }
            _ => Err(shape("conditional entry")),
        },
        Some(Err(r)) => Err(r),
        _ => Err(shape("conditional then")),
    }
}

/// The one replacement of a `Conditional`'s arguments `x` that is gated on
/// `gate` (the condition test).
fn inner(x: &Value, gate: fn(&Value) -> bool) -> Option<&Value> {
    let [one] = field(x, "then").arr()? else {
        return None;
    };
    let other = field(x, "otherwise");
    (gate(field(x, "condition"))
        && kind(one) == Some("Replacement")
        && (matches!(other, Value::Null) || other.arr().is_some_and(<[Value]>::is_empty)))
    .then_some(one)
}

/// Lowers the `Conditional` of arguments `x` to its replacement with the condition on its
/// recipients, or `None` when it is not this shape.
pub fn conditional(x: &Value) -> Option<Result<Ability, Refusal>> {
    if let Some(one) = inner(x, your_turn) {
        let lowered = replace::ability(args(one)).or_else(|| super::lanes::ability(one))?;
        return Some(lowered.and_then(|ab| match ab {
            Ability::Replacement(
                r @ Repl::PreventDamage {
                    sources: Filter::Any,
                    ..
                },
            ) => Ok(Ability::Replacement(Repl::OnYourTurn(Box::new(r)))),
            _ => Err(shape("conditional then")),
        }));
    }
    if let Some(one) = inner(x, exists_player) {
        return Some(entry_while(field(x, "condition"), one));
    }
    let Some(one) = inner(x, has_counter) else {
        return when_repl(x);
    };
    let lowered = replace::ability(args(one))?;
    Some(lowered.and_then(|ab| match ab {
        Ability::Replacement(Repl::PreventDamageCounters {
            objects: Filter::SameObject(ObjRef::Source),
            kind,
            rider,
        }) => Ok(Ability::Replacement(Repl::PreventDamageCounters {
            objects: Filter::AllOf(vec![
                Filter::SameObject(ObjRef::Source),
                Filter::Counters {
                    kind: PLUS_ONE,
                    cmp: Cmp::Gt,
                    value: Num::Fixed(0),
                },
            ]),
            kind,
            rider,
        })),
        _ => Err(shape("conditional then")),
    }))
}

/// Whether `a` (through any `WithPresentation`) is a conditional replacement
/// that [`conditional`] or `statics::conditional_list` lowers.
pub(crate) fn lowers(mut a: &Value) -> bool {
    while kind(a) == Some("WithPresentation") {
        let Some(i) = args(a).get("ability") else {
            return false;
        };
        a = i;
    }
    kind(a) == Some("Conditional")
        && (matches!(conditional(args(a)), Some(Ok(_)))
            || matches!(super::statics::conditional_list(a), Some(Ok(_))))
}

/// Whether `c` is a pure game-state test (no event subject or target; CR 614.1, 615.1, 611.3a).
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
        | FlowCond::CitysBlessing(PlayerRef::You)
        | FlowCond::Renowned => true,
        FlowCond::Not(inner) => state_cond(inner),
        _ => false,
    }
}

/// Lowers one battlefield `Replacement` `one` gated by condition `cond_v`
/// (negated when `invert` is set, for a `Conditional`'s `otherwise` arm).
pub(super) fn when_one(
    cond_v: &Value,
    one: &Value,
    invert: bool,
) -> Option<Result<Ability, Refusal>> {
    if kind(one) != Some("Replacement") || field(args(one), "active").str() != Some("Battlefield") {
        return None;
    }
    let mut cond = crate::lower::flow::condition(cond_v).ok()?;
    if invert {
        cond = match cond {
            FlowCond::Not(inner) => *inner,
            other => FlowCond::Not(Box::new(other)),
        };
    }
    let Ok(Ability::Replacement(r)) =
        replace::ability(args(one)).or_else(|| super::lanes::ability(one))?
    else {
        return None;
    };
    let ok = state_cond(&cond)
        && !matches!(
            r,
            Repl::SelfToLibraryShuffled { .. } | Repl::When { .. } | Repl::OnYourTurn(_)
        );
    ok.then(|| {
        Ok(Ability::Replacement(Repl::When {
            cond: Box::new(cond),
            repl: Box::new(r),
        }))
    })
}

/// A `Conditional` around one battlefield `Replacement` gated by [`state_cond`].
fn when_repl(x: &Value) -> Option<Result<Ability, Refusal>> {
    let [one] = field(x, "then").arr()? else {
        return None;
    };
    let other = field(x, "otherwise");
    if !(matches!(other, Value::Null) || other.arr().is_some_and(<[Value]>::is_empty)) {
        return None;
    }
    when_one(field(x, "condition"), one, false)
}
