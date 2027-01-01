//! "Until" returns (CR 610.3, 610.3d): the one-shot effects one event made
//! happen together, with no stack object and no order decision.
//!
//! A delayed record `DELAY` made from a link row (`trigger::link::UNTIL`)
//! pends its row flagged [`pflag::ONE_SHOT`], with the object it returns in
//! `subject` (`trigger::link::named_of`). [`returns`] runs ahead of any
//! placement: it takes the lowest event batch that has such rows, every row
//! of that batch whichever seat controls it, and runs each row's routine
//! with `ctx.event_a` the object, into one batch held open across the runs
//! (`Exec::run_held`). The rows leave the pending area unplaced (`TriggerPut`
//! with `DROP`), then the held batch is emitted once: every object returns
//! at the same time, so each sees the others enter (CR 603.6a), and no
//! player orders them (CR 610.3: the return is not a triggered ability).
//!
//! A set exiled together has one record that holds it (`trigger::held`), and its row's event group
//! is the members still in exile: the routine runs once for each, into the same batch.
//!
//! A return that hears the beginning of a step (CR 603.7: "return it at the
//! beginning of the next end step") is a delayed triggered ability, not a
//! one-shot effect: its row is not `ONE_SHOT`, so it waits with the seat's
//! other triggers, is ordered with them (CR 603.3b), and resolves as a stack
//! object ([`spell`]).
//!
//! A permanent that phased out until the event (CR 610.4) phases in the same way: it is still the object
//! the record names or holds, on the battlefield and phased out.
//!
//! A record of the engine's own [`UNTIL_RETURN`] (a real card's "exile ...
//! until this leaves the battlefield", CR 610.3) runs [`UNTIL_RETURN_OPS`];
//! any other runs its program row's routine.
//!
//! Cost: one pass over the used pending rows per trigger-order step to find
//! a `ONE_SHOT` row; nothing more when there is none. No allocation.

use gx_prog::op::Ctx as Slot;
use gx_state::event::emit::{pflag, trig_put};
use gx_state::event::{Event, EventKind as K, commit_guard, emit_control, guard, undo_guard};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::Pending;

use super::super::phasing::is_out;
use super::{Ctx, GameStore, StepError, used};
use crate::exec::{Context, Exec, ExecError, Routine, Work};
pub use crate::marks::routine::{
    ENCORE_SAC, MYRIAD_EXILE, UNTIL_PHASE_IN_TAPPED, UNTIL_RETURN, UNTIL_RETURN_HAND,
};
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Mode, Opcode};

