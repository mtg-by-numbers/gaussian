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
//!    finishes, the ability leaves the stack (audit W4B-1).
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
//!    restarts at its pc past every batch it emitted (audit
//!    W4-7), so `DRAW n` draws the rest; `DEAL_DAMAGE`, one batch with its
//!    results (07 "Damage"), is done.
//! 4. At the end: the targets run is released, a permanent spell enters
//!    the battlefield (608.3, [`destination`]; an Aura attached to its
//!    target, 608.3c, or to the graveyard with it illegal), any other spell goes to its
//!    owner's graveyard (608.2n), or an ability leaves by `PopStack`, all
//!    through `act` so replacements and triggers see the move (D4; a choice there sets
//!    [`flag::LEAVING`]); the frame pops
//!    and the active player receives priority (CR 117.3b).

use core::mem::offset_of;

use gx_state::event::emit::set_tail;
use gx_state::event::{Event, EventKind as K};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d04_control_stack::FrameResolve;
use gx_state::store::d13_multiplayer::SeatHeader;
use gx_state::zone;

use super::{Ctx, Decision, DecisionKind, Flow, FrameRef, GameStore, StepError, cast, priority};
use crate::exec::{Context, Exec, ExecError, Regs, Routine, Work};
use crate::legal::Sink;
use crate::target;

pub(in crate::control) mod aside;
pub(crate) mod battle;
pub(crate) mod begin_cast;
mod bestow;
pub(crate) mod copy_legal;
pub(crate) mod copy_order;
mod finish;
pub(crate) mod fused;
pub(in crate::control) mod later;
mod levels;
mod linked;
mod mutate;
pub(crate) mod splice;
mod tail;
use begin_cast::begin_cast;
use finish::finish;
use levels::level_or_solve;
pub use tail::has_tail;
use tail::init_tail;

pub(crate) const OBJ: usize = offset_of!(FrameResolve, obj);
pub(super) const CTL: usize = offset_of!(FrameResolve, ctl);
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
    /// (CR 310.9a, 310.12a), or a mutating creature spell on where it goes (702.140c).
    pub const CHOOSING_PROTECTOR: u8 = 8;
    /// A resolving Siege spell's protector choice has been answered (`aux` low
    /// byte holds `seat + 1`), or a mutating spell's place (1 on top).
    pub const PROTECTOR_CHOSEN: u8 = 16;
    /// A fused split spell runs its right half (CR 702.102d).
    pub const RIGHT_HALF: u8 = 32;
    /// The controller orders the copies a routine just made (CR 707.10d); `aux`
    /// holds `n << 16 | k`.
    pub const ORDERING: u8 = 64;
    /// A spliced card's text runs (CR 702.47b, 612.10): the header `routine`
    /// names it.
    pub const SPLICED_PART: u8 = 128;
}

/// Whether the `Resolve` frame `f` runs a spliced card's text (CR 702.47b).
pub(crate) fn in_splice<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> bool {
    cx.read(f.at as usize + FLAGS, 1) as u8 & flag::SPLICED_PART != 0
}

fn reg_at(i: usize) -> usize {
    REGS + 4 * i
}

