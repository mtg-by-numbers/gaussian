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
//!    effect, `PopStack`). A stub effect that waits on a replacement choice
//!    sets [`flag::PROPOSED`] and keeps the frame; once the `Replace` frame
//!    finishes, the ability leaves the stack (audit W4B-1, REVIEW-main F3).
//!    With a routine, a false intervening "if" on first entry removes it
//!    without effect.
//! 1. First entry (`flags` bit [`flag::RECHECKED`] clear): every target is
//!    rechecked (CR 608.2b). Target i goes to register i; an illegal one sets
//!    bit i of the frame's `dead` mask (a mask, so a live register may hold
//!    any value, audit W4B-4). With targets and none legal, the spell is
//!    removed without effect (608.2b) and the frame pops.
//! 2. The routine runs through `exec` from the frame's pc with the frame's
//!    registers (608.2c). A dead register makes the op that reads it skip.
//! 3. A suspension at a replacement choice (07) writes the registers, the
//!    op's pc, its batch count `iter` and its saved word `aux` into the
//!    frame. The `Replace` frame finishes the suspended batch; the op then
//!    restarts at its pc past every batch it emitted (REVIEW-main F3, audit
//!    W4-7), so `DRAW n` draws the rest; `DEAL_DAMAGE`, one batch with its
//!    results (07 "Damage"), is done.
//! 4. At the end: the targets run is released, a permanent spell enters
//!    the battlefield (608.3, [`destination`]; an Aura attached to its
//!    target, 608.3c, or to the graveyard with it illegal), any other spell goes to its
//!    owner's graveyard (608.2n), or an ability leaves by `PopStack`, all
//!    through `act` so replacements and triggers see the move (D4,
//!    REVIEW-main F8; a choice there sets [`flag::LEAVING`]); the frame pops
//!    and the active player receives priority (CR 117.3b, REVIEW-main F10).

use core::mem::offset_of;

use gx_state::event::emit::set_tail;
use gx_state::event::{Event, EventKind as K, stack_word};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone::{self, Cause, Pos, pack_dest};

use super::{Ask, Ctx, DecisionKind, Flow, FrameRef, GameStore, StepError, cast, priority};
use crate::exec::{Context, Exec, ExecError, Regs, Routine, Work};
use crate::target;

pub(crate) mod battle;
pub(crate) mod begin_cast;
pub(crate) mod fused;
mod levels;
mod linked;
mod tail;
use begin_cast::begin_cast;
use levels::{apply_case_solve, apply_class_level};
pub use tail::has_tail;
use tail::init_tail;

const OBJ: usize = offset_of!(FrameResolve, obj);
const CTL: usize = offset_of!(FrameResolve, ctl);
const FLAGS: usize = offset_of!(FrameResolve, flags);
const REGS: usize = offset_of!(FrameResolve, regs);
const ITER: usize = offset_of!(FrameResolve, iter);
const AUX: usize = offset_of!(FrameResolve, aux);
const DEAD: usize = offset_of!(FrameResolve, dead);
const HALF_DEAD: usize = offset_of!(FrameResolve, half_dead);

/// Ops one resolution may run before it is a stall-like error.
pub const BUDGET: u32 = 1 << 16;

