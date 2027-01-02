//! `gx-compile::layout::statetrig`: a state trigger (`TriggerEvent::State`;
//! CR 603.8).
//!
//! The row is `On::State`, which hears no event: `gx-core::trigger::check_state` tests the row's
//! condition after each batch of events and pends the ability once; it does not pend again until it
//! has left the stack (CR 603.8).
//!
//! | State | Row |
//! |---|---|
//! | counters on the source, as many as a filter's threshold holds | [`cond::SOURCE`] with that filter |
//! | a count of objects against a number, with no "if" beside it | [`cond::COUNT`], the row an intervening "if" over that count makes ([`routine::trigger_cond_on`]) |
//! | any other | [`cond::TESTED`]: the ops the routine holds for the state and then for the ability's own intervening "if" ([`body`]) |
//!
//! As the ability resolves only its "if" is asked again, never its state (CR 603.4, 603.8): the
//! routine jumps over the state's ops (`routine::flow::cmps::on_event`).
//!
//! Refused by name: any other filter over the source (`engine:state trigger filter`), a turn limit
//! (`engine:state trigger with a limit`), an op the row cannot run ([`super::tested`]), and for a count
//! an opponents' set unless the test is "more than none" (`engine:state trigger opponent count`:
//! the count sums all opponents, CR 109.5).

use std::borrow::Cow;

use gx_ir::ability::TriggerEvent;
use gx_ir::arith::Expr;
use gx_ir::effect::{Body, Effect};
use gx_ir::filter::{Filter, ObjRef, ObjSet, PlayerSet, Relation};
use gx_ir::flow::Cond as C;
use gx_ir::value::{Cmp, Value};
use gx_prog::filter::atom::MAX_COUNTER_THRESHOLD;
use gx_prog::spell::{Cond, On, cond};

use crate::filter::{self, Refusal, Site, Subtypes};
use crate::routine;

/// Whether `pick` holds of `f` or a part of it.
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

/// The state `k` of more counters on the source than a filter's threshold holds (CR 122.1), as the
/// comparison the routine's ops make.
fn many(k: &C) -> Option<C> {
    let C::Is(ObjRef::Source, Filter::Counters { kind, cmp, value }) = k else {
        return None;
    };
    let there = Value::Expr(Box::new(Expr::CountersOn(Some(*kind), ObjRef::Source)));
    matches!(value, Value::Fixed(n) if *n > i32::from(MAX_COUNTER_THRESHOLD))
        .then(|| C::Compare(there, *cmp, value.clone()))
}

/// The row kind that asks the state `k`, or `None` when the routine's ops do.
fn plain(k: &C, st: &Subtypes) -> Result<Option<Cond>, Refusal> {
    Ok(match k {
        k if many(k).is_some() => None,
        C::Is(ObjRef::Source, f @ Filter::Counters { .. }) => Some(Cond {
            kind: cond::SOURCE,
            filter: filter::compile_with(f, Site::Other, st, filter::fills::STATE)?,
            ..Cond::default()
        }),
        C::Is(ObjRef::Source, _) => return Err("engine:state trigger filter".into()),
        // CR 607.2d: what the source chose is read by the ops.
        C::Compare(Value::Count(set), ..) if chosen(set) => None,
        C::Compare(Value::Count(set), op, Value::Fixed(n)) => Some(count(set, *op, *n, st)?),
        _ => None,
    })
}

/// Whether the objects counted are told by a colour the source chose.
fn chosen(set: &ObjSet) -> bool {
    matches!(set, ObjSet::Zone { filter, .. } if reads(filter, |x| matches!(x, Filter::ChosenColour)))
}

/// Whether the ability has an intervening "if" of its own.
fn has_if(b: &Body) -> bool {
    matches!(b.effects.first(), Some(Effect::Intervening(_)))
}

/// The body the routine of a trigger on `ev` is compiled from: a state no row kind asks alone stands
/// before the ability's own "if". A turn limit or a batch refuses: the row has neither.
pub(super) fn body<'a>(
    (ev, limited): (&TriggerEvent, bool),
    b: &'a Body,
    st: &Subtypes,
) -> Result<Cow<'a, Body>, Refusal> {
    let TriggerEvent::State(k) = ev else {
        return Ok(Cow::Borrowed(b));
    };
    if limited {
        return Err("engine:state trigger with a limit".into());
    }
    if plain(k, st)?.is_some() && !has_if(b) {
        return Ok(Cow::Borrowed(b));
    }
    let k = many(k).map_or_else(|| k.clone(), Box::new);
    let mut b = b.clone();
    b.effects.insert(0, Effect::Intervening(C::OnEvent(k)));
    Ok(Cow::Owned(b))
}

/// The row's condition for the state `k`, whose routine `c` is that of [`body`].
pub(super) fn row(k: &C, c: &routine::Compiled, st: &Subtypes) -> Result<Cond, Refusal> {
    if c.asks.is_some() {
        return super::tested::row(
            (On::State, &TriggerEvent::State(Box::new(k.clone()))),
            c,
            "engine:state trigger".into(),
        );
    }
    plain(k, st)?.ok_or_else(|| "engine:state trigger".into())
}
