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

use super::{Compiled, Text, amount, counter, each_obj_ops, mill_this_way, player};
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

/// The controller a front end writes for "under its owner's control" over a
/// moved set: each member enters under its own owner (CR 110.2a, 108.3). It
/// stands for the owner of the card the source became, which no moved-set
/// arrival otherwise names.
pub const OWNER_EACH: PlayerRef = PlayerRef::OwnerOf(ObjRef::SourceCard);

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
        } => {
            // The put of a search's find records its card itself.
            let found = matches!(set, ObjSet::Found(_));
            let made = if found {
                None
            } else {
                super::results::arriving(t)?
            };
            line_with(set, (*controller, *tapped), (*counter, count), c, t)?;
            super::results::arrived(made, c, t)
        }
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
    let enter = super::entering::take(t);
    let flags = flag::OWNER | kind;
    c.library = true;
    let alone = t.batched;
    each_obj_ops(set, (alone, true, !enter.is_empty()), t, c, |o, lines| {
        lines.push(format!(
            "PUT_ONTO_BATTLEFIELD {o}, ctx.controller, #{flags}"
        ));
        super::entering::with(&enter, o, lines);
    })
}

/// Compiles `PutOntoBattlefieldWithCounters` over `ObjSet::Found(0)` (the live
/// search's set `s0`, CR 701.23a, 122.6, 614.1c), recording the put card when a
/// later instruction reads it (`this_way.read`, CR 400.7, 608.2c).
fn put_found_with(
    (controller, tap): (PlayerRef, u16),
    (enter_id, n): (u16, &str),
    enter: &[super::entering::Enters],
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    if !super::library::searched(t) {
        return Err("compile:selected without search".into());
    }
    let read = t.this_way.read();
    if read && (t.batched || super::library::found_max(t) != Some(1)) {
        return Err("engine:found read of several cards".into());
    }
    let who = player(&controller, t)?;
    let reg = if read {
        let r = t.reg()?;
        t.lines.push(format!("LOAD r{r}, #0"));
        Some(r)
    } else {
        None
    };
    let mark = t.next;
    let r = match reg {
        Some(r) => r,
        None => t.reg()?,
    };
    if !t.batched {
        t.lines.push("BATCH_OPEN".into());
    }
    let head = t.pc();
    t.lines.push(String::new());
    t.lines
        .push(format!("PUT_ONTO_BATTLEFIELD r{r}, {who}, #{tap}"));
    t.lines.push(format!("ADD_COUNTERS r{r}, #{enter_id}, {n}"));
    super::entering::with(enter, &format!("r{r}"), &mut t.lines);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    if !t.batched {
        t.lines.push("BATCH_CLOSE".into());
    }
    if let Some(l) = t.lines.get_mut(head) {
        *l = format!("FOR_EACH_IN r{r}, s0, #{end}");
    }
    if let Some(r) = reg {
        let yes = t.reg()?;
        let f = super::filter_ref(
            c,
            &gx_ir::filter::Filter::Zone(gx_ir::filter::Zone::Battlefield),
            t,
        )?;
        t.lines.push(format!("TEST r{yes}, {f}, r{r}"));
        let at = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!("LOAD r{r}, #0"));
        let after = t.pc();
        t.lines[at] = format!("JUMP_IF r{yes}, #{after}");
        super::results::leave(t, t.this_way.at, super::results::Place::Card(r));
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    t.clear_found();
    Ok(())
}

/// Compiles `PutOntoBattlefieldWithCounters` into `t` (CR 110.2a, 122.1,
/// 122.6, 400.6, 608.2c).
pub(super) fn line_with(
    set: &ObjSet,
    (controller, tapped): (PlayerRef, bool),
    (kind, count): (Counter, &Value),
    c: &mut Compiled,
    t: &mut Text<'_>,
) -> Result<(), Refusal> {
    let enter = super::entering::take(t);
    let id = counter::of(kind, t.st)?;
    let enter_id = u16::from(id) | flag::ENTERING;
    let n = amount(count, c, t)?;
    let tap = if tapped { flag::TAPPED } else { 0 };
    c.library = true;
    // CR 701.23a, 122.6: put the search's found card(s) onto the battlefield
    // entering with counters, then clear `found_live`.
    if matches!(set, ObjSet::Found(0)) {
        return put_found_with((controller, tap), (enter_id, &n), &enter, c, t);
    }
    // Each member of a moved or held set returns under its own owner (CR 110.2a, 400.7j).
    if controller == OWNER_EACH {
        let flags = tap | flag::OWNER;
        if let Some((k, f)) = super::results::as_set(set, t) {
            return mill_this_way::each_moved_ops(k, f, !t.batched, c, t, |o, lines| {
                lines.push(format!(
                    "PUT_ONTO_BATTLEFIELD {o}, ctx.controller, #{flags}"
                ));
                lines.push(format!("ADD_COUNTERS {o}, #{enter_id}, {n}"));
                super::entering::with(&enter, o, lines);
            });
        }
        if *set == ObjSet::Held {
            return each_obj_ops(set, (t.batched, true, true), t, c, |o, lines| {
                lines.push(format!(
                    "PUT_ONTO_BATTLEFIELD {o}, ctx.controller, #{flags}"
                ));
                lines.push(format!("ADD_COUNTERS {o}, #{enter_id}, {n}"));
                super::entering::with(&enter, o, lines);
            });
        }
        return Err("engine:put with a counter".into());
    }
    let who = player(&controller, t)?;
    let alone = t.batched;
    if let Some(r) = t.pin_returned(set)? {
        if let Some(cards) = super::follow::both_cards(set, t)? {
            let s = super::sacrifice::free_set(t, "returned")?;
            t.note_returned_set(s);
            t.lines.push(format!("COLLECT_NEXT s{s}"));
            t.lines.push("BATCH_OPEN".into());
            super::follow::each_card(&cards, t, |o, lines| {
                lines.push(format!("PUT_ONTO_BATTLEFIELD {o}, {who}, #{tap}"));
                lines.push(format!("ADD_COUNTERS {o}, #{enter_id}, {n}"));
                super::entering::with(&enter, o, lines);
            });
            t.lines.push("BATCH_CLOSE".into());
            return Ok(());
        }
        return each_obj_ops(set, (false, true, true), t, c, |o, lines| {
            lines.push(format!("LOAD r{r}, {o}"));
            lines.push(format!("PUT_ONTO_BATTLEFIELD r{r}, {who}, #{tap}"));
            lines.push(format!("ADD_COUNTERS r{r}, #{enter_id}, {n}"));
            super::entering::with(&enter, &format!("r{r}"), lines);
        });
    }
    each_obj_ops(set, (alone, true, true), t, c, |o, lines| {
        lines.push(format!("PUT_ONTO_BATTLEFIELD {o}, {who}, #{tap}"));
        lines.push(format!("ADD_COUNTERS {o}, #{enter_id}, {n}"));
        super::entering::with(&enter, o, lines);
    })
}
