//! `gx-core::exec` `ADD_COMBAT` (CR 500.8, 506.1): "after this phase, there
//! is an additional combat phase".
//!
//! `ADD_COMBAT #phase, seat`: `phase` must be the combat phase (`PHASE | 2`), alone or with the postcombat
//! main phase (`PHASE | 3`) in the high byte: "after this main phase, there is an additional combat phase
//! followed by an additional main phase". That adds a pair, whose second entry waits for the first
//! (`control::turn`), and nothing when the turn is in no main phase.
//! `phase` may also be the beginning phase (`PHASE | 0`) or the upkeep step (`1`: after a phase the plan
//! makes the beginning phase it stands in, 500.10). With bit 6 ([`AFTER_STEP`]) it follows the step the
//! turn is in, not the phase (500.9).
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

/// Operand bit: the part follows the step the turn is in. Ids use bits 0 to 3 and 7.
const AFTER_STEP: u16 = 0x40;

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
        const BEGINNING: u8 = PHASE | phase::BEGINNING;
        let (add, after_step) = match a {
            _ if then_main => (add, false),
            Arg::Imm(w) => match (w & !AFTER_STEP).to_le_bytes() {
                [x, 0] if matches!(x, id::UPKEEP | id::END | BEGINNING) || x == add => {
                    (x, w & AFTER_STEP != 0)
                }
                _ => return Err(ExecError::Operand { pc, op }),
            },
            _ => return Err(ExecError::Operand { pc, op }),
        };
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
        // Engine point (CR 500.9, wrong): "after this step" is read as after its phase.
        let after = if after_step && !gx_state::mutant::on("added-part-after-the-phase") {
            cursor
        } else {
            PHASE | now
        };
        let c = u32::from_le_bytes([add, after, main, 0]);
        self.stage(
            Event::new(K::AddStep, 0).with_c(c).with_b(join_newest(g)),
            pc,
        )
    }
}