/// The `Resolve` frame's handler (CR 608.2).
#[inline(never)]
pub fn run<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Flow, StepError> {
    let at = f.at as usize;
    let o = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    let fl = cx.read(at + FLAGS, 1) as u8;
    if let Some(flow) = waiting(cx, f, fl)? {
        return Ok(flow);
    }
    let prog = cx.env.derive.prog;
    let routine = cx.read(at + offset_of!(FrameResolve, routine), 2) as u16;
    let (si, found, ability, fused) = fused::lookup(cx.g, prog, o, (routine, fl));
    if let Some(r) = battle::protector(cx, f, (o, fl), found.as_ref()) {
        return r;
    }
    let Some(spell) = found else {
        return stub(cx, f, o, ability, fl);
    };
    if fl & flag::RECHECKED == 0 {
        if let Some(flow) = recheck(cx, f, o, si, ability, &spell)? {
            return Ok(flow);
        }
        if let Some(card) = fused {
            fused::split_dead(cx, f, card, (o, spell))?;
        }
    }
    let regs = load_regs(cx, at);
    let ctl = cx.read(at + CTL, 1) as u8;
    let (iter, aux) = (cx.read(at + ITER, 2) as u16, cx.read(at + AUX, 4) as u32);
    let (ctx, source, triggered) = resolve_ctx(cx.g, prog, (si, o), ability, ctl);
    let half = splice::half(prog, (fused, fl, routine), spell);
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
    // A spell's text goes on after the spell itself has left the stack (CR 608.2m).
    ex.explicit_routine = splice::routine(prog, (fused, fl, routine), spell, !ability);
    reads_of(&mut ex, cx.g, f, (o, si.filter(|_| ability), triggered));
    let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, BUDGET);
    // CR 608.2g: the text's controller casts, or the player a `CAST` names.
    let caster = ex.caster.unwrap_or(ctl);
    let (regs, last, iter, aux) = (ex.regs, ex.pc.saturating_sub(1), ex.iter, ex.aux);
    env.stalls = env.stalls.saturating_add(ex.unlinked);
    match r {
        Ok(_) => {
            if cx.game_over() || super::turn_end::ending(cx) {
                return done(cx);
            }
            if let Some(card) = fused.filter(|_| fl & flag::RIGHT_HALF == 0) {
                return fused::to_right(cx, f, o, card);
            }
            if ability {
                level_or_solve(cx, (si, triggered), (source, f.at), (rt.ops, last))?;
            }
            let n = cast::modes::count(cx.g, prog, &spell, o, !ability && cx.env.has_casting);
            splice::end(cx, f, o, (n, spell.targets.len().min(8)))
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
            let card = ObjRef::from_u32(card);
            cx.env.cost_for = crate::exec::cast_flag::cost_of(aux)
                .map(|row| (card.slot, super::cast::RecAt::of_permit(row)));
            let begun = begin_cast(cx, (f, kept), (caster, card, flags), (face, mode));
            cx.env.cost_for = None;
            begun
        }
        Err(e) => {
            crate::exec::choice::resolve(cx, f, e, &regs, [u64::from(iter), u64::from(aux)], last)
        }
    }
}

/// What `ex` reads of the stack object `o` beside its text: the set registers of frame `f`, its
/// chosen mode and, for an ability in slot `si`, its time and event group.
fn reads_of<G: GameStore>(
    ex: &mut Exec<'_>,
    g: &mut G,
    f: FrameRef,
    (o, si, triggered): (ObjRef, Option<usize>, bool),
) {
    ex.sets = has_tail(f).then_some(f.at + FrameResolve::SIZE as u16);
    // CR 603.3c, 700.2a: `Opcode::Mode` reads this object's chosen mode.
    ex.stack_obj = o.to_u32();
    // CR 701.27g, 701.28f (ability timestamp) and CR 603.2c (batch event group).
    if let Some(si) = si
        && let Some(s) = g.regions().slots.get(si)
    {
        ex.since = Some(s.timestamp);
        if triggered && s.choice_at != 0 {
            ex.group = linked::group_handle(g, si);
        }
    }
}

/// Runs the ops from `start` to `end` of the text of frame `f` once more, without moving the frame
/// on: they fill set registers that a choice open above it reads (CR 610.3, 800.4a). The caller
/// makes sure that they only read the game. Nothing for a text that is gone. The op the run went to
/// when it jumped past `end`: the text asks nothing there any more (CR 608.2d).
pub(crate) fn run_again<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    (start, end): (u16, u16),
) -> Result<Option<u16>, StepError> {
    let at = f.at as usize;
    let o = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    let fl = cx.read(at + FLAGS, 1) as u8;
    let prog = cx.env.derive.prog;
    let routine = cx.read(at + offset_of!(FrameResolve, routine), 2) as u16;
    let (si, found, ability, fused) = fused::lookup(cx.g, prog, o, (routine, fl));
    let Some(spell) = found else {
        return Ok(None);
    };
    let regs = load_regs(cx, at);
    let ctl = cx.read(at + CTL, 1) as u8;
    let (ctx, _, triggered) = resolve_ctx(cx.g, prog, (si, o), ability, ctl);
    let half = splice::half(prog, (fused, fl, routine), spell);
    let rt = Routine {
        ops: half.ops.get(..usize::from(end)).unwrap_or(half.ops),
        consts: half.consts,
    };
    let (mut regs, mut pc) = (regs, start);
    loop {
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
        (ex.regs, ex.pc) = (regs, pc);
        ex.explicit_routine = splice::routine(prog, (fused, fl, routine), spell, !ability);
        reads_of(&mut ex, cx.g, f, (o, si.filter(|_| ability), triggered));
        let r = ex.run::<J, L, G, C>(cx.g, cx.d, cx.log, &mut *env.chance, &rt, BUDGET);
        match r {
            // CR 614.17b: what can't be sacrificed leaves the set, and the run goes on.
            Err(ExecError::Sift { pc: next, reg }) => {
                (regs, pc) = (ex.regs, next);
                crate::exec::choice::sift(cx, f, reg)?;
            }
            // The run ends where the ops to run do.
            Err(ExecError::Pc(p)) if p == end => return Ok(None),
            // A jump to past the question: one candidate is left, so it is taken unasked.
            Err(ExecError::Pc(p)) if p > end => return Ok(Some(p)),
            Err(e) => return Err(crate::control::exec_error(e, end)),
            Ok(_) => return Err(StepError::BadSetup),
        }
    }
}

