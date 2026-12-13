//! `gx-core::exec::entry_mutant`: the wrong engine of an effect that says the
//! permanent "becomes" something or "gains" an ability (CR 611.2e, last
//! sentence): it applies once the permanent is on the battlefield, not as it
//! enters. The point `becomes-in-entry-batch` opens a batch at a
//! `PUT_ONTO_BATTLEFIELD` that an `ADD_EFFECT` follows, so the effect is
//! made with the entry. Compiled in a debug build only (`gx_state::mutant`).
//!
//! Cost: none in a release build (`cfg!` is false); a debug build compares
//! one opcode.

use gx_prog::op::{Instr, Opcode};

use super::{Exec, Routine};

impl Exec<'_> {
    /// Opens a batch when the wrong engine is on and the op `op` at `pc` is a
    /// put onto the battlefield whose next op is an `ADD_EFFECT`; whether it did.
    #[inline(always)]
    pub(super) fn becomes_opens(&mut self, routine: &Routine<'_>, op: Opcode, pc: u16) -> bool {
        if !cfg!(debug_assertions)
            || op != Opcode::PutOntoBattlefield
            || self.open
            || !gx_state::mutant::on("becomes-in-entry-batch")
        {
            return false;
        }
        let next = routine
            .ops
            .get(usize::from(pc) + 1)
            .and_then(|o| Instr::decode(*o).ok());
        if next.is_some_and(|i| i.op == Opcode::AddEffect) {
            self.open = true;
            self.create_floor = 0;
            return true;
        }
        false
    }
}