/// The return of [`UNTIL_RETURN`] (CR 610.3, 610.3c): `GET r1, ctx.event_a,
/// #OWNER; PUT_ONTO_BATTLEFIELD ctx.event_a, r1, #0; RET`, the named object
/// onto the battlefield under its owner's control.
pub const UNTIL_RETURN_OPS: [Op; 3] = [
    Op::new(
        Opcode::Get,
        (Mode::Reg as u8) | ((Mode::Ctx as u8) << 2) | ((Mode::Imm as u8) << 4),
        1,
        Slot::EventA as u16,
        gx_prog::filter::prop::OWNER as u16,
    ),
    Op::new(
        Opcode::PutOntoBattlefield,
        (Mode::Ctx as u8) | ((Mode::Reg as u8) << 2) | ((Mode::Imm as u8) << 4),
        Slot::EventA as u16,
        1,
        0,
    ),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The return of [`UNTIL_RETURN_HAND`] (CR 610.3): `MOVE ctx.event_a, #HAND,
/// #EFFECT; RET`, returning the exiled card to its owner's hand.
pub const UNTIL_RETURN_HAND_OPS: [Op; 2] = [
    Op::new(
        Opcode::Move,
        (Mode::Ctx as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Imm as u8) << 4),
        Slot::EventA as u16,
        crate::exec::zone_code::HAND as u16,
        gx_state::zone::Cause::Effect as u16,
    ),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The return of a permanent that phased out until the event (CR 610.4): `PHASE_IN ctx.event_a; RET`,
/// with what phased out with it (CR 702.26g).
pub const UNTIL_PHASE_IN_OPS: [Op; 2] = [
    Op::new(Opcode::PhaseIn, Mode::Ctx as u8, Slot::EventA as u16, 0, 0),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// The return of [`UNTIL_RETURN`] as a delayed triggered ability on the stack
/// (CR 603.7, 603.7c, 110.2a, 603.6a): every exiled card the delayed record
/// names (one-member event group) or holds (the whole exiled set) returns to
/// the battlefield under its owner's control in one batch (`BATCH_OPEN;
/// FOR_EACH_OBJ r0, EVENT_GROUP; PUT_ONTO_BATTLEFIELD r0, ctx.controller,
/// #OWNER; NEXT; BATCH_CLOSE; RET`).
pub const DELAYED_RETURN_OPS: [Op; 6] = [
    MYRIAD_EXILE_OPS[0],
    MYRIAD_EXILE_OPS[1],
    Op::new(
        Opcode::PutOntoBattlefield,
        (Mode::Reg as u8) | ((Mode::Ctx as u8) << 2) | ((Mode::Imm as u8) << 4),
        0,
        Slot::Controller as u16,
        crate::exec::put_flag::OWNER,
    ),
    MYRIAD_EXILE_OPS[3],
    MYRIAD_EXILE_OPS[4],
    MYRIAD_EXILE_OPS[5],
];

/// The [`UNTIL_RETURN`] routine as a stack object's effect: a return at the
/// beginning of a step is a delayed triggered ability (CR 603.7, 603.7c), so
/// it goes on the stack and resolves through `control::resolve`, returning
/// every card its event group holds under its owner's control in one batch.
pub fn spell() -> gx_prog::spell::Spell<'static> {
    gx_prog::spell::Spell {
        cost: [0; 8],
        additional: [0; 8],
        targets: &[],
        ops: &DELAYED_RETURN_OPS,
        consts: &EVENT_GROUP_WORDS,
        regs: 1,
        timing: gx_prog::spell::Timing::Instant,
        routine: UNTIL_RETURN,
        modes: 0,
        x: 0,
        divide: 0,
        gift: false,
    }
}

/// The exile of [`MYRIAD_EXILE`] (CR 702.116a, 603.7a): every token the one
/// delayed record holds, exiled together in one batch (`BATCH_OPEN; FOR_EACH_OBJ
/// r0, EVENT_GROUP; EXILE r0; NEXT; BATCH_CLOSE; RET`). A member that left
/// the battlefield and came back is another object (CR 400.7) and is not in
/// the group.
pub const MYRIAD_EXILE_OPS: [Op; 6] = [
    Op::new(Opcode::BatchOpen, 0, 0, 0, 0),
    Op::new(
        Opcode::ForEachObj,
        (Mode::Reg as u8) | ((Mode::Imm as u8) << 2) | ((Mode::Imm as u8) << 4),
        0,
        0,
        4,
    ),
    Op::new(Opcode::Exile, Mode::Reg as u8, 0, 0, 0),
    Op::new(Opcode::Next, Mode::Imm as u8, 1, 0, 0),
    Op::new(Opcode::BatchClose, 0, 0, 0, 0),
    Op::new(Opcode::Ret, 0, 0, 0, 0),
];

/// [`Filter::EVENT_GROUP`](gx_prog::filter::Filter::EVENT_GROUP) encoded, the
/// constant pool of [`MYRIAD_EXILE_OPS`] (a test pins it to `encode`).
pub(super) const EVENT_GROUP_WORDS: [u32; 3] = [0x0000_0100, 0x00ff_0008, 1];

/// The [`MYRIAD_EXILE`] routine as a stack object's effect: myriad's
/// "exile the tokens at end of combat" is a delayed triggered ability
/// (CR 603.7a, 702.116a), the tokens its record holds read as the event group.
pub fn exile_spell() -> gx_prog::spell::Spell<'static> {
    gx_prog::spell::Spell {
        ops: &MYRIAD_EXILE_OPS,
        consts: &EVENT_GROUP_WORDS,
        regs: 1,
        routine: MYRIAD_EXILE,
        ..spell()
    }
}

/// [`ENCORE_SAC`] (CR 702.141a): `MYRIAD_EXILE_OPS` with `SACRIFICE` (CR 701.21a).
pub const ENCORE_SAC_OPS: [Op; 6] = [
    MYRIAD_EXILE_OPS[0],
    MYRIAD_EXILE_OPS[1],
    Op::new(Opcode::Sacrifice, Mode::Reg as u8, 0, 0, 0),
    MYRIAD_EXILE_OPS[3],
    MYRIAD_EXILE_OPS[4],
    MYRIAD_EXILE_OPS[5],
];

pub fn sacrifice_spell() -> gx_prog::spell::Spell<'static> {
    gx_prog::spell::Spell {
        ops: &ENCORE_SAC_OPS,
        routine: ENCORE_SAC,
        ..exile_spell()
    }
}

