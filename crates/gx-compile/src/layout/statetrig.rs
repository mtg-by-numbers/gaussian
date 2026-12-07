//! `gx-compile::layout::statetrig`: a state trigger (`TriggerEvent::State`;
//! CR 603.8).
//!
//! The row is `On::State`, which hears no event: `gx-core::trigger::check_state`
//! tests the row's condition whenever state-based actions are checked, and
//! pends the ability once; the ability does not pend again until it has left
//! the stack (CR 603.8). The condition is [`cond::SOURCE`] with the filter
//! the event names: the source, counting counters (`Filter::Counters`).
//!
//! Refused by name: any other filter (`engine:state trigger filter`), and an
//! intervening "if" or a turn limit beside it (the row has one condition).

use gx_ir::ability::TriggerEvent;
use gx_ir::filter::{Filter, ObjRef};
use gx_prog::spell::{Cond, cond};

use crate::filter::{self, Refusal, Site, Subtypes};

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
    let TriggerEvent::State(f) = ev else {
        return Ok(got);
    };
    if got.0.kind != cond::NONE || got.1 != 0 {
        return Err("engine:state trigger with a condition".into());
    }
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