/// Engine points `resolving-spell-does-nothing` and `resolving-ability-does-nothing`: wrong, the
/// spell or the ability leaves the stack and none of its text is followed (CR 608.2c).
fn unread<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> Result<Option<Flow>, StepError> {
    let (spell, trigger) = (
        gx_state::mutant::on("resolving-spell-does-nothing"),
        gx_state::mutant::on("resolving-ability-does-nothing"),
    );
    if !spell && !trigger {
        return Ok(None);
    }
    let o = ObjRef::from_u32(cx.read(f.at as usize + OBJ, 4) as u32);
    let ability =
        (cx.g.regions().slots.get(usize::from(o.slot))).is_some_and(|s| s.stack_source != 0);
    if if ability { trigger } else { spell } {
        return finish(cx, f, o, 0, false).map(Some);
    }
    Ok(None)
}

/// A resolution that only finishes a step it began: the leave that waits in a
/// `Replace` frame, or the copies' order (CR 707.10d).
fn waiting<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    fl: u8,
) -> Result<Option<Flow>, StepError> {
    if let Some(flow) = unread(cx, f)? {
        return Ok(Some(flow));
    }
    if fl & flag::LEAVING != 0 {
        return finish::left(cx, f).map(Some);
    }
    if fl & flag::ORDERING != 0 {
        return copy_order::run(cx, f).map(Some);
    }
    Ok(None)
}

/// `ctx.x` of a resolving object: a spell's or an activated ability's own
/// announced X (CR 107.3a), or the number a cost recorded, below 0 too (CR 107.1b); for a triggered ability the X its source was cast
/// with, kept in its amount as it triggered (CR 107.3m, 113.7a), which the
/// compiler lets only the source's own enters trigger read.
fn ctx_x<G: GameStore>(g: &mut G, slot: (u32, i32), amount: u32, triggered: bool) -> u32 {
    // Engine point (CR 107.3i): wrong, a spell's or ability's X reads 0.
    if !triggered {
        return slot.1.cast_unsigned() * u32::from(!gx_state::mutant::on("x-reads-zero"));
    }
    // Wrong engine: X read from the live source as the ability resolves.
    if gx_state::mutant::on("trigger-cast-x-read-live") {
        let n = crate::trigger::cond::source_cast_x(g, slot.0);
        return u32::try_from(n).unwrap_or(0);
    }
    amount
}