/// `Resolve` frame flag bits (04-frame-resolve.toml `flags`).
pub mod flag {
    /// Targets were rechecked (CR 608.2b).
    pub const RECHECKED: u8 = 1;
    /// A stub trigger's effect was proposed and waits in a `Replace` frame:
    /// on the next entry the ability only leaves the stack (W4B-1).
    pub const PROPOSED: u8 = 2;
    /// The leave (graveyard move or `PopStack`) waits in a `Replace` frame:
    /// on the next entry the frame only pops (F8).
    pub const LEAVING: u8 = 4;
    /// A resolving Siege spell is waiting on its controller's protector choice
    /// (CR 310.9a, 310.12a).
    pub const CHOOSING_PROTECTOR: u8 = 8;
    /// A resolving Siege spell's protector choice has been answered (`aux` low
    /// byte holds `seat + 1`).
    pub const PROTECTOR_CHOSEN: u8 = 16;
    /// A fused split spell runs its right half (CR 702.102d).
    pub const RIGHT_HALF: u8 = 32;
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
    let fl = cx.read(at + FLAGS, 1) as u8;
    if fl & flag::LEAVING != 0 {
        return done(cx);
    }
    let prog = cx.env.derive.prog;
    let (si, found, ability, fused) = fused::lookup(cx.g, prog, o);
    if fl & (flag::CHOOSING_PROTECTOR | flag::PROTECTOR_CHOSEN) != 0 {
        let targets = found.as_ref().map_or(0, |s| s.targets.len().min(8));
        return finish(cx, f, o, targets, false);
    }
    let Some(spell) = found else {
        return stub(cx, f, o, ability, fl);
    };
    if fl & flag::RECHECKED == 0 {
        if let Some(flow) = recheck(cx, f, o, si, ability, &spell)? {
            return Ok(flow);
        }
        if let Some(card) = fused {
            fused::split_dead(cx, f, card)?;
        }
    }
    let regs = load_regs(cx, at);
    let ctl = cx.read(at + CTL, 1) as u8;
    let (iter, aux) = (cx.read(at + ITER, 2) as u16, cx.read(at + AUX, 4) as u32);
    let (ctx, source, triggered) = resolve_ctx(cx.g, si, o, ability, ctl);
    let half = fused.map_or(spell, |card| fused::half(prog, card, fl, spell));
    let rt = Routine {
        ops: half.ops,
        consts: half.consts,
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
    // CR 603.3c, 700.2a: `Opcode::Mode` reads this object's chosen mode.
    ex.stack_obj = o.to_u32();
    ex.half_routine = fused.map(|card| fused::routine(prog, card, fl, spell));
    // CR 701.27g, 701.28f (ability timestamp) and CR 603.2c (batch event group).
    if let Some(si) = si.filter(|_| ability)
        && let Some(s) = cx.g.regions().slots.get(si)
    {
        ex.since = Some(s.timestamp);
        if triggered && s.choice_at != 0 {
            ex.group = linked::group_handle(cx.g, si);
        }
    }
    let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, BUDGET);
    let (regs, last, iter, aux) = (ex.regs, ex.pc.saturating_sub(1), ex.iter, ex.aux);
    match r {
        Ok(_) => {
            if super::turn_end::ending(cx) {
                return done(cx);
            }
            if let Some(card) = fused.filter(|_| fl & flag::RIGHT_HALF == 0) {
                return fused::to_right(cx, f, o, card);
            }
            if ability && !triggered && cx.env.derive.prog.has_class_levels() {
                apply_class_level(cx, si, (source, f.at))?;
            }
            if ability && triggered && cx.env.derive.prog.has_cases() {
                apply_case_solve(cx, si, source)?;
            }
            let n = cast::modes::count(cx.g, prog, &spell, o);
            finish(cx, f, o, n, false)
        }
        Err(ExecError::Suspended { pc, .. }) => {
            suspend(cx, f, &regs, pc, [u64::from(iter), u64::from(aux)])
        }
        // 608.2g: a cast during the resolution. The frame keeps its state,
        // then the `Cast` frame goes above it; the op runs again once it pops.
        Err(ExecError::Cast {
            pc,
            card,
            flags,
            face,
            mode,
        }) => {
            let kept = (regs, pc, [u64::from(iter), u64::from(aux)]);
            begin_cast(
                cx,
                (f, kept),
                (ctl, ObjRef::from_u32(card), flags),
                (face, mode),
            )
        }
        Err(e) => {
            crate::exec::choice::resolve(cx, f, e, &regs, [u64::from(iter), u64::from(aux)], last)
        }
    }
}

