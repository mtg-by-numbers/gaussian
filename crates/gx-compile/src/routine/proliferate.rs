//! `gx-compile::routine::proliferate`: the compiled proliferate routine
//! (CR 701.34a).
//!
//! "Proliferate" makes the player choose any number of permanents and players
//! with counters, then give each chosen one another counter of each kind it
//! already has. The routine runs it in the three phases the scenario's
//! hand-written routine (`gx-scenario::run::engine::program::cr2_keywords`)
//! uses, which stays for its mutants:
//!
//! 1. `SET_OP s0, s0, #0`; `FOR_EACH_OBJ rO, #f, #end` over every battlefield
//!    permanent: count its object counters (`COUNT_COUNTERS` over each kind),
//!    skip one with none, ask `CHOOSE_MAY` and `SET_ADD s0, rO, #0`.
//! 2. `FOR_EACH_SEAT rO, #all, #end` over every live seat: count its seat
//!    counters, skip one with none, ask `CHOOSE_MAY`, and add its `2^seat`
//!    bit to the mask in `rM`.
//! 3. One `BATCH_OPEN` .. `BATCH_CLOSE` (CR 701.34a: every chosen one at
//!    once): `FOR_EACH_IN` over `s0` and `FOR_EACH_SEAT` over the mask, adding
//!    one counter of each kind already present with `ADD_COUNTERS`.
//!
//! The player is `ctx.controller` for `PlayerRef::You`; any other player
//! refuses `compile:proliferate player`. A routine past its registers refuses
//! `compile:registers`.

use super::{Compiled, Text, filter_ref, player};
use crate::filter::Refusal;
use gx_ir::filter::{Filter, PlayerRef};
use gx_prog::filter::seats;
use gx_prog::op::REGS;

/// The object counter kinds checked on each battlefield permanent (CR 122.1):
/// `±1/±1`, loyalty, defense, stun and page, the ids the checks read.
const OBJ: &[u8] = &[
    super::counter::PLUS_ONE,
    super::counter::MINUS_ONE,
    super::counter::LOYALTY,
    super::counter::DEFENSE,
    super::counter::STUN,
    super::counter::PAGE,
];

/// The seat counter kinds checked on each live seat (CR 122.1f, 122.1g,
/// 122.1i): poison, rad, energy.
const SEAT: &[u8] = &[
    super::counter::SEAT_POISON,
    super::counter::SEAT_RAD,
    super::counter::SEAT_ENERGY,
];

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

/// Adds `2 ^ rSeat` into `dst`, clobbering `tmp` (the scenario's `push_pow2`).
fn pow2(t: &mut Text<'_>, dst: u8, seat: u8, tmp: u8) {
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

/// The `COUNT_COUNTERS` sum of kinds `kinds` on operand `obj` into `acc`,
/// using `n` as the scratch register.
fn count(t: &mut Text<'_>, acc: u8, n: u8, obj: &str, kinds: &[u8]) {
    t.lines.push(format!("LOAD r{acc}, #0"));
    for &id in kinds {
        t.lines.push(format!("COUNT_COUNTERS r{n}, {obj}, #{id}"));
        t.lines.push(format!("ADD r{acc}, r{acc}, r{n}"));
    }
}

/// The per-kind `ADD_COUNTERS` for a chosen object or seat in `obj`, using `n`
/// as the scratch register: one counter of each kind already present.
fn add_present(t: &mut Text<'_>, n: u8, obj: &str, kinds: &[u8]) {
    for &id in kinds {
        t.lines.push(format!("COUNT_COUNTERS r{n}, {obj}, #{id}"));
        let skip = here(t);
        t.lines.push(format!("ADD_COUNTERS {obj}, #{id}, #1"));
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
    let f = filter_ref(c, &Filter::Any, t.st)?;
    // r0 walks objects and seats, r1 counts a counter sum, r2 is the scratch
    // of one kind, r3 the yes/no choice, r4/r5 the seat mask and its power of
    // two, r6 the power-of-two scratch.
    let o = t.reg()?;
    let cnt = t.reg()?;
    let n = t.reg()?;
    let may = t.reg()?;
    let mask = t.reg()?;
    let p2 = t.reg()?;
    let tmp = t.reg()?;
    debug_assert!(t.next <= REGS as u8, "proliferate registers");

    // Phase 1: the permanents with counters, chosen into `s0`.
    t.lines.push("SET_OP s0, s0, #0".into());
    let head = t.pc();
    t.lines.push(String::new());
    count(t, cnt, n, &format!("r{o}"), OBJ);
    let no_obj = here(t);
    t.lines.push(format!("CHOOSE_MAY r{may}, {who}"));
    let no = here(t);
    t.lines.push(format!("SET_ADD s0, r{o}, #0"));
    let next = t.pc();
    fill(t, no_obj, format!("JUMP_IF_NOT r{cnt}, #{next}"));
    fill(t, no, format!("JUMP_IF_NOT r{may}, #{next}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    fill(t, head, format!("FOR_EACH_OBJ r{o}, {f}, #{end}"));

    // Phase 2: the seats with counters, chosen into the `2^seat` mask.
    t.lines.push(format!("LOAD r{mask}, #0"));
    let head = t.pc();
    t.lines.push(String::new());
    count(t, cnt, n, &format!("r{o}"), SEAT);
    let no_seat = here(t);
    t.lines.push(format!("CHOOSE_MAY r{may}, {who}"));
    let no = here(t);
    pow2(t, p2, o, tmp);
    t.lines.push(format!("ADD r{mask}, r{mask}, r{p2}"));
    let next = t.pc();
    fill(t, no_seat, format!("JUMP_IF_NOT r{cnt}, #{next}"));
    fill(t, no, format!("JUMP_IF_NOT r{may}, #{next}"));
    t.lines.push(format!("NEXT #{head}"));
    let end = t.pc();
    fill(
        t,
        head,
        format!("FOR_EACH_SEAT r{o}, #{}, #{end}", seats::ALL),
    );

    // Phase 3: every chosen one at once (CR 701.34a).
    t.lines.push("BATCH_OPEN".into());
    let head = t.pc();
    t.lines.push(String::new());
    add_present(t, n, &format!("r{o}"), OBJ);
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
    add_present(t, n, &format!("r{o}"), SEAT);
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
    Ok(())
}
