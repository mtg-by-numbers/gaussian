//! `gx-compile::routine::proliferate`: the compiled proliferate routine
//! (CR 701.34a).
//!
//! "Proliferate" makes the player choose any number of permanents and players
//! with counters, then give each chosen one another counter of each kind it
//! already has (`ADD_COUNTERS` with counter id 0: one of every kind the target
//! holds, whatever the kind). The routine runs it in two phases (the scenario's hand-written
//! routine, `gx-scenario::run::engine::program::cr2_keywords`, mirrors it and
//! keeps the mutants):
//!
//! 1. `SET_OP s0, s0, #0`; `CHOOSE_OBJS rM, #f, who`: one choice of any number
//!    of the battlefield permanents (of any controller) and live seats that
//!    hold a counter. The permanents land in `s0`, the seats as a `2^seat`
//!    mask in `rM`.
//! 2. One `BATCH_OPEN` .. `BATCH_CLOSE` (CR 701.34a: every chosen one at
//!    once): `FOR_EACH_IN` over `s0` and `FOR_EACH_SEAT` over the mask, adding
//!    one counter of each kind already present with `ADD_COUNTERS ..., #0`.
//!
//! The player is `ctx.controller` for `PlayerRef::You`; any other player
//! refuses `compile:proliferate player`. A routine past its registers refuses
//! `compile:registers`.

use super::{Compiled, Text, emit_choose_objs_word, filter_ref, player};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, PlayerRef};
use gx_prog::filter::seats;
use gx_prog::op::choose_objs;

/// A line whose jump target is patched once the routine's length is known.
/// `t.pc()` is the index of the line added next, so a placeholder records the
/// line it will fill.
type Hole = usize;

/// Emits one line and returns its pc, for patching.
fn here(t: &mut Text<'_>) -> Hole {
    let at = t.pc();
    t.lines.push(String::new());
    at
}

/// Fills the placeholder at `at` with `line`.
fn fill(t: &mut Text<'_>, at: Hole, line: String) {
    if let Some(l) = t.lines.get_mut(at) {
        *l = line;
    }
}

/// Puts `2 ^ rSeat` into `dst`, clobbering `tmp` (the scenario's `push_pow2`).
pub(super) fn pow2(t: &mut Text<'_>, dst: u8, seat: u8, tmp: u8) {
    t.lines.push(format!("LOAD r{dst}, #1"));
    t.lines.push(format!("LOAD r{tmp}, r{seat}"));
    let head = t.pc();
    let tail = here(t);
    t.lines.push(format!("MUL r{dst}, r{dst}, #2"));
    t.lines.push(format!("SUB r{tmp}, r{tmp}, #1"));
    t.lines.push(format!("JUMP #{head}"));
    let end = t.pc();
    fill(t, tail, format!("JUMP_IF_NOT r{tmp}, #{end}"));
}

/// The `ADD_COUNTERS` of one chosen object or seat `r{o}`: one counter of every
/// kind it holds (id 0). The wrong engine `proliferate-listed-kinds-only` adds
/// the `+1/+1` and `-1/-1` kinds it holds and no other; `n` is its scratch.
fn add_present(t: &mut Text<'_>, n: u8, o: u8) {
    if !crate::toggle::on("proliferate-listed-kinds-only") {
        t.lines.push(format!("ADD_COUNTERS r{o}, #0, #1"));
        return;
    }
    for id in [super::counter::PLUS_ONE, super::counter::MINUS_ONE] {
        t.lines.push(format!("COUNT_COUNTERS r{n}, r{o}, #{id}"));
        let skip = here(t);
        t.lines.push(format!("ADD_COUNTERS r{o}, #{id}, #1"));
        let after = t.pc();
        fill(t, skip, format!("JUMP_IF_NOT r{n}, #{after}"));
    }
}

/// Compiles `Effect::Proliferate(p)` (CR 701.34a).
pub(super) fn line(p: &PlayerRef, c: &mut Compiled, t: &mut Text<'_>) -> Result<(), Refusal> {
    if *p != PlayerRef::You {
        return Err("compile:proliferate player".into());
    }
    let who = player(p, t)?;
    let f = filter_ref(c, &Filter::Any, t)?;
    let mark = t.next;
    // `o` walks objects and seats, `n` is the wrong engine's scratch, `mask` the
    // chosen seats, `p2` and `tmp` the power-of-two scratch.
    let o = t.reg()?;
    let n = t.reg()?;
    let mask = t.reg()?;
    let p2 = t.reg()?;
    let tmp = t.reg()?;
    debug_assert!(t.next <= t.limit, "proliferate registers");

    // Phase 1: one choice of the permanents and seats with counters; the
    // permanents go into `s0`, the seats into the `2^seat` mask.
    t.lines.push("SET_OP s0, s0, #0".into());
    emit_choose_objs_word(tmp, &who, 0, u8::MAX, choose_objs::COUNTERS, c, t);
    t.lines.push(format!("CHOOSE_OBJS r{mask}, {f}, r{tmp}"));

    // Phase 2: every chosen one at once (CR 701.34a).
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    add_present(t, n, o);
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    fill(t, head, format!("FOR_EACH_IN r{o}, s0, #{end}"));
    let head = t.pc();
    t.lines.push(String::new());
    pow2(t, p2, o, tmp);
    // `mask / 2^seat` is odd exactly when the seat is in the mask.
    t.lines.push(format!("DIV r{tmp}, r{mask}, r{p2}"));
    t.lines.push(format!("DIV r{p2}, r{tmp}, #2"));
    t.lines.push(format!("MUL r{p2}, r{p2}, #2"));
    t.lines.push(format!("SUB r{tmp}, r{tmp}, r{p2}"));
    let not = here(t);
    add_present(t, n, o);
    let next = t.pc();
    fill(t, not, format!("JUMP_IF_NOT r{tmp}, #{next}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    fill(
        t,
        head,
        format!("FOR_EACH_SEAT r{o}, #{}, #{end}", seats::ALL),
    );
    t.lines.push("BATCH_CLOSE".into());
    // CR 701.34a: they proliferated, whatever they chose. Scoped wrong compile: no event.
    if !crate::toggle::on("proliferate-not-heard") {
        let id = gx_prog::enter::DESIGNATE_PROLIFERATED;
        t.lines.push(format!("DESIGNATE {who}, #{id}, #0"));
    }
    c.regs = c.regs.max(t.next);
    t.next = mark;
    Ok(())
}
