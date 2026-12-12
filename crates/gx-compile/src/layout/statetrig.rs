//! `gx-compile::layout::statetrig`: a state trigger (`TriggerEvent::State`;
//! CR 603.8).
//!
//! The row is `On::State`, which hears no event: `gx-core::trigger::check_state`
//! tests the row's condition whenever state-based actions are checked, and
//! pends the ability once; the ability does not pend again until it has left
//! the stack (CR 603.8). The condition is [`cond::SOURCE`] with the filter
//! the event names: the source, counting counters (`Filter::Counters`).
//!
//! A `StateCount` event (CR 603.8: a count of permanents, "when you control no
//! Islands") makes the row the very `cond::COUNT` an intervening "if" over that
//! count makes ([`routine::trigger_cond_on`]; "no other" is the `Source`
//! exclusion it re-attaches); `gx-core::trigger::program::state_holds` tests it
//! with the one evaluator intervening "if"s use.
//!
//! Refused by name: any other filter (`engine:state trigger filter`), and an
//! intervening "if" or a turn limit beside it (the row has one condition); for
//! a count: an opponents' set unless the test is "more than none"
//! (`engine:state trigger opponent count`, the count sums all opponents, CR
//! 109.5) and a chosen colour (`engine:state trigger chosen colour`).

use gx_ir::ability::TriggerEvent;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet, Relation};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::spell::{Cond, On, cond};

use crate::filter::{self, Refusal, Site, Subtypes};
use crate::routine;

/// Whether `f` names the opponents' permanents or a chosen colour: the first
/// sums all opponents, the second reads a choice the row cannot see.
fn reads(f: &Filter, pick: fn(&Filter) -> bool) -> bool {
    match f {
        Filter::AllOf(v) | Filter::AnyOf(v) => v.iter().any(|x| reads(x, pick)),
        Filter::Not(x) => reads(x, pick),
        x => pick(x),
    }
}

/// `f` without its "other than this" members (the wrong compile `state-count-
/// keeps-source`: "no other creatures" counts the source too, CR 109.2).
fn with_source(f: &Filter) -> Filter {
    match f {
        Filter::AllOf(v) => Filter::AllOf(
            v.iter()
                .filter(
                    |x| !matches!(x, Filter::Not(n) if **n == Filter::SameObject(ObjRef::Source)),
                )
                .map(with_source)
                .collect(),
        ),
        x => x.clone(),
    }
}

/// A count of permanents as a row: the shared intervening-"if" fold of the
/// same `Compare`, tested as a state (`On::State`).
fn count(set: &ObjSet, op: Cmp, n: i32, st: &Subtypes) -> Result<Cond, Refusal> {
    if let ObjSet::Zone {
        filter: f, players, ..
    } = set
    {
        if reads(f, |x| matches!(x, Filter::ChosenColour)) {
            return Err("engine:state trigger chosen colour".into());
        }
        // One opponent having that many is not all opponents having it
        // together; the two agree only for "more than 0" (CR 109.5).
        let some = matches!((op, n), (Cmp::Gt, 0) | (Cmp::Ge, 1));
        let opp = |x: &Filter| {
            matches!(
                x,
                Filter::Controller(r) | Filter::Owner(r) if *r != Relation::You
            )
        };
        // A graveyard names its players beside the filter (CR 404.1).
        let theirs = matches!(
            players,
            Some(PlayerSet::Opponents(_) | PlayerSet::OpponentsExcept(_))
        );
        if !some && (theirs || reads(f, opp)) {
            return Err("engine:state trigger opponent count".into());
        }
    }
    let set = match set {
        ObjSet::Zone {
            zone,
            players,
            filter,
        } if crate::toggle::on("state-count-keeps-source") => ObjSet::Zone {
            zone: *zone,
            players: *players,
            filter: with_source(filter),
        },
        x => x.clone(),
    };
    let body = Body {
        effects: vec![Effect::Intervening(C::Compare(
            Value::Count(Box::new(set)),
            op,
            Value::Fixed(n),
        ))],
        ..Body::default()
    };
    routine::trigger_cond_on(&body, On::State, st)
}

/// The counters filter of the state `f` (the event's filter with the source's
/// own identity peeled off), or `None` for any other shape.
fn counters(f: &Filter) -> Option<&Filter> {
    match f {
        Filter::AllOf(v) => match v.as_slice() {
            [
                c @ Filter::Counters { .. },
                Filter::SameObject(ObjRef::Source),
            ] => Some(c),
            _ => None,
        },
        _ => None,
    }
}

/// The row's condition: for a `State` event the source's counters test (`got`,
/// from the earlier steps, must be empty), else `got` unchanged.
pub(super) fn cond(
    ev: &TriggerEvent,
    got: (Cond, u8),
    st: &Subtypes,
) -> Result<(Cond, u8), Refusal> {
    if !matches!(ev, TriggerEvent::State(_) | TriggerEvent::StateCount(..)) {
        return Ok(got);
    }
    if got.0.kind != cond::NONE || got.1 != 0 {
        return Err("engine:state trigger with a condition".into());
    }
    let f = match ev {
        TriggerEvent::StateCount(set, op, n) => return Ok((count(set, *op, *n, st)?, 0)),
        TriggerEvent::State(f) => f,
        _ => return Ok(got),
    };
    let c = counters(f).ok_or_else(|| Refusal::from("engine:state trigger filter"))?;
    Ok((
        Cond {
            kind: cond::SOURCE,
            filter: filter::compile_with(c, Site::Other, st, filter::fills::STATE)?,
            ..Cond::default()
        },
        0,
    ))
}
