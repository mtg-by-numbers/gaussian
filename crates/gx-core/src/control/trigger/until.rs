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

use super::{Ctx, GameStore, StepError, used};
use crate::exec::{Context, Exec, ExecError, Routine, Work};
pub use crate::marks::routine::UNTIL_RETURN;
use gx_prog::op::d02_ir_program_filters::Op;
use gx_prog::op::{Mode, Opcode};

/// The return of [`UNTIL_RETURN`] (CR 610.3, 610.3c): `GET r1, ctx.event_a,
/// #OWNER; PUT_ONTO_BATTLEFIELD ctx.event_a, r1, #0; RET`, the named object
/// onto the battlefield under its owner's control.
pub const UNTIL_RETURN_OPS: [Op; 3] = [
    Op {
        opcode: Opcode::Get as u8,
        modes: (Mode::Reg as u8) | ((Mode::Ctx as u8) << 2) | ((Mode::Imm as u8) << 4),
        a: 1,
        b: Slot::EventA as u16,
        c: gx_prog::filter::prop::OWNER as u16,
    },
    Op {
        opcode: Opcode::PutOntoBattlefield as u8,
        modes: (Mode::Ctx as u8) | ((Mode::Reg as u8) << 2) | ((Mode::Imm as u8) << 4),
        a: Slot::EventA as u16,
        b: 1,
        c: 0,
    },
    Op {
        opcode: Opcode::Ret as u8,
        modes: 0,
        a: 0,
        b: 0,
        c: 0,
    },
];

/// The lowest event batch with a pending "until" return of a live seat.
fn lowest<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Option<u16> {
    let live = u32::from(cx.live_mask());
    let r = cx.g.regions();
    used(r.pending_free, r.pending.len())
        .filter_map(|i| r.pending.get(i))
        .filter(|p| p.flags & pflag::ONE_SHOT != 0 && live & (1 << (p.controller & 15)) != 0)
        .map(|p| p.batch)
        .min()
}

/// Does every "until" return of the lowest such batch at once (CR 610.3d).
/// `Ok(false)` when none is pending; `Ok(true)` once they are done, or wait
/// in a `Replace` frame (an entry choice of the returning objects, D4).
pub(super) fn returns<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
) -> Result<bool, StepError> {
    let Some(batch) = lowest(cx) else {
        return Ok(false);
    };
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
                    what: gx_state::journal::Capacity::Record,
                    need: 1,
                    free: 0,
                }),
                _ => StepError::Exec(0),
            });
        }
    }
    commit_guard::<J, L, G>(cx.g, cx.log, m)
        .map_err(|e| StepError::from(gx_state::event::EmitError::Mark(e)))?;
    Ok(true)
}

/// Runs every `ONE_SHOT` row of `batch` into one held batch, drops each row
/// in batch `drop`, then emits the held batch.
fn run_all<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    batch: u16,
    drop: u16,
) -> Result<(), ExecError> {
    let live = u32::from(cx.live_mask());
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
        let p = {
            let r = cx.g.regions();
            let is_used = r
                .pending_free
                .get(i / 32)
                .is_some_and(|w| w & (1 << (i % 32)) == 0);
            match r.pending.get(i) {
                Some(&p) if is_used && p.batch == batch && p.flags & pflag::ONE_SHOT != 0 => p,
                _ => continue,
            }
        };
        if live & (1 << (p.controller & 15)) == 0 {
            continue;
        }
        let routine = p.ability & !gx_view::trig_index::ABILITY_RECORD;
        // A real card's exile names the engine's own return routine (CR
        // 610.3); a program row serves every other.
        let ops = if routine == UNTIL_RETURN {
            Some((&UNTIL_RETURN_OPS[..], &[][..]))
        } else {
            prog.trigger_by_routine(routine)
                .map(|t| (t.effect.ops, t.effect.consts))
        };
        if let Some((ops, consts)) = ops {
            let mut ctx = Context::seats(p.controller, active);
            if let Some(s) = ctx.slots.get_mut(Slot::Source as usize) {
                *s = p.source;
            }
            // CR 610.3: the object the record names rides in `ctx.event_a`.
            if let Some(s) = ctx.slots.get_mut(Slot::EventA as usize) {
                *s = p.subject;
            }
            let rt = Routine { ops, consts };
            let parts = (&mut *cx.g, &mut *cx.d, &mut *cx.log, &mut *env.chance);
            ex.run_held::<J, L, G, C>(parts, &rt, ctx, super::super::resolve::BUDGET)?;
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
