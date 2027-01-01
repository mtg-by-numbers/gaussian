//! `gx-core::control::resolve::fused`: a fused split spell's resolution (CR
//! 702.102d, 608.2b). Its stack object is the card's face 0 cast as
//! [`cast_as::FUSED`], whose spell row only holds the combined cost and both
//! halves' target specs (the left half's, then the right's); the `Resolve`
//! frame runs the left half's routine, then the right half's, over one
//! targets run.
//!
//! The frame rechecks every target as for any spell (608.2b: "no target is
//! legal" is decided over the whole spell). [`split_dead`] then keeps the left
//! half's dead bits in `dead` and moves the right half's, shifted down, into
//! `half_dead`, because the right half's registers are loaded only once the
//! left half has ended ([`to_right`]), and the left half's scratch registers
//! start past its own targets. [`flag::RIGHT_HALF`] says which half a
//! suspension resumes in.
//!
//! Cost: `run` reads one slot byte (`cast_as`, with the slot it already has);
//! everything here is out of line and runs only for a fused spell.

use core::mem::offset_of;

use gx_prog::op::Instr;
use gx_prog::spell::Spell;
use gx_state::event::emit::{cast_as, set_tail};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_view::derive::Program;

use super::super::{Ctx, Flow, FrameRef, GameStore, StepError, cast};
use super::{AUX, DEAD, FLAGS, HALF_DEAD, ITER, flag, reg_at};

/// The card of `s` when it is a fused split spell (CR 702.102a).
#[inline]
pub(super) fn card_of(s: &Slot) -> Option<u16> {
    (s.cast_as == cast_as::FUSED).then_some(s.card)
}

/// What `run` reads of stack object `o` in one slot read: the slot, the
/// routine it resolves with, whether it is an ability, and its card when it is
/// a fused split spell (one byte compare).
pub(super) fn lookup<'p, G: GameStore>(
    g: &mut G,
    prog: &'p dyn Program,
    o: ObjRef,
    (routine, fl): (u16, u8),
) -> (Option<usize>, Option<Spell<'p>>, bool, Option<u16>) {
    let r = g.regions();
    match gx_state::store::resolve(r.slots, o)
        .and_then(|si| r.slots.get(si as usize).map(|s| (si, s)))
    {
        Some((si, s)) => (
            Some(si as usize),
            super::effect_of(prog, s),
            s.stack_source != 0,
            card_of(s),
        ),
        // The spell left the stack while it resolved: the frame's routine.
        None => (None, resumed(prog, routine, fl), false, None),
    }
}

/// The spell a `Resolve` frame that already ran (`RECHECKED`) keeps running
/// after its stack object left the stack (CR 608.2, 400.7: "exile this spell"
/// then more text), found by the routine the frame holds; none for an
/// ability, whose frame holds no routine.
pub(crate) fn departed<'p>(prog: &'p dyn Program, routine: u16, fl: u8) -> Option<Spell<'p>> {
    if routine == 0 || fl & super::flag::RECHECKED == 0 {
        return None;
    }
    prog.spell_by_routine(routine)
}

/// [`departed`] for the run that resumes after a choice (a wrong engine drops
/// the text left, CR 608.2).
pub(crate) fn resumed<'p>(prog: &'p dyn Program, routine: u16, fl: u8) -> Option<Spell<'p>> {
    departed(prog, routine, fl).filter(|_| !gx_state::mutant::on("departed-spell-text-lost"))
}

/// The half a fused spell's frame runs: the left (face 1) until
/// [`flag::RIGHT_HALF`] is set, then the right (face 2); `whole` (the lone
/// `RET` row of face 0) when the card has no such half.
#[cold]
#[inline(never)]
pub(super) fn half<'p>(prog: &'p dyn Program, card: u16, fl: u8, whole: Spell<'p>) -> Spell<'p> {
    prog.spell(card, if fl & flag::RIGHT_HALF == 0 { 1 } else { 2 })
        .unwrap_or(whole)
}

/// The routine id of the half [`half`] runs (CR 702.102d): its effect parts
/// and shields are that half's (`Exec::explicit_routine`).
#[cold]
#[inline(never)]
pub(super) fn routine(prog: &dyn Program, card: u16, fl: u8, whole: Spell<'_>) -> u16 {
    let fl = if gx_state::mutant::on("fused-half-parts-of-left-half") {
        0
    } else {
        fl
    };
    half(prog, card, fl, whole).routine
}

/// The text a `Resolve` frame with flags `fl` and header `routine` runs now, for a reader that finds
/// the suspended op by its pc (`exec::choice`): the spliced card's while that runs (CR 702.47b,
/// 612.10), the current half of a fused spell, else [`super::effect_of`] stack object `s`, or the
/// text [`departed`] keeps when it has left the stack.
pub(crate) fn text_in<'p>(
    prog: &'p dyn Program,
    s: Option<&Slot>,
    (fl, routine): (u8, u16),
) -> Option<Spell<'p>> {
    if fl & flag::SPLICED_PART != 0 {
        return prog.spell_by_routine(routine);
    }
    let Some(s) = s else {
        return departed(prog, routine, fl);
    };
    let whole = super::effect_of(prog, s)?;
    Some(card_of(s).map_or(whole, |card| half(prog, card, fl, whole)))
}