/// The lowest event batch with a pending "until" return. The controller of
/// the record may have left the game: the return is a one-shot effect, not
/// a triggered ability of its controller (CR 610.3), so it is not one of the
/// triggers a departure drops (CR 800.4d) and still happens (CR 800.4a: the
/// record's source left the battlefield by leaving the game).
fn lowest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Option<u16> {
    let r = cx.g.regions();
    used(r.pending_free, r.pending.len())
        .filter_map(|i| r.pending.get(i))
        .filter(|p| p.flags & pflag::ONE_SHOT != 0)
        .map(|p| p.batch)
        .min()
}

/// Does every "until" return of the lowest such batch at once (CR 610.3d).
/// `Ok(false)` when none is pending; `Ok(true)` once they are done, or wait
/// in a `Replace` frame (an entry choice of the returning objects, D4).
pub(in crate::control) fn returns<
    J: Journal,
    L: FullLog + ?Sized,
    G: GameStore,
    C: ChanceSource,
>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    // Each step of a round asks this, so all it does when nothing waits is look.
    match lowest(cx) {
        Some(batch) => returned(cx, batch).map(|()| true),
        None => Ok(false),
    }
}

/// Does the returns of `batch` ([`returns`]).
#[cold]
#[inline(never)]
fn returned<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    batch: u16,
) -> Result<(), StepError> {
    let drop = cx.batch()?;
    let m = guard::<J, L, G>(cx.g, cx.log).map_err(super::super::stall)?;
    match run_all(cx, batch, drop) {
        Ok(()) => {}
        Err(ExecError::Suspended { .. }) => {}
        Err(e) => {
            undo_guard::<J, L, G>(cx.g, cx.d, cx.log, m)?;
            return Err(match e {
                ExecError::Emit { err, .. } => err.into(),
                ExecError::Staging(_) => StepError::Stall(gx_state::journal::CapacityExceeded {
                    what: gx_state::journal::Capacity::ExecStaging,
                    need: 1,
                    free: 0,
                }),
                ExecError::Slots(_) => StepError::Stall(gx_state::journal::CapacityExceeded {
                    what: gx_state::journal::Capacity::Slots,
                    need: 1,
                    free: 0,
                }),
                _ => StepError::Exec(0),
            });
        }
    }
    commit_guard::<J, L, G>(cx.g, cx.log, m)
        .map_err(|e| StepError::from(gx_state::event::EmitError::Mark(e)))
}

/// Pending row `i`, when it is a `ONE_SHOT` row of `batch`.
fn waiting<G: GameStore>(g: &mut G, i: usize, batch: u16) -> Option<Pending> {
    let r = g.regions();
    let free = r.pending_free.get(i / 32)?;
    let p = r.pending.get(i)?;
    let runs = p.batch == batch && p.flags & pflag::ONE_SHOT != 0;
    (free & (1 << (i % 32)) == 0 && runs).then_some(*p)
}

/// The effect of return `routine`: a real card's exile names the engine's own (CR 610.3), a program
/// row serves every other.
fn routine_of(prog: &dyn gx_view::ce::part::Program, routine: u16) -> Option<Routine<'_>> {
    let (ops, consts) = match routine {
        UNTIL_RETURN => (&UNTIL_RETURN_OPS[..], &[][..]),
        UNTIL_RETURN_HAND => (&UNTIL_RETURN_HAND_OPS[..], &[][..]),
        UNTIL_PHASE_IN_TAPPED => (&UNTIL_PHASE_IN_OPS[..], &[][..]),
        _ => {
            let effect = prog.trigger_by_routine(routine)?.effect;
            (effect.ops, effect.consts)
        }
    };
    Some(Routine { ops, consts })
}

/// Object `k` that the return of row `p` is about: the one it names, or a member of the set its
/// record held (`trigger::held`), of which only those still in exile are there (CR 400.7).
fn object<G: GameStore>(g: &mut G, p: &Pending, k: usize) -> Option<u32> {
    if p.subject != 0 {
        return (k == 0).then_some(p.subject);
    }
    let targets = g.regions().targets;
    let (first, n) = crate::trigger::held::group_run(targets, p.group_at)?;
    let o = targets.get(first + k).filter(|_| k < n)?;
    Some(o.to_u32())
}

