//! `gx-core::control::resolve`: Resolve (CR 608).
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).
//!
//! The `Resolve` frame (04-frame-resolve.toml) holds the routine's eight
//! registers and its pc; a routine with k set registers adds the set tail
//! (04-frame-resolve-sets.toml), zeroed at the push (`frame_size(Resolve, s, k)`). The handler:
//!
//! 0. A triggered ability (CR 603.4): with no compiled routine it resolves
//!    through `trigger::resolve` (the intervening "if" again, the stub
//!    effect, `PopStack`); with a routine, a false intervening "if" on
//!    first entry removes it without effect.
//! 1. First entry (`flags` bit [`flag::RECHECKED`] clear): every target is
//!    rechecked (CR 608.2b). Target i goes to register i, or [`DEAD`] when
//!    illegal. With targets and none legal, the spell is removed without
//!    effect (608.2b) and the frame pops.
//! 2. The routine runs through `exec` from the frame's pc with the frame's
//!    registers (608.2c). A dead register makes the op that reads it skip.
//! 3. A suspension at a replacement choice (07) writes the registers, the
//!    op's pc, its batch count `iter` and its saved word `aux` into the
//!    frame. The `Replace` frame finishes the suspended batch; the op then
//!    restarts at its pc past every batch it emitted (REVIEW-main F3, audit
//!    W4-7), so `DRAW n` draws the rest; `DEAL_DAMAGE`, one batch with its
//!    results (07 "Damage"), is done.
//! 4. At the end: the targets run is released, the spell goes to its
//!    owner's graveyard (608.2n) or an ability leaves by `PopStack`, the
//!    frame pops and the active player receives priority (CR 117.3b,
//!    REVIEW-main F10).

use core::mem::offset_of;

use gx_state::event::emit::{COLLECT_NONE, MAX_SETS, set_tail};
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ctx, Flow, FrameRef, GameStore, StepError, cast, priority};
use crate::exec::{Context, Exec, ExecError, Regs, Routine, Work};
use crate::target;

const OBJ: usize = offset_of!(FrameResolve, obj);
const CTL: usize = offset_of!(FrameResolve, ctl);
const FLAGS: usize = offset_of!(FrameResolve, flags);
const REGS: usize = offset_of!(FrameResolve, regs);
const ITER: usize = offset_of!(FrameResolve, iter);
const AUX: usize = offset_of!(FrameResolve, aux);

/// The value of a dead register: an illegal target (CR 608.2b). It is an
/// ObjRef that never resolves, so exec's ops skip it.
pub const DEAD: u32 = u32::MAX;

/// Ops one resolution may run before it is a stall-like error.
pub const BUDGET: u32 = 1 << 16;

/// `Resolve` frame flag bits (04-frame-resolve.toml `flags`).
pub mod flag {
    /// Targets were rechecked (CR 608.2b).
    pub const RECHECKED: u8 = 1;
}

fn reg_at(i: usize) -> usize {
    REGS + 4 * i
}

