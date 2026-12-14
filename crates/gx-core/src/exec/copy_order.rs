//! `ORDER_COPIES n` (CR 707.10d): the `n` copies the routine just made, on top of
//! the stack, go there in the order their controller chooses. The op asks the
//! `Resolve` frame (`control::resolve::copy_order`) and goes on once it is done.

use super::{Exec, ExecError, Routine};
use gx_prog::op::Instr;

/// [`Exec::aux`] once the frame has ordered the copies: the op goes on.
pub(crate) const ORDERED: u32 = 1 << 28;

impl Exec<'_> {
    /// Runs `ORDER_COPIES`: nothing to order below two copies.
    pub(super) fn copy_order(
        &mut self,
        routine: &Routine<'_>,
        ins: &Instr,
        pc: u16,
    ) -> Result<(), ExecError> {
        self.need_flush(pc)?;
        if self.aux == ORDERED {
            self.aux = 0;
            return Ok(());
        }
        let Some(n) = self.val(routine, ins.args[0], pc, ins.op)? else {
            return Ok(());
        };
        // Scoped wrong engine (CR 707.10d): the copies keep the order they were made in.
        if n < 2 || gx_state::mutant::on("copy-order-set-order") {
            return Ok(());
        }
        self.aux = ORDERED;
        Err(ExecError::Order { pc, n })
    }
}