/// Execution context for a resolving spell or ability: seats, `ctx.source`
/// (CR 113.7a, 608.2h; REVIEW-main F13) and `ctx.x` (CR 107.3a, D17).
#[inline]
fn resolve_ctx<G: GameStore>(
    g: &mut G,
    si: Option<usize>,
    o: ObjRef,
    ability: bool,
    ctl: u8,
) -> (Context, u32, bool) {
    use gx_state::event::emit::SUBJECT_SEAT;
    use gx_state::event::push_ability::ACTIVATED;

    let mut ctx = Context::seats(ctl, super::step::active(g));
    let slot_info = si.and_then(|si| {
        g.regions()
            .slots
            .get(si)
            .map(|s| (s.stack_source, s.cast_x, s.cast_flags, s.choice_at))
    });
    // `ctx.source`: a spell's own object; an ability's source (CR 113.7a,
    // 608.2h; REVIEW-main F13), whose departure the ops see as a stale ref.
    let source = if ability {
        slot_info.map_or(o.to_u32(), |(src, _, _, _)| src)
    } else {
        o.to_u32()
    };
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::Source as usize) {
        *s = source;
    }
    // `ctx.x`: the X announced at 601.2b (CR 107.3a), kept on a spell or
    // an activated ability; a triggered ability's `cast_x` holds its
    // subject's LKI row (D17) or player seat (D-M5), never an X: 0
    // (REVIEW-main-f7b03ba F3).
    let triggered =
        ability && slot_info.is_none_or(|(src, _, fl, _)| src == 0 || fl & ACTIVATED == 0);
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::X as usize) {
        *s = if triggered {
            0
        } else {
            u32::from(slot_info.map_or(0, |(_, cx, _, _)| cx))
        };
    }
    // CR 610.3, 610.4: a delayed trigger's object rides in `ctx.event_a`;
    // otherwise a player-event trigger's seat rides there (D-M5, CR 603.2).
    if triggered {
        let named = if slot_info.is_some_and(|(_, _, _, ch)| ch != 0) {
            linked::named(g, si)
        } else {
            None
        };
        let ev_a = named.or_else(|| {
            slot_info
                .filter(|&(_, _, fl, _)| fl & SUBJECT_SEAT != 0)
                .map(|(_, cx, _, _)| u32::from(cx))
                .or_else(|| crate::trigger::player::departed_seat(g, si))
        });
        if let Some(v) = ev_a
            && let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::EventA as usize)
        {
            *s = v;
        }
        // CR 603.2, 120.3: "that much", `counters[1]` bits 0 to 15 (08 "Event words").
        if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::EventN as usize) {
            *s = si
                .and_then(|i| g.regions().slots.get(i))
                .map_or(0, |x| x.counters_1 & 0xFFFF);
        }
    }
    (ctx, source, triggered)
}

/// The routine a stack object resolves with, chosen by the object's kind
/// so a routine id never reaches another kind's table (CR 608.2;
/// REVIEW-main-c078104 F2): a spell (no source) its spell routine, an
/// activated ability (its `ACTIVATED` bit, CR 602.2) its effect, a compiled
/// triggered ability (its `PROGRAM` bit, CR 603.3) its row's effect. A
/// stub's triggered ability, whose `stack_ability` is an index into its
/// source's stub list, has none and resolves through `trigger::resolve`.
pub fn effect_of<'p>(
    prog: &'p dyn gx_view::derive::Program,
    s: &gx_state::store::d01_store_identity_zones::Slot,
) -> Option<gx_prog::spell::Spell<'p>> {
    use gx_state::event::push_ability::{ACTIVATED, PROGRAM};
    let r = s.stack_ability;
    if s.stack_source == 0 {
        prog.spell_by_routine(r)
    } else if s.stack_source == gx_state::event::emit::SOURCELESS
        && r == crate::trigger::inherent::RING_ATTACK_LOOT
    {
        Some(crate::trigger::inherent::ring_loot_spell())
    } else if s.cast_flags & (ACTIVATED | PROGRAM) == 0 && crate::trigger::keyword::is_ward(r) {
        Some(crate::trigger::keyword::ward_spell(r))
    } else if s.cast_flags & (ACTIVATED | PROGRAM) == 0
        && let Some(sp) = crate::trigger::suspend::spell(r)
    {
        Some(sp)
    } else if s.cast_flags & (ACTIVATED | PROGRAM) == 0 && r == crate::trigger::siege::SIEGE_DEFEAT
    {
        Some(crate::trigger::siege::spell())
    } else if s.cast_flags & (ACTIVATED | PROGRAM) == 0 && r == crate::trigger::madness::MADNESS {
        Some(crate::trigger::madness::spell())
    } else if s.cast_flags & ACTIVATED == 0 && r == crate::trigger::rebound::REBOUND {
        Some(crate::trigger::rebound::spell())
    } else if s.cast_flags & ACTIVATED != 0 {
        prog.ability_by_routine(r).map(|a| a.effect)
    } else if s.cast_flags & PROGRAM != 0 && r & gx_view::trig_index::ABILITY_RECORD == 0 {
        prog.trigger_by_routine(r).map(|t| t.effect)
    } else {
        None
    }
}

