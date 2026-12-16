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
use gx_ir::arith::History;
use gx_ir::filter::{Filter, ObjRef};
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
    let one = inner(x, has_counter)?;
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
/// that [`conditional`] lowers.
pub(crate) fn lowers(mut a: &Value) -> bool {
    while kind(a) == Some("WithPresentation") {
        let Some(i) = args(a).get("ability") else {
            return false;
        };
        a = i;
    }
    kind(a) == Some("Conditional") && matches!(conditional(args(a)), Some(Ok(_)))
}
