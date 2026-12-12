//! `gx-core::exec` `GRANT_RULE kind, n` (CR 611.2a, 305.2): gives the
//! resolving ability's controller a player rule until the turn ends.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md) ("Player rules").
//!
//! One `LinkSet` with `a` the ability's source and `b = TURN_RULE |
//! turn_rule::pack(seat, kind, n) << 16`, where `seat` is the controller
//! (`ctx.controller`). The readers (`control::land::limit`) add the rows of a
//! seat to the rules of the permanents it controls: the rule is the seat's, so
//! it stays when the source leaves. `LinkSet` wants a live owner as the row is
//! written: a source already gone (a cost sacrificed it) writes no row, and
//! the rule is not given. The row is keyed by owner, id and value
//! (`LINK_BY_VALUE`), so one source gives several rules in one resolution, and
//! two sources give two rows that add up (CR 305.2). One source that gives the
//! same rule twice in a turn keeps one row (not yet counted twice).
//!
//! Declared by `route.rs` with `#[path]`. Cost: one staged event per op.

use gx_prog::op::Ctx;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_view::derive::Source;

use super::super::{Exec, ExecError, live};
use super::At;
use crate::marks::link::TURN_RULE;
use crate::marks::turn_rule::pack;

impl Exec<'_> {
    /// `GRANT_RULE kind, n` (CR 611.2a, 305.2).
    pub(super) fn grant_rule_step<G: EmitStore + Source>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (ins, pc) = (at.ins, at.pc);
        let [k, n, _] = ins.args;
        let (kind, n) = (Self::imm(k), Self::imm(n));
        if kind > 15 || n > 255 {
            return Err(ExecError::Operand { pc, op: ins.op });
        }
        let slot = |c: Ctx| self.ctx.slots.get(c as usize).copied().unwrap_or(0);
        let (source, seat) = (slot(Ctx::Source), slot(Ctx::Controller) as u8);
        // CR 400.7: a source that has left is not an owner a row can have.
        if live(g, source).is_none() {
            return Ok(());
        }
        let value = pack(seat, kind as u8, n as u8);
        let ev = Event::new(K::LinkSet, 1)
            .with_a(source)
            .with_b(u32::from(TURN_RULE) | (u32::from(value) << 16));
        self.stage(ev, pc)
    }
}
