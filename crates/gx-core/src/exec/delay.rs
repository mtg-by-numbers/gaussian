//! `gx-core::exec` DELAY, REFLEX (CR 603.7, 603.12): the delayed lane's family.
//!
//! - `DELAY routine, filter, key` writes one delayed record (`DelayedAdd`,
//!   CR 603.7) for the resolving ability's source and controller (603.7d,
//!   603.7e). `routine` is the effect routine the trigger runs when it
//!   fires; `filter` the observe step's subject filter (`trig_index::filter`
//!   bits); `key` packs the event kind in bits 0 to 6, "once" in bit 7 (a
//!   delayed trigger fires once, CR 603.7b) and the qualifier in bits 8 to 15
//!   (a step's number plus one). A record with no turn limit lasts until it fires.
//! - `REFLEX routine` pends routine `routine` of the resolving ability's
//!   source for its controller at once (CR 603.12), in a batch of its own.
//!
//! `DELAY` takes the link row `LINK` wrote for the routine and clears it in the
//! `DelayedAdd`'s batch (CR 610.3): `Delayed.named` is then the only record of
//! the exiled or phased-out object.
//!
//! Both write straight through `gx-core::trigger`, so they need no open batch.
//!
//! Cost: one record emit per op; none when absent.

use gx_prog::op::Ctx;
use gx_state::event::emit::NO_LKI;
use gx_state::event::{EmitStore, next_batch};
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_state::store::d08_triggers::Delayed;
use gx_state::store::{self, ObjRef};
use gx_state::zone::{self, status};
use gx_view::derive::{Buffer, Source};

use super::super::{Exec, ExecError};
use super::At;
use crate::trigger::{self, TrigError, link};

/// Mask of the `routine` operand: below `trig_index::ABILITY_RECORD` (from the
/// engine mark registry).
use crate::marks::routine::ROUTINE;

/// The exec error of a refused trigger-record write at `pc`.
fn refused(pc: u16, e: TrigError) -> ExecError {
    match e {
        TrigError::Emit(err) => ExecError::Emit { pc, row: 0, err },
        _ => ExecError::Staging(pc),
    }
}

impl Exec<'_> {
    /// Runs one of DELAY, REFLEX (CR 603.7, 603.12).
    pub(super) fn delay_step<
        J: Journal,
        L: FullLog + ?Sized,
        G: EmitStore + Source,
        C: ChanceSource,
    >(
        &mut self,
        g: &mut G,
        d: &mut G::Derived,
        log: &mut L,
        chance: &mut C,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G::Derived: Buffer,
    {
        let _ = chance;
        let (ins, pc) = (at.ins, at.pc);
        let op = ins.op;
        let [a, b, c] = ins.args;
        self.need_flush(pc)?;
        let routine = Self::imm(a);
        if routine & !ROUTINE != 0 {
            return Err(ExecError::Operand { pc, op });
        }
        let slot = |x: Ctx| self.ctx.slots.get(x as usize).copied().unwrap_or(0);
        let (source, controller) = (slot(Ctx::Source), slot(Ctx::Controller) as u8);
        if op == gx_prog::op::Opcode::Reflex {
            return trigger::reflexive::<J, L, G>(g, d, log, source, routine, controller)
                .map_err(|e| refused(pc, e));
        }
        let Some(filter) = self.val(at.routine, b, pc, op)? else {
            return Ok(());
        };
        let Some(key) = self.val(at.routine, c, pc, op)? else {
            return Ok(());
        };
        let (link_row, named, phase_until) = {
            let r = g.regions();
            let found = if crate::control::step::none_used(r.links_free, r.links.len()) {
                None
            } else {
                link::find_for_delay(
                    r.links,
                    r.links_free,
                    r.delayed,
                    r.delayed_free,
                    routine,
                    link::tag(source),
                )
            };
            let named = found.map_or(0, |(_, owner)| owner);
            let phased = named != 0
                && store::resolve(r.slots, ObjRef::from_u32(named))
                    .and_then(|si| r.slots.get(usize::from(si)))
                    .is_some_and(|s| {
                        s.zone == zone::battlefield(r.n) && s.status & status::PHASED_OUT != 0
                    });
            (found.map(|(row, _)| row), named, phased)
        };
        let mut flags = ((key >> 7) & 1) as u8;
        if named != 0 {
            flags |= link::UNTIL;
        }
        if phase_until {
            flags |= link::PHASE_UNTIL;
        }
        let rec = Delayed {
            source,
            named,
            routine,
            subject_filter: u16::try_from(filter).map_err(|_| ExecError::Operand { pc, op })?,
            named_lki: NO_LKI,
            expires: u16::MAX,
            kind: (key & 0x7F) as u8,
            qualifier: ((key >> 8) & 0xFF) as u8,
            controller,
            flags,
            reserve: 0,
        };
        let batch = next_batch(g).map_err(|err| ExecError::Emit { pc, row: 0, err })?;
        trigger::delay::<J, L, G>(g, d, log, &rec, batch).map_err(|e| refused(pc, e))?;
        match link_row {
            Some(row) => trigger::link::clear::<J, L, G>(g, d, log, (row, batch)),
            None => Ok(()),
        }
        .map_err(|e| refused(pc, e))
    }
}