/// The instruction at op `pc` of the routine the `Resolve` frame at byte `at`
/// of `frames` runs, read from the frame bytes and `slots` alone (no store
/// access), as [`text_in`] finds it: what a suspended
/// frame's open choice is for (`choose::role`).
pub(crate) fn instr_in(
    prog: &dyn Program,
    slots: &[Slot],
    frames: &[u8],
    at: usize,
    pc: u16,
) -> Option<Instr> {
    let word = |off: usize, w: usize| {
        frames
            .get(at + off..at + off + w)
            .map(|b| b.iter().rev().fold(0u32, |v, &x| v << 8 | u32::from(x)))
    };
    let o = ObjRef::from_u32(word(super::OBJ, 4)?);
    let fl = word(FLAGS, 1)? as u8;
    let routine = word(offset_of!(FrameResolve, routine), 2)? as u16;
    let s = gx_state::store::resolve(slots, o).and_then(|si| slots.get(usize::from(si)));
    let spell = text_in(prog, s, (fl, routine))?;
    Instr::decode(*spell.ops.get(usize::from(pc))?).ok()
}

/// First entry, after the recheck: the left half's dead bits stay in `dead`
/// (bits `0..n1`, `n1` its target count), the right half's move shifted down
/// into `half_dead` (CR 608.2b), below those of the spliced parts, whose targets
/// follow the right half's (CR 702.47b).
#[cold]
#[inline(never)]
pub(super) fn split_dead<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    card: u16,
    (o, whole): (ObjRef, Spell<'_>),
) -> Result<(), StepError> {
    let at = f.at as usize;
    let n1 = targets_of_half(cx.env.derive.prog, card, 1);
    let n2 = targets_of_half(cx.env.derive.prog, card, 2);
    let parts = cx.read(at + HALF_DEAD, 1) as u16;
    let dead = u16::from(cx.read(at + DEAD, 1) as u8);
    let (left, right) = (dead & ((1 << n1) - 1), dead >> n1);
    let later = (right | parts << n2) & 0xFF;
    if later != parts {
        cx.set(at + HALF_DEAD, 1, u64::from(later))?;
    }
    if left != dead {
        cx.set(at + DEAD, 1, u64::from(left))?;
    }
    // CR 608.2m: a left half that moves its own spell leaves the right half to do.
    if super::later::moves_itself(half(cx.env.derive.prog, card, 0, whole).ops) {
        super::later::keep(cx, f, o)?;
    }
    Ok(())
}

/// How many targets half `face` of `card` has.
fn targets_of_half(prog: &dyn Program, card: u16, face: u8) -> usize {
    prog.spell(card, face).map_or(0, |s| s.targets.len().min(8))
}

/// The left half has ended: the frame turns to the right half (CR 702.102d).
/// Registers `0..n2` take the stack object's targets `n1..n1 + n2` that are
/// still legal, the dead mask becomes the right half's, `half_dead` keeps the
/// spliced parts', `pc`, `iter` and `aux` restart, and the set registers are
/// emptied. The frame runs again.
#[cold]
#[inline(never)]
pub(super) fn to_right<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    card: u16,
) -> Result<Flow, StepError> {
    let (at, prog) = (f.at as usize, cx.env.derive.prog);
    if gx_state::store::resolve(cx.g.regions().slots, o).is_none() {
        // CR 608.2m: the left half moved the spell; its right half still runs.
        let next = super::later::next(cx, f, o)?;
        return next.map_or_else(|| super::finish::finish(cx, f, o, 0, false), Ok);
    }
    super::later::forget(cx, o)?;
    let (n1, n2) = (
        targets_of_half(prog, card, 1),
        targets_of_half(prog, card, 2),
    );
    let t = cast::targets_of(cx.g, o, n1 + n2);
    let later = cx.read(at + HALF_DEAD, 1) as u16;
    let (dead, parts) = ((later & ((1 << n2) - 1)) as u8, later >> n2);
    for i in 0..8 {
        let live = i < n2 && dead >> i & 1 == 0;
        let v = t.get(n1 + i).filter(|_| live).copied().unwrap_or(0);
        if cx.read(at + reg_at(i), 4) as u32 != v {
            cx.set(at + reg_at(i), 4, u64::from(v))?;
        }
    }
    let fl = cx.read(at + FLAGS, 1) as u8;
    cx.set(at + FLAGS, 1, u64::from(fl | flag::RIGHT_HALF))?;
    for (off, w, v) in [
        (DEAD, 1, u64::from(dead)),
        (HALF_DEAD, 1, u64::from(parts)),
        (ITER, 2, 0),
        (AUX, 4, 0),
    ] {
        if cx.read(at + off, w) != v {
            cx.set(at + off, w, v)?;
        }
    }
    if f.pc != 0 {
        cx.set_pc(f.at, 0)?;
    }
    empty_sets(cx, f)?;
    // CR 608.2m: a right half that moves its own spell leaves the spliced parts to do.
    let moves = |s: Spell<'_>| super::later::moves_itself(s.ops);
    if super::splice::count(cx.g, o) != 0 && prog.spell(card, 2).is_some_and(moves) {
        super::later::keep(cx, f, o)?;
    }
    Ok(Flow::Continue)
}

/// Empties the frame's set registers and its collect target, for the right
/// half's own `regs` (the tail was sized for the larger half).
pub(super) fn empty_sets<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<(), StepError> {
    if !super::has_tail(f) {
        return Ok(());
    }
    let tail = f.at as usize + FrameResolve::SIZE;
    let k = cx.read(tail + set_tail::K, 1) as usize;
    let len = cx.g.regions().slots.len() / 8;
    for off in (0..k * len).step_by(8) {
        let at = tail + set_tail::SETS + off;
        if cx.read(at, 8) != 0 {
            cx.set(at, 8, 0)?;
        }
    }
    cx.set(
        tail + set_tail::COLLECT,
        1,
        u64::from(gx_state::event::emit::COLLECT_NONE),
    )
}
