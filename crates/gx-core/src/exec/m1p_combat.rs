//! `gx-core::exec` `ADD_COMBAT` (CR 500.8, 506.1): "after this phase, there
//! is an additional combat phase".
//!
//! `ADD_COMBAT #phase, seat`: `phase` must be the combat phase (`PHASE | 2`).
//! The op stages one `AddStep` of that phase following the phase the turn is
//! in now (`PHASE | phase_of(cursor)`), so the plan walk runs it directly
//! after this phase, newest first (`control::turn`, CR 500.8). When `seat` is
//! not the active seat nothing is added (CR 500.10a, as `ADD_STEP`).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.
//!
//! Cost: none until the op runs; then one staged row.

use gx_prog::op::Arg;
use gx_state::event::{EmitStore, Event, EventKind as K};

use super::super::{Exec, ExecError};
use super::At;
use crate::control::step::{PHASE, id, phase, phase_of};

impl Exec<'_> {
    /// `ADD_COMBAT #phase, seat`.
    pub(super) fn m1p_combat_step<G: EmitStore>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, _] = at.ins.args;
        let add = PHASE | phase::COMBAT;
        if a != Arg::Imm(u16::from(add)) {
            return Err(ExecError::Operand { pc, op });
        }
        let Some(s) = self.val(at.routine, b, pc, op)? else {
            return Ok(());
        };
        let s = Self::seat(g, s, pc, op)?;
        let (active, cursor) = {
            let r = g.regions();
            (r.turn_plan.active, r.turn_plan.cursor)
        };
        if active != s || cursor > id::CLEANUP {
            return Ok(());
        }
        let after = PHASE | phase_of(cursor);
        self.stage(
            Event::new(K::AddStep, 0).with_c(u32::from(add) | u32::from(after) << 8),
            pc,
        )
    }
}