/// First entry (CR 603.4, 608.2b): a triggered ability's intervening "if"
/// again, then every target rechecked into the registers and the `dead`
/// mask. `Some` when the object leaves without effect.
fn recheck<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    si: Option<usize>,
    ability: bool,
    spell: &gx_prog::spell::Spell<'_>,
) -> Result<Option<Flow>, StepError> {
    let at = f.at as usize;
    let fl = cx.read(at + FLAGS, 1) as u8;
    // CR 603.4: a triggered ability's intervening "if" is checked again
    // on resolution, before its targets (608.2b); false, it is removed
    // and does nothing. An activated ability (CR 602.2, its stack object's
    // `ACTIVATED` bit) has none: its `stack_ability` is a routine id, not a
    // trigger index (REVIEW-main-1b83484 F9).
    let triggered = ability && !si.is_some_and(|si| activated(cx.g, si));
    // The condition reads `chars` now, not as last pulled (F28); only a
    // triggered ability pays the pull.
    if triggered {
        cx.pull(gx_view::derive::ViewId::Chars)?;
    }
    if triggered && !si.is_some_and(|si| crate::trigger::still_holds(&*cx.g, &*cx.d, si)) {
        return finish(cx, f, o, spell.targets.len().min(8), true).map(Some);
    }
    // CR 700.2c, 608.2b: a modal spell's chosen modes' targets alone.
    let rg = cast::modes::range(cx.g, cx.env.derive.prog, spell, o);
    let n = rg.len();
    let t = cast::targets_of(cx.g, o, rg.end());
    let by = si
        .and_then(|si| {
            let s = cx.g.regions().slots.get(si)?;
            Some((s.controller(), s.stack_source))
        })
        .unwrap_or((0, 0));
    // CR 702.16b: an ability's colours are its source's (REVIEW F1).
    let colours = target::stack_colours(cx, o.to_u32())?;
    let (mut live, mut dead, mut chosen) = (0, 0u8, 0);
    let each = spell.targets.iter().zip(t).enumerate();
    for (i, (spec, v)) in each.take(rg.end()).filter(|e| rg.has(e.0)) {
        let ok = target::legal_from(cx, spec, v, by, colours, o.to_u32())?;
        live += usize::from(ok);
        chosen += usize::from(v != ObjRef::NONE.to_u32());
        dead |= u8::from(!ok) << i;
        if ok {
            cx.set(at + reg_at(i), 4, u64::from(v))?;
        }
    }
    // CR 702.33g: an unkicked spell's kicked-only registers hold no target.
    let dead = dead | cast::unkicked_mask(cx.g, spell, o);
    if dead != 0 {
        cx.set(at + DEAD, 1, u64::from(dead))?;
    }
    init_tail(cx, f, spell.regs)?;
    cx.set(at + FLAGS, 1, u64::from(fl | flag::RECHECKED))?;
    // 608.2b: no target legal, it does not resolve: a spell, permanent or
    // not, goes to its owner's graveyard (REVIEW-main-c078104 F1). One whose
    // "up to" targets were all left unchosen has none, and resolves (601.2c).
    if n > 0 && live == 0 && (chosen > 0 || cast::candidates::upto::mask_of(cx, o.slot) == 0) {
        return finish(cx, f, o, n, true).map(Some);
    }
    Ok(None)
}

/// Whether the stack object at `si` is an activated ability (its
/// `cast_flags` [`ACTIVATED`](gx_state::event::push_ability::ACTIVATED)
/// bit, written by `PushAbility`'s flags; CR 602.2).
fn activated<G: GameStore>(g: &mut G, si: usize) -> bool {
    use gx_state::event::push_ability::ACTIVATED;
    g.regions()
        .slots
        .get(si)
        .is_some_and(|s| s.stack_source != 0 && s.cast_flags & ACTIVATED != 0)
}

/// The frame's registers and its `dead` mask.
pub(crate) fn load_regs<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: usize,
) -> Regs {
    let mut regs = Regs::ZERO;
    for (i, r) in regs.r.iter_mut().enumerate() {
        *r = cx.read(at + reg_at(i), 4) as u32;
    }
    regs.dead = cx.read(at + DEAD, 1) as u8;
    regs
}