/// The `Resolve` frame's handler (CR 608.2).
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let o = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    let (si, routine, ability) = {
        let r = cx.g.regions();
        match gx_state::store::resolve(r.slots, o)
            .and_then(|si| r.slots.get(si as usize).map(|s| (si, s)))
        {
            Some((si, s)) => (
                Some(si as usize),
                Some(s.stack_ability),
                s.stack_source != 0,
            ),
            None => (None, None, false),
        }
    };
    let prog = cx.env.derive.prog;
    // A spell's routine, or an activated ability's effect (CR 602.2, 608.2).
    let found = routine.and_then(|r| {
        prog.spell_by_routine(r)
            .or_else(|| prog.ability_by_routine(r).map(|a| a.effect))
    });
    let Some(spell) = found else {
        if ability {
            // A triggered ability with no compiled routine: its stub effect
            // runs through the trigger hook, which checks the intervening
            // "if" again (CR 603.4) and takes it off the stack (608.2n).
            crate::trigger::resolve::<J, L, G>(cx.g, cx.d, cx.log, &mut cx.env.derive, o)
                .map_err(|e| super::replace::step_error(e, f))?;
        }
        // The object left the stack, or has no routine: nothing to run.
        cx.pop()?;
        return to_active(cx).map(|()| Flow::Continue);
    };
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::RECHECKED == 0 {
        // CR 603.4: a triggered ability's intervening "if" is checked again
        // on resolution, before its targets (608.2b); false, it is removed
        // and does nothing.
        if ability && !si.is_some_and(|si| crate::trigger::still_holds(&*cx.g, &*cx.d, si)) {
            return finish(cx, o, spell.targets.len().min(8));
        }
        let n = spell.targets.len().min(8);
        let t = cast::targets_of(cx.g, o, n);
        let mut live = 0;
        for (i, (spec, v)) in spell.targets.iter().zip(t).enumerate() {
            let ok = target::legal(cx, spec, v)?;
            live += usize::from(ok);
            cx.set(at + reg_at(i), 4, u64::from(if ok { v } else { DEAD }))?;
        }
        init_tail(cx, f, spell.regs)?;
        cx.set(at + FLAGS, 1, u64::from(fl | flag::RECHECKED))?;
        if n > 0 && live == 0 {
            return finish(cx, o, n);
        }
    }
    let regs = load_regs(cx, at);
    let ctl = cx.read(at + CTL, 1) as u8;
    let (iter, aux) = (cx.read(at + ITER, 2) as u16, cx.read(at + AUX, 4) as u32);
    let active =
        cx.g.regions()
            .seat_fields
            .get(offset_of!(SeatHeader, active))
            .copied()
            .unwrap_or(0);
    let mut ctx = Context::seats(ctl, active);
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::Source as usize) {
        *s = o.to_u32();
    }
    // `ctx.x`: the X announced at 601.2b (CR 107.3a), kept on the object.
    let x = si.and_then(|si| cx.g.regions().slots.get(si).map(|s| s.cast_x));
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::X as usize) {
        *s = u32::from(x.unwrap_or(0));
    }
    let rt = Routine {
        ops: spell.ops,
        consts: spell.consts,
    };
    let env = &mut *cx.env;
    let mut ex = Exec::new(
        ctx,
        Work {
            staged: &mut *env.staged,
            payload: &mut *env.staging,
            derive: gx_view::derive::PullCx {
                prog: env.derive.prog,
                work: gx_view::derive::Work::work(&mut env.derive.work),
            },
        },
    );
    ex.regs = regs;
    ex.pc = f.pc;
    ex.iter = iter;
    ex.aux = aux;
    ex.sets = has_tail(f).then_some(f.at + FrameResolve::SIZE as u16);
    let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, BUDGET);
    let (regs, last, iter, aux) = (ex.regs, ex.pc.saturating_sub(1), ex.iter, ex.aux);
    match r {
        Ok(_) => finish(cx, o, spell.targets.len().min(8)),
        Err(ExecError::Suspended { pc, .. }) => {
            suspend(cx, f, &regs, pc, [u64::from(iter), u64::from(aux)])
        }
        // 608.2g: a cast during the resolution. The frame keeps its state,
        // then the `Cast` frame goes above it; the op runs again once it pops.
        Err(ExecError::Cast { pc, card, flags }) => {
            suspend(cx, f, &regs, pc, [u64::from(iter), u64::from(aux)])?;
            let free = flags & crate::exec::cast_flag::FREE != 0;
            cast::begin_resolving(cx, ctl, ObjRef::from_u32(card), free)?;
            Ok(Flow::Continue)
        }
        Err(_) => Err(StepError::Exec(last)),
    }
}

/// The frame's registers, a dead one ([`DEAD`]) marked dead.
fn load_regs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Regs {
    let mut regs = Regs::ZERO;
    for (i, r) in regs.r.iter_mut().enumerate() {
        *r = cx.read(at + reg_at(i), 4) as u32;
        if *r == DEAD {
            regs.dead |= 1 << i;
        }
    }
    regs
}

