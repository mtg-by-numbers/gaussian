//! `gx-core::exec` `COPY_VALUE` (CR 707.2, 608.2h, 707.2b): the copiable
//! values of an object, as a `CopyVal` in the two registers a layer-1a part
//! reads (`gx_view::ce::part::copy_val`, 11 "Copy value"). The value is the
//! object's as the effect begins: a later change to the original does not
//! reach the copy through it (CR 613.2a).
//!
//! This file is declared by `route.rs` with `#[path]`, so `super` is `route`.

use gx_prog::op::Arg;
use gx_view::ce::part::copy_val;
use gx_view::derive::Buffer;

use super::super::{Exec, ExecError, derive_err, live};
use super::At;

impl Exec<'_> {
    /// `COPY_VALUE a, b, c` (CR 707.2): registers `a` and `a + 1` get the
    /// copiable values of object `b`, and the high half of `a + 1` the
    /// copy-exception template `c` (0: none), which the effect that reads them
    /// puts on them (CR 707.9), from `chars` while it is live and from
    /// its held last-known information once it has left (CR 608.2h, 707.2).
    /// Neither: `a` is dead, and the effect adds nothing (CR 608.2b).
    pub(super) fn copy_value_step<G, D>(
        &mut self,
        g: &mut G,
        d: &mut D,
        at: &At<'_, '_>,
    ) -> Result<(), ExecError>
    where
        G: gx_state::event::EmitStore + gx_view::derive::Source,
        D: Buffer,
    {
        let (op, pc) = (at.ins.op, at.pc);
        let b = at.ins.args[1];
        let a = at.ins.args[0];
        let Some(src) = self.val(at.routine, b, pc, op)? else {
            self.kill(a);
            return Ok(());
        };
        let v = if let Some(si) = live(g, src) {
            self.work
                .derive
                .pull(&*g, d, gx_view::derive::ViewId::Chars)
                .map_err(derive_err(pc))?;
            gx_view::chars::get(&d.view(), si)
                .map(|e| e.copy)
                .ok_or(ExecError::Operand { pc, op })?
        } else if let Some(e) = crate::act::held_lki(g, self.group, src) {
            e.copy
        } else {
            self.kill(a);
            return Ok(());
        };
        // CR 709.5b: what is copied of a Room is both halves and no door open.
        let v = super::super::faces::door::copy(self.work.derive.prog, v);
        let [lo, hi, _] = copy_val::to_regs(v);
        self.set(a, u32::from(lo as u16));
        if let Arg::Reg(r) = a
            && let Some(next) = r.checked_add(1)
        {
            let except = u32::from(Self::imm(at.ins.args[2])) << 16;
            self.set(Arg::Reg(next), u32::from(hi as u16) | except);
        }
        Ok(())
    }
}