/// A triggered ability with no compiled routine: its stub effect runs
/// through `trigger::resolve`, which checks the intervening "if" again
/// (CR 603.4) and takes it off the stack (608.2n). A stub effect that waits
/// on a replacement choice keeps this frame under the `Replace` frame
/// ([`flag::PROPOSED`]); the next entry only takes the ability off the
/// stack (W4B-1, F3). A spell with no routine resolves with no effect and
/// still leaves the stack through [`finish`]: a permanent spell enters the
/// battlefield (CR 608.3a), any other goes to its owner's graveyard
/// (608.2n). Popping the frame alone left it on the stack for ever.
fn stub<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    ability: bool,
    fl: u8,
) -> Result<Flow, StepError> {
    use crate::trigger::Resolved;
    if fl & flag::PROPOSED != 0 {
        return finish(cx, f, o, 0, false);
    }
    if !ability {
        return finish(cx, f, o, 0, false);
    }
    // CR 122.1i: the rad ability's rows are the store's (a mill and its
    // payoff), not a stub's, so they are staged and acted here (a batch that
    // waits on a replacement choice holds them whole, as a step's does).
    if super::rad::is_rad(cx.g, o) {
        let n = super::rad::rows(cx, o)?;
        return match super::step::propose(cx, f.at, n)? {
            super::step::Proposed::Suspended => mark(cx, f, flag::PROPOSED),
            super::step::Proposed::Done(_) => done(cx),
        };
    }
    let r = crate::trigger::resolve::<J, L, G>(cx.g, cx.d, cx.log, &mut cx.env.derive, o)
        .map_err(|e| super::replace::step_error(e, f))?;
    match r {
        Resolved::Done | Resolved::Removed => done(cx),
        Resolved::Suspended => mark(cx, f, flag::PROPOSED),
        Resolved::Leaving => mark(cx, f, flag::LEAVING),
    }
}

/// Sets `bit` in the frame's flags; the frame stays under the `Replace`
/// frame until it finishes.
fn mark<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    bit: u8,
) -> Result<Flow, StepError> {
    let at = f.at as usize + FLAGS;
    let fl = cx.read(at, 1) as u8;
    cx.set(at, 1, u64::from(fl | bit))?;
    Ok(Flow::Continue)
}

/// The frame pops and the active player receives priority (117.3b), unless
/// the turn or combat phase is being ended (CR 725.1c, 725.2c: no priority).
fn done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Flow, StepError> {
    cx.pop()?;
    super::loops::on_resolve(cx)?;
    if !super::turn_end::ending(cx) {
        to_active(cx)?;
    }
    Ok(Flow::Continue)
}

/// A suspension (07): writes the registers, `iter` and `aux` into the frame
/// and sets its pc to the suspended op. The op restarts at that pc past the
/// `iter` batches it emitted, the suspended one included (D4, W4-7): a
/// multi-batch op such as `DRAW n` or `DEAL_DAMAGE` loses nothing and
/// repeats nothing.
pub(crate) fn suspend<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    regs: &Regs,
    pc: u16,
    [iter, aux]: [u64; 2],
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    for (i, &v) in regs.r.iter().enumerate() {
        if cx.read(at + reg_at(i), 4) as u32 != v {
            cx.set(at + reg_at(i), 4, u64::from(v))?;
        }
    }
    for (off, w, v) in [
        (DEAD, 1, u64::from(regs.dead)),
        (ITER, 2, iter),
        (AUX, 4, aux),
    ] {
        if cx.read(at + off, w) != v {
            cx.set(at + off, w, v)?;
        }
    }
    if pc != f.pc {
        cx.set_pc(f.at, pc)?;
    }
    Ok(Flow::Continue)
}

/// The resolving spell or ability of the `Resolve` frame at `at`, as an
/// `ObjRef::to_u32` (CR 608.2): where a choice made as it resolves is kept.
pub(super) fn stack_object<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> u32 {
    cx.read(usize::from(at) + OBJ, 4) as u32
}

/// Writes `v` into register `reg` of the `Resolve` frame at `at` (a
/// choice's answer, CR 608.2d; `choose::flow`): the frame runs on with it.
/// A register past the frame's is a bad frame.
pub(super) fn put_reg<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    reg: u8,
    v: u32,
) -> Result<(), StepError> {
    if u16::from(reg) >= gx_prog::op::REGS {
        return Err(StepError::BadFrame(at));
    }
    let off = usize::from(at) + reg_at(usize::from(reg));
    if cx.read(off, 4) as u32 != v {
        cx.set(off, 4, u64::from(v))?;
    }
    Ok(())
}

