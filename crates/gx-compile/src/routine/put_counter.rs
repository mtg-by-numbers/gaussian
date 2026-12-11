//! `gx-compile::routine::put_counter`: "return it to the battlefield under
//! its owner's control with a counter on it" (CR 400.6, 110.2a, 122.6), the
//! returns of undying (CR 702.93a) and persist (CR 702.79a), and general
//! `PutOntoBattlefieldWithCounters` arrivals (CR 110.2a, 122.1, 122.6, 400.6, 608.2c).
//!
//! | IR | Ops | CR |
//! |---|---|---|
//! | `PutWithCounter { One(o), PlusOne \| MinusOne }`, `o` not a target | `PUT_ONTO_BATTLEFIELD o, ctx.controller, #(OWNER \| kind)` (in a `FOR_EACH_OBJ` over the graveyard for `SourceBecame`) | 400.6, 110.2a, 122.6 |
//! | `PutOntoBattlefieldWithCounters { set, controller, tapped, counter, count }` | `BATCH_OPEN`; `PUT_ONTO_BATTLEFIELD o, who, #tap` + `ADD_COUNTERS o, #(id \| ENTERING), count`; `BATCH_CLOSE` | 110.2a, 122.1, 122.6, 400.6, 608.2c |
//! | any other set or counter kind | refused `engine:put with a counter` | - |
//!
//! The owner flag makes the engine put the card under its owner's control
//! whoever controls the ability (CR 110.2a, 108.3); the counter flag stages
//! the counter in the move's own batch, so the permanent enters with it
//! (CR 122.6, 614.1c) and no "a counter is put on it" follows the entry.

use super::{Compiled, Text, amount, counter, each_obj, each_obj_ops, player};
use crate::filter::Refusal;
use gx_ir::effect::{Counter, Effect};
use gx_ir::filter::{ObjRef, ObjSet, PlayerRef};
use gx_ir::value::Value;

/// `PUT_ONTO_BATTLEFIELD`'s flag bits this lowering sets (`gx-core::exec::library::put_flag`).
pub mod flag {
    /// It enters tapped (CR 614.1d).
    pub const TAPPED: u16 = 1;
    /// It enters with one +1/+1 counter (CR 122.6).
    pub const PLUS_ONE: u16 = 8;
    /// It enters with one -1/-1 counter (CR 122.6).
    pub const MINUS_ONE: u16 = 16;
    /// It enters under its owner's control, not the seat operand's (CR 110.2a).
    pub const OWNER: u16 = 32;
    /// `ADD_COUNTERS` entering flag (`gx-core::exec::ENTERING_COUNTER`, CR 122.6).
    pub const ENTERING: u16 = 0x100;
}

/// Dispatches `PutWithCounter` and `PutOntoBattlefieldWithCounters` into `t`.
pub(super) fn effect(e: &Effect, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::PutWithCounter { set, counter } => line(set, *counter, c, t),
        Effect::PutOntoBattlefieldWithCounters {
            set,
            controller,
            tapped,
            counter,
            count,
        } => line_with(set, (*controller, *tapped), (*counter, count), c, t),
        _ => Err("compile:not a put_counter line".into()),
    }
}

/// Compiles `PutWithCounter { set, counter }` into `t`.
fn line(set: &ObjSet, counter: Counter, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    let kind = match counter {
        Counter::PlusOne => flag::PLUS_ONE,
        Counter::MinusOne => flag::MINUS_ONE,
        _ => return Err("engine:put with a counter".into()),
    };
    // A target put back would need its copy register followed (CR 608.2h).
    if !matches!(set, ObjSet::Held)
        && !matches!(set, ObjSet::One(o) if !matches!(o, ObjRef::Target(_)))
    {
        return Err("engine:put with a counter".into());
    }
    let flags = flag::OWNER | kind;
    c.library = true;
    let alone = t.batched;
    each_obj(set, alone, true, t, c, |o| {
        format!("PUT_ONTO_BATTLEFIELD {o}, ctx.controller, #{flags}")
    })
}

/// Compiles `PutOntoBattlefieldWithCounters` into `t` (CR 110.2a, 122.1,
/// 122.6, 400.6, 608.2c).
fn line_with(
    set: &ObjSet,
    (controller, tapped): (PlayerRef, bool),
    (kind, count): (Counter, &Value),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let id = counter::of(kind)?;
    let enter_id = u16::from(id) | flag::ENTERING;
    let who = player(&controller, t)?;
    let n = amount(count, c, t)?;
    let tap = if tapped { flag::TAPPED } else { 0 };
    c.library = true;
    let alone = t.batched;
    each_obj_ops(set, (alone, true, true), t, c, |o, lines| {
        lines.push(format!("PUT_ONTO_BATTLEFIELD {o}, {who}, #{tap}"));
        lines.push(format!("ADD_COUNTERS {o}, #{enter_id}, {n}"));
    })
}