/// Execution context for a resolving spell or ability: seats, `ctx.source`
/// (CR 113.7a, 608.2h) and `ctx.x` (CR 107.3a, D17).
#[inline]
pub(crate) fn resolve_ctx<G: GameStore>(
    g: &mut G,
    prog: &dyn gx_view::derive::Program,
    (si, o): (Option<usize>, ObjRef),
    ability: bool,
    ctl: u8,
) -> (Context, u32, bool) {
    use gx_state::event::push_ability::ACTIVATED;

    let mut ctx = Context::seats(ctl, super::step::active(g));
    let slot_info = si.and_then(|si| {
        g.regions().slots.get(si).map(|s| {
            let x = cast::paid_cost::recorded_x(prog, s);
            (s.stack_source, x, s.cast_flags, s.choice_at)
        })
    });
    // `ctx.source`: a spell's own object; an ability's source (CR 113.7a,
    // 608.2h), whose departure the ops see as a stale ref.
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
    // subject's LKI row (D17) never an X: 0.
    let triggered =
        ability && slot_info.is_none_or(|(src, _, fl, _)| src == 0 || fl & ACTIVATED == 0);
    let amount = si
        .and_then(|i| g.regions().slots.get(i))
        .map_or(0, |x| x.counters_1 & 0xFFFF);
    let x = ctx_x(
        g,
        slot_info.map_or((0, 0), |(src, cx, _, _)| (src, cx)),
        amount,
        triggered,
    );
    if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::X as usize) {
        *s = x;
    }
    // CR 610.3, 610.4: a delayed trigger's object rides in `ctx.event_a`;
    // otherwise a player-event trigger's seat rides there (D-M5, CR 603.2).
    if triggered {
        let named = if slot_info.is_some_and(|(_, _, _, ch)| ch != 0) {
            linked::named(g, si)
        } else {
            None
        };
        let ev_a = named.or_else(|| crate::trigger::player::resolving_seat(g, si));
        if let Some(v) = ev_a
            && let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::EventA as usize)
        {
            *s = v;
        }
        // CR 603.2, 120.3: "that much", `counters[1]` bits 0 to 15 (08 "Event words").
        if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::EventN as usize) {
            let n = si
                .and_then(|i| g.regions().slots.get(i))
                .map_or(0, |x| x.counters_1 & 0xFFFF);
            // CR 615.5: a text after damage that no event triggered has the amount of that damage.
            *s = if n == 0 {
                super::replace::damage_before(g)
            } else {
                n
            };
        }
    } else if slot_info.is_some_and(|(_, _, _, ch)| ch != 0) {
        // CR 702.49c, 400.7j: choice word 0 is the defender bound at cost, or what a cost recorded of
        // the object it took; else `u32::MAX`.
        if let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::EventA as usize) {
            *s = slot_info
                .and_then(|(_, _, _, ch)| gx_state::event::stack_word::run(ch))
                .and_then(|(first, _)| g.regions().choices.get(first).copied())
                .unwrap_or(u32::MAX);
        }
    } else if let Some(obj) = paid_live_object(g, si)
        && let Some(s) = ctx.slots.get_mut(gx_prog::op::Ctx::EventA as usize)
    {
        *s = obj;
    }
    (ctx, source, triggered)
}

/// The live object linked to resolving spell `si` via `paid_object` (CR 608.2h: a card revealed as
/// an additional cost whose power is read as the spell resolves).
fn paid_live_object<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    si: Option<usize>,
) -> Option<u32> {
    if gx_state::mutant::on("shown-card-live-power-unread") {
        return None;
    }
    let i = si?;
    let r = g.regions();
    let sl = r.slots.get(i)?;
    let on = ObjRef {
        slot: i as u16,
        incarnation: sl.incarnation,
    }
    .to_u32();
    let tag = super::cast::paid_object::rows(r.links, r.links_free, on).next()?;
    let (slot, low) = (tag & 0x0FFF, tag >> 12);
    let p = r.slots.get(usize::from(slot))?;
    (p.zone != gx_state::zone::NONE && p.incarnation & 0x000F == low).then_some(
        ObjRef {
            slot,
            incarnation: p.incarnation,
        }
        .to_u32(),
    )
}

/// CR 709.3b: a wrong engine resolves the half of a split spell that was not
/// cast (debug builds only).
#[cfg(debug_assertions)]
fn other_half<'p>(
    prog: &'p dyn gx_view::derive::Program,
    s: &gx_state::store::d01_store_identity_zones::Slot,
) -> Option<gx_prog::spell::Spell<'p>> {
    let half = s.cast_as == gx_state::event::emit::cast_as::HALF && matches!(s.face, 1 | 2);
    if half && gx_state::mutant::on("other-half-on-stack") {
        return prog.spell(s.card, 3 - s.face);
    }
    None
}

/// No wrong engine outside debug builds.
#[cfg(not(debug_assertions))]
#[inline(always)]
fn other_half<'p>(
    _: &'p dyn gx_view::derive::Program,
    _: &gx_state::store::d01_store_identity_zones::Slot,
) -> Option<gx_prog::spell::Spell<'p>> {
    None
}