/// Writes set register `reg` of the `Resolve` frame at `at` (a choice's
/// answer, CR 608.2c; `choose::library`): `src` is the frame byte offset of
/// a slot bitset to copy in whole, or `None` to empty the register. A
/// register past the frame's `k` is a bad frame.
pub(crate) fn put_set<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
    reg: u8,
    src: Option<usize>,
) -> Result<(), StepError> {
    let tail = usize::from(at) + FrameResolve::SIZE;
    if usize::from(reg) >= cx.read(tail + set_tail::K, 1) as usize {
        return Err(StepError::BadFrame(at));
    }
    let len = cx.g.regions().slots.len() / 8;
    let dst = tail + set_tail::SETS + usize::from(reg) * len;
    for w in (0..len).step_by(8) {
        let v = src.map_or(0, |s| cx.read(s + w, 8));
        if cx.read(dst + w, 8) != v {
            cx.set(dst + w, 8, v)?;
        }
    }
    Ok(())
}

/// 608.2n: releases the targets run, moves a spell to its owner's
/// graveyard (an ability leaves by `PopStack`) through `act` (D4, F8), pops
/// the frame and gives the active player priority (117.3b). A leave that
/// waits on a replacement choice sets [`flag::LEAVING`] and keeps the frame.
/// `removed`: the object did not resolve (608.2b, 603.4), so a permanent
/// spell goes to the graveyard too, never to [`destination`].
fn finish<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    o: ObjRef,
    n: usize,
    removed: bool,
) -> Result<Flow, StepError> {
    let (si, has_run, ability, owner) = {
        let r = cx.g.regions();
        match gx_state::store::resolve(r.slots, o)
            .and_then(|si| Some((si, r.slots.get(si as usize)?)))
        {
            Some((si, s)) => (
                Some(si as usize),
                s.targets_at != 0,
                s.stack_source != 0,
                s.owner(),
            ),
            None => (None, false, false, 0),
        }
    };
    let live = si.is_some();
    let fl = cx.read(f.at as usize + FLAGS, 1) as u8;
    let dead = cx.read(f.at as usize + DEAD, 1) as u8;
    let (mut dest, host, is_battle) = match si.filter(|_| !ability && !removed) {
        Some(si) => destination(cx, si, owner, n, dead)?,
        None => (zone::graveyard(owner as usize), None, false),
    };
    let protector = match (
        si,
        is_battle && dest == zone::battlefield(cx.layout_seats()),
    ) {
        (Some(si), true) => match battle::choose(cx, f, si, fl)? {
            battle::Choice::Ask(seat) => {
                return Ok(Flow::Decide(Ask {
                    seat,
                    answerer: seat,
                    kind: DecisionKind::Choose,
                }));
            }
            battle::Choice::Set(p) => Some(p),
            battle::Choice::None => None,
        },
        _ => None,
    };
    // CR 608.2n: the way a spell was cast may send it elsewhere than its
    // owner's graveyard (the casting family's).
    if live && !ability && dest == zone::graveyard(owner as usize) {
        dest = super::cast::origin::leave_to(cx, o).unwrap_or(dest);
        dest = super::cast::origin::rebound::leave(cx, o, !removed, dest)?;
    }
    // CR 608.3c: the Aura's target, read before the targets run is released.
    let host = host.map(|()| cast::targets_of(cx.g, o, 1)[0]);
    if live && has_run && n > 0 {
        let b = cx.batch()?;
        let c = stack_word::c(stack_word::TARGETS, 0, n as u8) | stack_word::RELEASE;
        let ev = Event::new(K::StackWord, b).with_a(o.to_u32()).with_c(c);
        cx.emit_with(&ev, &[])?;
    }
    if live {
        let ev = if ability {
            Event::new(K::PopStack, 0)
                .with_a(o.to_u32())
                .with_cause(Cause::Resolve as u8)
        } else {
            let pos = if dest == zone::graveyard(owner as usize) {
                Pos::Top
            } else {
                Pos::Bottom
            };
            let mut zm = Event::zone_move(0, o.to_u32(), pack_dest(dest, pos), Cause::Resolve);
            if dest == zone::battlefield(cx.layout_seats())
                && let Some(s) = si.and_then(|i| cx.g.regions().slots.get(i))
                && s.cast_as == gx_state::event::emit::cast_as::TRANSFORMED
            {
                zm = zm.with_b(u32::from(s.face) | gx_state::event::emit::enter_face::TRANSFORMED);
            }
            zm
        };
        super::step::stage(cx, 0, ev)?;
        let mut staged = 1;
        if let Some(h) = host {
            super::step::stage(cx, staged, entering_attach(o, h))?;
            staged += 1;
        }
        if let Some(p) = protector {
            super::step::stage(cx, staged, battle::entering_protector(o, p))?;
            staged += 1;
        }
        if let Some(ev) = super::cast::suspend::haste_row(cx, (si, o), dest) {
            super::step::stage(cx, staged, ev)?;
            staged += 1;
        }
        if super::step::propose(cx, f.at, staged)? == super::step::Proposed::Suspended {
            return mark(cx, f, flag::LEAVING);
        }
    }
    done(cx)
}