/// Taps the phased-out permanent `obj`, which phases in tapped (CR 610.4). It does so while it is out, in
/// a row of its own that no trigger is asked for: it does not become tapped as it phases in.
#[cold]
fn tap_out<G: GameStore, L: FullLog + ?Sized, J: Journal>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    obj: u32,
    batch: u16,
) -> Result<(), ExecError> {
    let r = g.regions();
    let si = gx_state::store::resolve(r.slots, ObjRef::from_u32(obj));
    let tapped = si
        .and_then(|si| r.slots.get(usize::from(si)))
        .is_none_or(|s| s.status & gx_state::zone::status::TAPPED != 0);
    if tapped {
        return Ok(());
    }
    let ev = Event::tap(batch, obj);
    gx_state::event::emit::<J, L, G>(g, d, log, &ev, &[])
        .map(|_| ())
        .map_err(|err| ExecError::Emit { pc: 0, row: 0, err })
}

/// The routine that brings `o` back for a row of the built-in `routine`, whose own is `rt`: one that is
/// phased out phases in, as it has changed no zone (CR 610.4, 702.26d), tapped where the row says so.
fn routine_for<'r, J: Journal, L: FullLog + ?Sized, G: GameStore>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    (o, routine): (u32, u16),
    rt: Routine<'r>,
    batch: u16,
) -> Result<Routine<'r>, ExecError> {
    if !is_out(g, o) {
        return Ok(rt);
    }
    if routine == UNTIL_PHASE_IN_TAPPED {
        tap_out::<G, L, J>((g, d, log), o, batch)?;
    }
    Ok(if routine == UNTIL_RETURN {
        Routine {
            ops: &UNTIL_PHASE_IN_OPS,
            consts: &[],
        }
    } else {
        rt
    })
}

/// Runs every `ONE_SHOT` row of `batch` into one held batch, drops each row
/// in batch `drop`, then emits the held batch.
fn run_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    batch: u16,
    drop: u16,
) -> Result<(), ExecError> {
    let active = super::super::step::active(cx.g);
    let prog = cx.env.derive.prog;
    let env = &mut *cx.env;
    let work = Work {
        staged: &mut *env.staged,
        payload: &mut *env.staging,
        derive: gx_view::derive::PullCx {
            prog,
            work: gx_view::derive::Work::work(&mut env.derive.work),
        },
    };
    let mut ex = Exec::new(Context::default(), work);
    let len = cx.g.regions().pending.len();
    for i in 0..len {
        let Some(p) = waiting(cx.g, i, batch) else {
            continue;
        };
        let routine = p.ability & !gx_view::trig_index::ABILITY_RECORD;
        if let Some(rt) = routine_of(prog, routine) {
            let mut ctx = Context::seats(p.controller, active);
            if let Some(s) = ctx.slots.get_mut(Slot::Source as usize) {
                *s = p.source;
            }
            // CR 610.3: each object the record names or holds rides in `ctx.event_a` in turn.
            let mut k = 0;
            while let Some(o) = object(cx.g, &p, k) {
                k += 1;
                if let Some(s) = ctx.slots.get_mut(Slot::EventA as usize) {
                    *s = o;
                }
                let rt = routine_for::<J, L, G>((cx.g, cx.d, cx.log), (o, routine), rt, drop)?;
                let parts = (&mut *cx.g, &mut *cx.d, &mut *cx.log, &mut *env.chance);
                ex.run_held::<J, L, G, C>(parts, &rt, ctx, super::super::resolve::BUDGET)?;
                // Engine point (CR 610.3): only the first of a held set comes back.
                if gx_state::mutant::on("held-return-takes-one") {
                    break;
                }
            }
        }
        // CR 610.3: the return is not put on the stack; its row goes unplaced.
        let ev = Event::new(K::TriggerPut, drop)
            .with_c(i as u32)
            .with_cause(trig_put::DROP);
        emit_control::<J, L, G>(cx.g, cx.d, cx.log, &ev, &[]).map_err(|err| ExecError::Emit {
            pc: 0,
            row: 0,
            err,
        })?;
        // Engine point: the returns of one event no longer happen together.
        if gx_state::mutant::on("until-returns-one-at-a-time") {
            break;
        }
    }
    ex.flush_held::<J, L, G>(cx.g, cx.d, cx.log)
}

#[cfg(test)]
mod tests {
    use super::EVENT_GROUP_WORDS;

    /// The exile routine's constant pool is the encoded event-group filter.
    #[test]
    fn the_exile_pool_is_the_event_group_filter() {
        let mut w = [0u32; 3];
        assert_eq!(gx_prog::filter::Filter::EVENT_GROUP.encode(&mut w), 3);
        assert_eq!(w, EVENT_GROUP_WORDS);
    }
}
