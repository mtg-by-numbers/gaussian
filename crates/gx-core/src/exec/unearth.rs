//! `gx-core::exec` `UNEARTH` (CR 702.84a, 603.7, 614.1a): marks a returned
//! battlefield permanent as unearthed and schedules its end-step exile trigger.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md)
//! ("Op catalogue") and [702-a-zone-permissions.md](../../../docs/rules/702-a-zone-permissions.md).
//!
//! For the live battlefield object `obj` the operand names:
//! 1. Emits `Designate` of the `UNEARTHED` fact on `obj` (the facts word,
//!    D-ARCH1), so `replace::unearth` redirects any non-exile departure from the
//!    battlefield to exile (CR 702.84a, 614.1a).
//! 2. Emits `DelayedAdd` for a once-only `StepBegin` end-step trigger
//!    (`inherent::UNEARTH_EXILE`) controlled by `ctx.controller` that exiles
//!    `obj` if it is still on the battlefield (CR 702.84a, 603.7).
//!
//! A dead or non-battlefield operand does nothing.
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`
//! and `super::super` is `exec`.
//!
//! Cost: runs only when `UNEARTH` executes; zero cost otherwise.

use gx_prog::op::Ctx;
use gx_state::event::emit::NO_LKI;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE, emit, next_batch};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal};
use gx_state::store::d08_triggers::Delayed;
use gx_state::zone;
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError, live};
use super::At;
use crate::trigger::{self, TrigError, inherent};

/// The exec error of a refused trigger-record write at `pc`.
fn refused(pc: u16, row: u16, e: TrigError) -> ExecError {
    match e {
        TrigError::Emit(err) => ExecError::Emit { pc, row, err },
        _ => ExecError::Staging(pc),
    }
}

impl Exec<'_> {
    /// `UNEARTH obj` (CR 702.84a, 603.7, 614.1a).
    pub(super) fn unearth_step<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, _, _] = ins.args;
        self.need_flush(pc)?;
        let Some(obj) = self.val(at.routine, a, pc, op)? else {
            return Ok(());
        };
        let on_bf = live(g, obj).is_some_and(|si| {
            let r = g.regions();
            r.slots
                .get(si)
                .is_some_and(|s| s.zone == zone::battlefield(r.n))
        });
        if !on_bf {
            return Ok(());
        }
        let controller = self
            .ctx
            .slots
            .get(Ctx::Controller as usize)
            .copied()
            .unwrap_or(0) as u8;
        let batch = next_batch(g).map_err(|err| ExecError::Emit { pc, row: 0, err })?;
        let mark = Event::new(K::Designate, batch)
            .with_a(obj)
            .with_seat(SEAT_NONE)
            .with_c(u32::from(facts::id::UNEARTHED));
        emit::<J, L, G>(g, d, log, &mark, &[]).map_err(|err| ExecError::Emit {
            pc,
            row: 0,
            err,
        })?;
        let rec = Delayed {
            source: obj,
            named: obj,
            routine: inherent::UNEARTH_EXILE,
            subject_filter: 0,
            named_lki: NO_LKI,
            expires: u16::MAX,
            kind: K::StepBegin as u8,
            qualifier: crate::control::step::id::END + 1,
            controller,
            flags: 1,
            player: 0,
            reserve: 0,
            number: 0,
        };
        trigger::delay::<J, L, G>(g, d, log, &rec, batch).map_err(|e| refused(pc, 1, e))
    }
}