/// The routine a stack object resolves with, chosen by the object's kind
/// so a routine id never reaches another kind's table (CR 608.2): a spell (no source) its spell
/// routine, an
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
        other_half(prog, s).or_else(|| prog.spell_by_routine(r))
    } else if s.stack_source == gx_state::event::emit::SOURCELESS
        && let Some(sp) = crate::trigger::inherent::sourceless_spell(r)
    {
        Some(sp)
    } else if s.cast_flags & (ACTIVATED | PROGRAM) == 0 && crate::trigger::keyword::is_ward(r) {
        Some(crate::trigger::keyword::ward_spell(prog, r))
    } else if s.cast_flags & (ACTIVATED | PROGRAM) == 0
        && let Some(sp) = crate::trigger::suspend::spell(r)
    {
        Some(sp)
    } else if s.cast_flags & (ACTIVATED | PROGRAM) == 0 && r == crate::trigger::siege::SIEGE_DEFEAT
    {
        Some(crate::trigger::siege::spell())
    } else if s.cast_flags & (ACTIVATED | PROGRAM) == 0
        && let Some(sp) = crate::trigger::repl_reflex::spell_of(r)
    {
        Some(sp)
    } else if s.cast_flags & ACTIVATED == 0 && r == crate::trigger::rebound::REBOUND {
        Some(crate::trigger::rebound::spell())
    } else if s.cast_flags & ACTIVATED != 0 {
        prog.ability_by_routine(r).map(|a| a.effect)
    } else if s.cast_flags & PROGRAM != 0 && r == crate::marks::routine::UNTIL_RETURN {
        Some(super::trigger::until_return_spell())
    } else if s.cast_flags & PROGRAM != 0 && r == crate::marks::routine::MYRIAD_EXILE {
        Some(super::trigger::myriad_exile_spell())
    } else if s.cast_flags & PROGRAM != 0 && r == crate::marks::routine::ENCORE_SAC {
        Some(super::trigger::encore_sac_spell())
    } else if s.cast_flags & PROGRAM != 0 && r & gx_view::trig_index::ABILITY_RECORD == 0 {
        prog.trigger_by_routine(r).map(|t| t.effect)
    } else {
        None
    }
}

