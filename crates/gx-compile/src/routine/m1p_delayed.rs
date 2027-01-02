//! `gx-compile::routine::m1p_delayed`: the M1P-17 lane's compile path, "return
//! [the exiled objects] to the battlefield under their owner's control at the
//! beginning of the next end step" (CR 603.7, 603.7a, 610.3, 400.7).
//!
//! The IR states it as `Move(One(o), Exile)` at effect `k`, then
//! `ReturnAtNextEndStep { set: Moved(k), under_owner: true }`. The exile
//! compiles in [`crate::routine::until::exile`] (the same lines an "until"
//! return writes), with this lane's record in place of the source-leaves one:
//! the engine's own return routine ([`crate::routine::until::ROUTINE`]), at the
//! `StepBegin` of any seat's end step, once ([`KEY`], [`FILTER`]).
//!
//! ```text
//! LOAD rT, o
//! COLLECT_NEXT sK
//! EXILE rT
//! DELAY #UNTIL_RETURN, #FILTER, #held(KEY, K)
//! ```
//!
//! The delayed trigger is made whether or not anything reached exile (CR
//! 603.7a); several objects are held by one record ([`record_set`]).
//!
//! The record holds what the exile moved (both cards of a melded permanent, CR 713.8c; CR 400.7: a new object that
//! left and came back is not it), and the engine's return puts it onto the
//! battlefield under its owner's control with the other returns of that step.
//! The `ReturnAtNextEndStep` itself then emits nothing ([`returned`]). Any
//! other set, an exile of the source, a batch, a return that is not under the
//! owner, or a return no exile before it serves refuses
//! `compile:return at next end step`.

use crate::filter::Refusal;
use crate::routine::Text;
use gx_ir::effect::{Body, Effect};

/// The delayed record's subject filter: no restriction, any seat's end step
/// (`gx-view::trig_index::filter`).
pub const FILTER: u16 = 0;
/// `gx-state::event::EventKind::StepBegin`.
const STEP_BEGIN: u16 = 39;
/// `gx-core::control::step::id::END`, plus one: the key's qualifier is the
/// step number plus one.
const END_STEP: u16 = 10 + 1;
/// The key bit that makes the delayed record hold the objects of the set
/// register in bits 12 to 14 (`gx-core::exec::delay::HELD_ENGINE`, CR 603.7c).
pub const HELD: u16 = 1 << 15;
/// `PUT_ONTO_BATTLEFIELD` flag for entering under the owner's control
/// (`gx-core::exec::put_flag::OWNER`, CR 110.2a).
pub(crate) const PUT_OWNER: u8 = 32;
/// The delayed record's key: a `StepBegin` of the end step (kind in bits 0 to
/// 6, the qualifier in bits 8 to 11), once (bit 7, CR 603.7b).
pub const KEY: u16 = STEP_BEGIN | 1 << 7 | END_STEP << 8;

/// The delayed record's key for a set of exiled objects held in set register
/// `reg` (`0..=5`, CR 603.7c): one delayed trigger returns the whole set.
pub(crate) fn held_key(reg: u8) -> u16 {
    held(KEY, reg)
}

/// Record key `key` of a record that holds the objects in `s{reg}` (CR 603.7c).
pub(crate) const fn held(key: u16, reg: u8) -> u16 {
    key | HELD | (reg as u16) << 12
}

/// The refusal of a return this compile cannot serve.
const REFUSED: &str = "compile:return at next end step";

/// Bit `k` set: effect `k` is an exile a later `ReturnAtNextEndStep { Moved(k),
/// under_owner: true }` returns.
pub(crate) fn mask(b: &Body) -> u8 {
    b.effects.iter().fold(0, |m, e| match e {
        Effect::ReturnAtNextEndStep {
            set,
            under_owner: true,
        } => m | crate::routine::results::plain(set).map_or(0, |r| r.bit()),
        _ => m,
    })
}

/// The refusal of an exile this lane cannot serve.
pub(crate) fn refused() -> Refusal {
    REFUSED.into()
}

