//! `gx-core::exec` `ONCE_TAKEN dst, idx` and `ONCE_MARK idx` (CR 603.2h, 400.7):
//! the record of "you may do it, but only once each turn" on a triggered
//! ability. The limit is on the action, not on the trigger.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md) (op catalogue).
//!
//! `ONCE_TAKEN` sets `dst` to 1 when the ability at index `idx` of its
//! source's face took the action this turn (`marks::once_taken`), else 0: the
//! routine tests it as the ability resolves, before the player is asked.
//! `ONCE_MARK` writes the mark once the action is taken: one `LinkSet` of
//! `ONCE_TAKEN + idx` valued with the tag of the source, owned by the ability
//! on the stack (`stack_obj`, live while its op runs: a `LinkSet` needs a live
//! owner and the source may be gone, CR 113.7a), keyed by owner, id and value
//! (`LINK_BY_VALUE`) so a row never overwrites another ability's. The turn
//! sweep frees it (`marks::link::ONCE_TAKEN`). Cost: nothing for a program
//! without the op; one pass over the used link rows for one with it.
//!
//! Declared by `route.rs` with `#[path]`.

use gx_prog::op::Ctx;
use gx_prog::op::Opcode;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::Source;

use super::super::{Exec, ExecError, live};
use super::At;
use crate::marks::link::{ONCE_TAKEN_N, ONCE_TAKEN_SEATS, once_taken_id};

impl Exec<'_> {
    /// `ONCE_TAKEN` and `ONCE_MARK` (module doc).
    pub(super) fn once_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        match at.ins.op {
            Opcode::OnceTaken => self.once_taken_step(g, at),
            _ => self.once_mark_step(g, at),
        }
    }

    fn once_source(&self) -> u32 {
        self.ctx
            .slots
            .get(Ctx::Source as usize)
            .copied()
            .unwrap_or(0)
    }

    fn once_controller(&self) -> u8 {
        self.ctx
            .slots
            .get(Ctx::Controller as usize)
            .copied()
            .unwrap_or(0) as u8
    }

    /// `ONCE_TAKEN dst, #idx`.
    fn once_taken_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let [dst, i, _] = ins.args;
        let idx = Self::imm(i);
        if idx >= u16::from(ONCE_TAKEN_N) {
            return Err(ExecError::Operand { pc, op: ins.op });
        }
        let (source, seat) = (self.once_source(), self.once_controller());
        // Wrong on purpose under a mutant: the test as the ability resolves
        // never sees the mark, so two abilities both ask.
        let taken = !gx_state::mutant::on("do-once-not-tested-on-resolution")
            && crate::marks::once_taken(g, source, idx as u8, seat);
        self.set(dst, u32::from(taken));
        // Wrong on purpose under a mutant: asking uses the action up, taken or not.
        if !taken && gx_state::mutant::on("do-once-counts-the-trigger") {
            self.once_write(g, idx, pc)?;
        }
        Ok(())
    }

    /// `ONCE_MARK #idx`.
    fn once_mark_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let idx = Self::imm(ins.args[0]);
        if idx >= u16::from(ONCE_TAKEN_N) {
            return Err(ExecError::Operand { pc, op: ins.op });
        }
        self.once_write(g, idx, pc)
    }

    fn once_write<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        idx: u16,
        pc: u16,
    ) -> Result<(), ExecError> {
        let (source, seat) = (self.once_source(), self.once_controller());
        if seat >= ONCE_TAKEN_SEATS {
            return Ok(());
        }
        // CR 113.7a: the resolving ability owns the row, not its source.
        let owner = if self.stack_obj != 0 {
            self.stack_obj
        } else {
            source
        };
        // CR 400.7: an owner that is not live cannot have a row.
        if live(g, owner).is_none() {
            return Ok(());
        }
        let id = once_taken_id(idx as u8, seat);
        let value = crate::trigger::link::tag(source);
        let ev = Event::new(K::LinkSet, 1)
            .with_a(owner)
            .with_b(u32::from(id) | (u32::from(value) << 16))
            .with_cause(gx_state::event::emit::LINK_BY_VALUE);
        self.stage(ev, pc)
    }
}
