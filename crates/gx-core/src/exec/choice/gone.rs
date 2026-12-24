//! `gx-core::exec::choice::gone`: "you may tap it" once it has left (CR 608.2d, 701.26a, 400.7).
//!
//! A player can't choose what is impossible, and only a permanent can be tapped or untapped. So a `CHOOSE_MAY` whose
//! yes begins with the `TAP` or `UNTAP` of an object that is no longer the permanent it was is not asked, and its
//! register reads no.
//!
//! Cost: one op decoded for each "you may", and one slot read for each that begins with a tap.

use gx_prog::op::{Arg, Instr, Opcode};
use gx_state::event::EmitStore;
use gx_state::zone;

use super::super::obj_ops::live_existing;
use super::super::{Exec, Routine};

impl Exec<'_> {
    /// Whether a yes to the `CHOOSE_MAY reg, seat` at `pc` could only tap or untap one object, and that object is not on
    /// the battlefield. The guarded ops are the one `TAP` or `UNTAP`, and what reads whether it happened: the tests and
    /// the `REFLEX` of "when you do" (`gx-compile::routine::reflexive`). Any other op is something a yes does, so the
    /// question stands.
    pub(super) fn skip_tap_of_gone<G: EmitStore + ?Sized>(
        &self,
        g: &mut G,
        routine: &Routine<'_>,
        reg: Arg,
        pc: u16,
    ) -> bool {
        // Engine point (CR 608.2d): wrong, the player is asked about a permanent that has left.
        if gx_state::mutant::on("may-tap-of-gone-asked") {
            return false;
        }
        let op = |at: u16| {
            let w = *routine.ops.get(usize::from(at))?;
            Instr::decode(w).ok()
        };
        let body = pc.saturating_add(1);
        let Some([r, Arg::Imm(end), _]) = op(body)
            .filter(|i| i.op == Opcode::JumpIfNot)
            .map(|i| i.args)
        else {
            return false;
        };
        if r != reg {
            return false;
        }
        let mut tap = None;
        for at in body.saturating_add(1)..end {
            let Some(ins) = op(at) else { return false };
            match ins.op {
                Opcode::Tap | Opcode::Untap if tap.is_none() => tap = Some((at, ins)),
                Opcode::Test => {}
                Opcode::Mul | Opcode::JumpIf | Opcode::Jump | Opcode::Reflex if tap.is_some() => {}
                _ => return false,
            }
        }
        let Some((at, ins)) = tap else { return false };
        let Ok(object) = self.val(routine, ins.args[0], at, ins.op) else {
            return false;
        };
        let bf = zone::battlefield(g.regions().n);
        !object
            .and_then(|v| live_existing(g, v))
            .and_then(|si| g.regions().slots.get(si))
            .is_some_and(|s| s.zone == bf)
    }
}
