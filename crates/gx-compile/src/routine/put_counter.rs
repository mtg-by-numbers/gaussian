//! `gx-compile::routine::put_counter`: "return it to the battlefield under
//! its owner's control with a counter on it" (CR 400.6, 110.2a, 122.6), the
//! returns of undying (CR 702.93a) and persist (CR 702.79a).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PutWithCounter { One(o), PlusOne \| MinusOne }`, `o` not a target | `PUT_ONTO_BATTLEFIELD o, ctx.controller, #(OWNER \| kind)` (in a `FOR_EACH_OBJ` over the graveyard for `SourceBecame`) | 400.6, 110.2a, 122.6 |
//! | any other set or counter kind | refused `engine:put with a counter` | - |
//!
//! The owner flag makes the engine put the card under its owner's control
//! whoever controls the ability (CR 110.2a, 108.3); the counter flag stages
//! the counter in the move's own batch, so the permanent enters with it
//! (CR 122.6, 614.1c) and no "a counter is put on it" follows the entry.

use super::{Compiled, Text, each_obj};
use crate::filter::Refusal;
use gx_ir::effect::Counter;
use gx_ir::filter::{ObjRef, ObjSet};

/// `PUT_ONTO_BATTLEFIELD`'s flag bits this lowering sets (`gx-core::exec::library::put_flag`).
pub mod flag {
    /// It enters with one +1/+1 counter (CR 122.6).
    pub const PLUS_ONE: u16 = 8;
    /// It enters with one -1/-1 counter (CR 122.6).
    pub const MINUS_ONE: u16 = 16;
    /// It enters under its owner's control, not the seat operand's (CR 110.2a).
    pub const OWNER: u16 = 32;
}

/// Compiles `PutWithCounter { set, counter }` into `t`.
pub(super) fn line(
    set: &ObjSet,
    counter: Counter,
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let kind = match counter {
        Counter::PlusOne => flag::PLUS_ONE,
        Counter::MinusOne => flag::MINUS_ONE,
        _ => return Err("engine:put with a counter".into()),
    };
    // A target put back would need its copy register followed (CR 608.2h).
    if !matches!(set, ObjSet::One(o) if !matches!(o, ObjRef::Target(_))) {
        return Err("engine:put with a counter".into());
    }
    let flags = flag::OWNER | kind;
    c.library = true;
    let alone = t.batched;
    each_obj(set, alone, true, t, c, |o| {
        format!("PUT_ONTO_BATTLEFIELD {o}, ctx.controller, #{flags}")
    })
}