/// The lines that make the delayed return of the object in register `m`, whose exile left every
/// card it became in `s{set}` (CR 603.7a, 610.3, 713.8c): `DELAY` the engine's return at the next
/// end step.
pub(crate) fn record(m: u8, set: u8, t: &mut Text<'_>) {
    // Test-only wrong compile: the object is never returned.
    if crate::toggle::on("next-end-return-dropped") {
        return;
    }
    // Test-only wrong compile: it returns at once, not at the next end step.
    if crate::toggle::on("next-end-returns-at-once") {
        t.lines
            .push(format!("PUT_ONTO_BATTLEFIELD r{m}, ctx.controller, #0"));
        return;
    }
    let routine = crate::routine::until::ROUTINE;
    let key = held_key(set);
    t.lines.push(format!("DELAY #{routine}, #{FILTER}, #{key}"));
}

/// The lines that make one delayed return for the whole set of exiled objects
/// in set register `reg` (CR 603.7c, 400.7): one `DELAY` holds `s{reg}` until
/// the next end step, also when nothing reached exile (CR 603.7a, 608.2c: the
/// spell makes the trigger as it resolves; that trigger then returns nothing).
pub(crate) fn record_set(reg: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    // Test-only wrong compile: the objects are never returned.
    if crate::toggle::on("next-end-return-dropped") {
        return Ok(());
    }
    let mark = t.next;
    // Test-only wrong compile: they return at once, not at the next end step.
    if crate::toggle::on("next-end-returns-at-once") {
        let o = t.reg()?;
        t.lines.push("BATCH_OPEN".into());
        let head = t.pc();
        t.lines.push(String::new());
        t.lines.push(format!(
            "PUT_ONTO_BATTLEFIELD r{o}, ctx.controller, #{PUT_OWNER}"
        ));
        t.lines.push(format!("NEXT #{head}"));
        let end = t.pc();
        t.lines[head] = format!("FOR_EACH_IN r{o}, s{reg}, #{end}");
        t.lines.push("BATCH_CLOSE".into());
        t.peak = t.peak.max(t.next);
        t.next = mark;
        return Ok(());
    }
    // Test-only wrong compile: no trigger when nothing reached exile.
    if crate::toggle::on("delayed-return-needs-exile") {
        let a = t.reg()?;
        t.lines.push(format!("COUNT_SET r{a}, s{reg}, #0"));
        let skip = t.pc() + 2;
        t.lines.push(format!("JUMP_IF_NOT r{a}, #{skip}"));
    }
    let routine = crate::routine::until::ROUTINE;
    let key = held_key(reg);
    t.lines.push(format!("DELAY #{routine}, #{FILTER}, #{key}"));
    t.peak = t.peak.max(t.next);
    t.next = mark;
    Ok(())
}

/// The exile of the set in set register `reg` and the one held delayed return
/// that follows it (CR 603.7c, 608.2f): the objects that reached exile are
/// recorded for the return's read, and the return is marked compiled.
pub(crate) fn exile_held(reg: u8, t: &mut Text<'_>) -> Result<(), Refusal> {
    crate::routine::sacrifice::capture(reg, true, t)?;
    t.lines.push(format!("MOVE_SET s{reg}, #5, #3"));
    crate::routine::sacrifice::record_this_way(t);
    record_set(reg, t)?;
    t.this_way.returned |= 1u8.checked_shl(t.this_way.at as u32).unwrap_or(0);
    Ok(())
}

/// `ReturnAtNextEndStep`: nothing more when [`crate::routine::until::exile`] compiled
/// the move it names; a refusal otherwise.
pub(crate) fn returned(e: &Effect, t: &Text<'_>) -> Result<(), Refusal> {
    match e {
        Effect::ReturnAtNextEndStep {
            set,
            under_owner: true,
        } if crate::routine::results::plain(set)
            .is_some_and(|r| t.this_way.returned & r.bit() != 0) =>
        {
            Ok(())
        }
        _ => Err(refused()),
    }
}