/// CR 608.3c, 603.6a: an Aura spell becomes attached to its target as it
/// enters, so `Attach` rides in the entering `ZoneMove`'s batch, right
/// after it, naming the object the move makes (the slot's next
/// incarnation, 400.7). Triggers collected after the batch see it attached,
/// and a batch that waits on a replacement choice keeps the `Attach` with
/// it (REVIEW-main-f7b03ba F5). A move a replacement sent elsewhere drops
/// the row (`replace`: the Aura attaches to nothing).
fn entering_attach(o: ObjRef, host: u32) -> Event {
    let me = ObjRef {
        slot: o.slot,
        incarnation: zone::next_incarnation(o.incarnation),
    };
    Event::new(K::Attach, 0).with_a(me.to_u32()).with_b(host)
}

/// Where a resolved spell goes (CR 608.2n, 608.3): a permanent spell (one
/// with a permanent card type, CR 110.4) onto the battlefield, every other
/// spell to its owner's graveyard. The move is an ordinary `ZoneMove`
/// through `act`, so enters-the-battlefield replacements and triggers see
/// it and the fold stamps summoning sickness (302.6).
///
/// An Aura spell (an enchantment whose face is an Aura with a target,
/// 303.4a) enters attached to its target (608.3c: `Some(())` asks the
/// caller to attach it); with its target illegal (`dead` bit 0) it goes to
/// its owner's graveyard instead (608.3b, 608.3e). A permanent spell whose
/// controller is not its owner enters under its controller's control: the
/// `ZoneMove` fold keeps a resolving spell's controller (110.2a, 608.3).
fn destination<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    si: usize,
    owner: u8,
    targets: usize,
    dead: u8,
) -> Result<(u8, Option<()>, bool), StepError> {
    use gx_view::derive::Buffer;
    use gx_view::sba_cand::ty::{BATTLE, PERMANENT};
    // CR 716.3d: an Adventure resolves into exile, not the graveyard.
    let inset = cx.g.regions().slots.get(si).map(|s| s.cast_as);
    if inset == Some(gx_state::event::emit::cast_as::INSET) {
        return Ok((zone::exile(cx.layout_seats()), None, false));
    }
    cx.pull(gx_view::derive::ViewId::Chars)?;
    let t = gx_view::chars::get(&cx.d.view(), si).map_or(0, |e| gx_view::chars::types(&e));
    let gy = zone::graveyard(owner as usize);
    if t & PERMANENT == 0 {
        return Ok((gy, None, false));
    }
    let is_battle = t & BATTLE != 0;
    let (card, face) =
        cx.g.regions()
            .slots
            .get(si)
            .map_or((0, 0), |s| (s.card, s.face));
    // Enchantment (02-signature bit 5) with a target and an Aura face.
    let aura = t & (1 << 5) != 0
        && targets > 0
        && cx.env.derive.prog.face(card, face).attach == gx_view::ce::part::attach::AURA;
    if !aura {
        return Ok((zone::battlefield(cx.layout_seats()), None, is_battle));
    }
    if dead & 1 != 0 {
        return Ok((gy, None, false));
    }
    Ok((zone::battlefield(cx.layout_seats()), Some(()), is_battle))
}

pub use battle::{enumerate, resume};

/// CR 117.3b: after a resolution the active player (or the next live seat,
/// 800.4j) receives priority.
fn to_active<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<(), StepError> {
    let active =
        cx.g.regions()
            .header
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