/// Whether target register `i` keeps its value `v`: live targets, plus departed object targets
/// whose last controller is read (`marks::link::LEFT_CONTROLLER`, CR 608.2h).
fn keep_target_reg(ok: bool, v: u32) -> bool {
    ok || (v >= crate::exec::SEAT_LIMIT && v != crate::exec::UNCHOSEN)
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
    // trigger index.
    let triggered = ability && !si.is_some_and(|si| activated(cx.g, si));
    // The condition reads `chars` now, not as last pulled (F28); only a
    // triggered ability pays the pull.
    if triggered {
        cx.pull(gx_view::derive::ViewId::Chars)?;
        if !si.is_some_and(|si| crate::trigger::still_holds(&*cx.g, &*cx.d, si)) {
            return finish(cx, f, o, spell.targets.len().min(8), true).map(Some);
        }
    }
    // CR 702.33g, 702.96a, 702.148a: compute alt-branch inactive targets once
    // (never for abilities or untargeted spells), reuse for both range and dead.
    let alt_skip = if !triggered && cx.env.has_casting && !spell.targets.is_empty() {
        cast::inactive_alt_mask(cx.g, cx.env.derive.prog, o)
    } else {
        0
    };
    // CR 700.2c, 608.2b: a modal spell's chosen modes' targets alone.
    let rg = cast::modes::range_with(cx.g, cx.env.derive.prog, spell, o, false).without(alt_skip);
    let n = rg.len();
    let t = cast::targets_of(cx.g, o, rg.end());
    let by = si
        .and_then(|i| cx.g.regions().slots.get(i))
        .map_or((0, 0), |s| (s.controller(), s.stack_source));
    // CR 702.16b: an ability's colours are its source's (REVIEW F1).
    let colours = target::stack_colours(cx, o.to_u32())?;
    let (mut live, mut dead, mut chosen, mut live_mask) = (0, 0u8, 0, 0u8);
    let main = spell.targets.len().min(8);
    let each = spell.targets.iter().zip(t).enumerate();
    for (i, (spec, v)) in each.take(rg.end()).filter(|e| rg.has(e.0)) {
        let ok = target::legal_again(cx, spec, v, by, colours, o.to_u32())?;
        live += usize::from(ok);
        chosen += usize::from(v != crate::exec::UNCHOSEN);
        dead |= u8::from(!ok) << i;
        if ok {
            live_mask |= 1 << i;
        }
        if keep_target_reg(ok, v) {
            cx.set(at + reg_at(i), 4, u64::from(v))?;
        }
    }
    if dead != 0 && live_mask != 0 {
        cast::shared::recheck_resolve(
            cx,
            spell.targets,
            &t,
            (&mut live_mask, &mut dead, &mut live),
        )?;
    }
    cast::candidates::total::recheck_resolve(
        cx,
        (o, spell.routine),
        &t,
        live_mask,
        (&mut dead, &mut live),
    )?;
    // CR 702.47d: the spliced parts' targets count with the spell's.
    let (spliced, pn, plive, pchosen) = splice::recheck(cx, f, o, main, (by, colours))?;
    // CR 608.2b: an "X target" run word's picks are rechecked; an illegal one is dropped.
    let (rlive, rchosen) = cast::run::recheck(cx, (o, spell), by, colours)?;
    let (n, mut live, chosen) = (n + pn, live + plive + rlive, chosen + pchosen + rchosen);
    // CR 601.2c, 608.2b: a word X bounds keeps the targets still legal.
    let counted = cx.env.derive.prog.target_counts(spell.routine) != 0;
    if counted && (dead != 0 || rlive < rchosen) && cast::count::any_gone_fizzles() {
        live = 0;
    }
    // CR 702.33g, 702.96a, 702.148a: unchosen conditional target registers hold no target.
    let dead = dead | cast::unkicked_mask(cx.g, spell, o) | alt_skip;
    if dead != 0 {
        cx.set(at + DEAD, 1, u64::from(dead))?;
    }
    let regs = splice::regs(cx.g, cx.env.derive.prog, o, spell.regs);
    init_tail(cx, f, regs)?;
    cx.set(at + FLAGS, 1, u64::from(fl | flag::RECHECKED))?;
    // CR 608.2m: a spell that its own text moves goes on with the spliced texts.
    let moves = spliced && later::moves_itself(spell.ops);
    // 608.2b: no target legal, it does not resolve: a spell, permanent or
    // not, goes to its owner's graveyard. One whose
    // "up to" targets were all left unchosen has none, and resolves (601.2c).
    let none = counted && gx_state::mutant::on("target-count-none-fizzles");
    if n > 0
        && live == 0
        && (chosen > 0 || none || cast::candidates::upto::mask_of(cx, o.slot) == 0)
    {
        // CR 702.103e: a bestowed Aura spell resolves as a creature spell.
        let removed = !bestow::ended(cx, o, si)?;
        return finish(cx, f, o, n, removed).map(Some);
    }
    if moves {
        later::keep(cx, f, o)?;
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
    // waits on a replacement choice holds them whole, as a step's does). It
    // then leaves the stack (608.2n). Engine point
    // `rad-ability-stays-on-stack`: wrong, the frame pops and leaves it there.
    if super::rad::is_rad(cx.g, o) {
        let n = super::rad::rows(cx, o)?;
        return match super::step::propose(cx, f.at, n)? {
            super::step::Proposed::Suspended => mark(cx, f, flag::PROPOSED),
            super::step::Proposed::Done(_) => {
                if gx_state::mutant::on("rad-ability-stays-on-stack") {
                    return done(cx);
                }
                finish(cx, f, o, 0, false)
            }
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
/// the turn or combat phase is being ended (CR 725.1c, 725.2c: no priority), or it was a routine run in
/// place of a draw, whose effect goes on (CR 614.11).
fn done<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<Flow, StepError> {
    let part = (cx.top()).is_some_and(|f| super::replace::is_routine(cx, f));
    cx.pop()?;
    if part {
        // Engine point (CR 704.3, 603.3, wrong): a player gets priority as if an ability had resolved.
        if gx_state::mutant::on("draw-routine-ends-as-an-ability") {
            to_active(cx)?;
            let holder = priority::holder(cx.g);
            priority::push(cx, holder)?;
        }
        return Ok(Flow::Continue);
    }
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

/// Whether the `CAST` that waits in the `Resolve` frame at `at` exiles its spell instead of letting
/// it be put into a graveyard (`cast_flag::INTO_EXILE`, CR 614.1a).
pub(in crate::control) fn exiles<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    at: u16,
) -> bool {
    cx.read(usize::from(at) + AUX, 4) as u32 & crate::exec::cast_flag::EXILES != 0
}

/// Register `reg` of the `Resolve` frame at `at`, as it was when the frame suspended; `None`
/// past the frames.
pub(super) fn reg_value<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    at: u16,
    reg: u8,
) -> Option<u32> {
    let i = usize::from(at) + reg_at(usize::from(reg));
    let b = g.regions().frames.get(i..i + 4)?;
    <[u8; 4]>::try_from(b).ok().map(u32::from_le_bytes)
}

/// CR 121.6c: once a replacement applied to the draw that the `DRAW` of a `Resolve` frame waits
/// on, the card kept for the text after it ([`AUX`]) is not one that draw drew, wherever it went.
/// `acted` is the draw's batch, finished or at its next question.
pub(super) fn draw_replaced<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    acted: crate::act::Acted,
) -> Result<(), StepError> {
    use crate::act::Acted;
    let (Acted::Done { result, .. } | Acted::Suspended { result, .. }) = acted;
    if result == 0 || crate::replace::drawn::keeps_its_card() {
        return Ok(());
    }
    let mut f = cx.top();
    // At its next question the batch waits above the frame of its text.
    while let (Acted::Suspended { .. }, Some(q)) = (acted, f)
        && matches!(q.kind, super::FrameKind::Replace | super::FrameKind::Choose)
    {
        f = cx.frame(q.below);
    }
    let Some(f) = f.filter(|f| f.kind == super::FrameKind::Resolve) else {
        return Ok(());
    };
    let at = f.at as usize;
    if cx.read(at + AUX, 4) == 0 {
        return Ok(());
    }
    let o = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    let fl = cx.read(at + FLAGS, 1) as u8;
    let routine = cx.read(at + offset_of!(FrameResolve, routine), 2) as u16;
    let prog = cx.env.derive.prog;
    let (_, found, _, fused) = fused::lookup(cx.g, prog, o, (routine, fl));
    let waits = found.and_then(|spell| {
        let ops = splice::half(prog, (fused, fl, routine), spell).ops;
        ops.get(usize::from(f.pc)).map(|op| op.opcode)
    });
    // The word is another op's own otherwise.
    if waits == Some(gx_prog::op::Opcode::Draw as u8) {
        cx.set(at + AUX, 4, 0)?;
    }
    Ok(())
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

/// The legal list of a `Resolve` frame's decision: the copy order's, else a
/// Siege protector's.
#[inline(never)]
pub fn enumerate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    kind: DecisionKind,
    sink: &mut Sink,
) {
    if cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ORDERING != 0 {
        copy_order::enumerate(cx, f, kind, sink);
    } else if mutate::asks(cx, f) {
        mutate::enumerate(cx, f, kind, sink);
    } else {
        battle::enumerate(cx, f, kind, sink);
    }
}

/// Answers a `Resolve` frame's decision: a copy order's pick, else a Siege protector's.
#[inline(never)]
pub fn resume<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
    d: Decision,
    action: u32,
) -> Result<(), StepError> {
    if cx.read(f.at as usize + FLAGS, 1) as u8 & flag::ORDERING != 0 {
        copy_order::resume(cx, f, d, action)
    } else if mutate::asks(cx, f) {
        mutate::resume(cx, f, action)
    } else {
        battle::resume(cx, f, d, action)
    }
}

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
    let mut to = priority::first_live(active, cx.live_mask(), cx.seats());
    // Engine point (CR 117.3b): after a resolution priority goes to the seat
    // after the active one.
    if gx_state::mutant::on("resolve-passes-priority") {
        to = priority::next_live(to, cx.live_mask(), cx.seats());
    }
    if priority::holder(cx.g) != to {
        let b = cx.batch()?;
        cx.emit_with(&Event::new(K::PriorityTo, b).with_seat(to), &[])?;
    }
    Ok(())
}

/// The constant-pool words of the resolving routine in frame `at`.
pub(crate) fn frame_words<'p, J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, 'p, J, L, G, C>,
    at: usize,
) -> &'p [u32] {
    let o = ObjRef::from_u32(cx.read(at + OBJ, 4) as u32);
    let fl = cx.read(at + FLAGS, 1) as u8;
    let routine = cx.read(at + offset_of!(FrameResolve, routine), 2) as u16;
    let prog = cx.env.derive.prog;
    let (_, found, _, fused) = fused::lookup(cx.g, prog, o, (routine, fl));
    found
        .map(|spell| splice::half(prog, (fused, fl, routine), spell).consts)
        .unwrap_or(&[])
}