/// A suspension (07): writes the registers, `iter` and `aux` into the frame
/// and sets its pc to the suspended op. The op restarts at that pc past the
/// `iter` batches it emitted, the suspended one included (D4, W4-7): a
/// multi-batch op such as `DRAW n` or `DEAL_DAMAGE` loses nothing and
/// repeats nothing.
fn suspend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    regs: &Regs,
    pc: u16,
    [iter, aux]: [u64; 2],
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    for (i, v) in regs.r.iter().enumerate() {
        let v = if regs.dead & (1 << i) != 0 { DEAD } else { *v };
        if cx.read(at + reg_at(i), 4) as u32 != v {
            cx.set(at + reg_at(i), 4, u64::from(v))?;
        }
    }
    for (off, w, v) in [(ITER, 2, iter), (AUX, 4, aux)] {
        if cx.read(at + off, w) != v {
            cx.set(at + off, w, v)?;
        }
    }
    if pc != f.pc {
        cx.set_pc(f.at, pc)?;
    }
    Ok(Flow::Continue)
}

/// 608.2n: releases the targets run, moves a spell to its owner's
/// graveyard (an ability leaves by `PopStack`), pops the frame and gives
/// the active player priority (117.3b).
fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    o: ObjRef,
    n: usize,
) -> Result<Flow, StepError> {
    let (live, has_run, ability, owner) = {
        let r = cx.g.regions();
        match gx_state::store::resolve(r.slots, o).and_then(|si| r.slots.get(si as usize)) {
            Some(s) => (true, s.targets_at != 0, s.stack_source != 0, s.owner()),
            None => (false, false, false, 0),
        }
    };
    if live && has_run && n > 0 {
        let b = cx.batch()?;
        let c = stack_word::c(stack_word::TARGETS, 0, n as u8) | stack_word::RELEASE;
        let ev = Event::new(K::StackWord, b).with_a(o.to_u32()).with_c(c);
        cx.emit_with(&ev, &[])?;
    }
    if live {
        let b = cx.batch()?;
        let ev = if ability {
            Event::new(K::PopStack, b)
                .with_a(o.to_u32())
                .with_cause(Cause::Resolve as u8)
        } else {
            let to = zone::graveyard(owner as usize);
            Event::zone_move(b, o.to_u32(), pack_dest(to, Pos::Top), Cause::Resolve)
        };
        cx.emit_with(&ev, &[])?;
    }
    cx.pop()?;
    to_active(cx)?;
    Ok(Flow::Continue)
}

/// CR 117.3b: after a resolution the active player (or the next live seat,
/// 800.4j) receives priority.
fn to_active<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let active =
        cx.g.regions()
            .seat_fields
            .get(offset_of!(SeatHeader, active))
            .copied()
            .unwrap_or(0);
    let to = priority::first_live(active, cx.live_mask(), cx.seats());
    if priority::holder(cx.g) != to {
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(to), &[])?;
    }
    Ok(())
}

/// First entry: the set tail's head (04-frame-resolve-sets.toml): `k` from
/// the routine's `regs` high nibble (at most [`MAX_SETS`]) and `collect`
/// none. The push zeroed the registers (02 "Set registers").
fn init_tail<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    regs: u8,
) -> Result<(), StepError> {
    if !has_tail(f) {
        return Ok(());
    }
    let t = f.at as usize + FrameResolve::SIZE;
    let k = usize::from(regs >> 4).min(MAX_SETS);
    cx.set(t + set_tail::K, 1, k as u64)?;
    cx.set(t + set_tail::COLLECT, 1, u64::from(COLLECT_NONE))
}

/// Whether the frame holds a set tail (k > 0): its bytes beyond 56.
pub fn has_tail(f: FrameRef) -> bool {
    f.size as usize > FrameResolve::SIZE
}
