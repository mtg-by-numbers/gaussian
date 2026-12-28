//! `gx-core::exec` `ADD_COMBAT` (CR 500.8, 506.1): "after this phase, there
//! is an additional combat phase".
//!
//! `ADD_COMBAT #phase, seat`: `phase` must be the combat phase (`PHASE | 2`), alone or with the postcombat
//! main phase (`PHASE | 3`) in the high byte: "after this main phase, there is an additional combat phase
//! followed by an additional main phase". That adds a pair, whose second entry waits for the first
//! (`control::turn`), and nothing when the turn is in no main phase.
//! The op stages one `AddStep` of that phase (or pair) following the phase the turn is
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
use crate::control::turn::join_newest;

impl Exec<'_> {
    /// `ADD_COMBAT #phase, seat`.
    pub(super) fn m1p_combat_step<G: EmitStore>(
        &mut self,
        g: &mut G,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError> {
        let (op, pc) = (at.ins.op, at.pc);
        let [a, b, _] = at.ins.args;
        let (add, main) = (PHASE | phase::COMBAT, PHASE | phase::MAIN2);
        let then_main = a == Arg::Imm(u16::from_le_bytes([add, main]));
        if a != Arg::Imm(u16::from(add)) && !then_main {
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
        let now = phase_of(cursor);
        // Engine point (CR 500.8, wrong): "after this main phase" adds the phases after any phase.
        if then_main
            && !matches!(now, phase::MAIN1 | phase::MAIN2)
            && !gx_state::mutant::on("added-pair-after-any-phase")
        {
            return Ok(());
        }
        // Engine point (CR 500.8, wrong): no main phase follows the added combat.
        let main = if then_main && !gx_state::mutant::on("added-combat-without-its-main") {
            main
        } else {
            0
        };
        let c = u32::from_le_bytes([add, PHASE | now, main, 0]);
        self.stage(
            Event::new(K::AddStep, 0).with_c(c).with_b(join_newest(g)),
            pc,
        )
    }
}
