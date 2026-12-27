//! The record of an effect that makes an object a copy (CR 613.2a, 707.2): the value its registers hold, with
//! the exceptions of the effect put on it (CR 707.9).

use super::super::{Exec, ExecError};
use super::{CeRecord, EmitStore, Event, K, REGS, ce_scope, free};
use gx_state::event::emit::dur;
use gx_state::event::emit::patch::{PatchBody, copy_val};
use gx_view::ce::part::layer;

impl Exec<'_> {
    /// The copy value that `COPY_VALUE` left in registers `lo` and `hi`, as a record's `regs`; the third is the
    /// copy-exception template above it. `None` when one of the two is dead.
    pub(super) fn copy_regs(&self, (lo, hi): (i16, i16)) -> Option<[i16; 3]> {
        let reg = |r: i16| {
            let r = usize::try_from(r).ok().filter(|&r| r < usize::from(REGS))?;
            (self.regs.dead & (1 << r) == 0).then(|| self.regs.r.get(r).copied())?
        };
        let (lo, hi) = (reg(lo)?, reg(hi)?);
        Some([lo as u16 as i16, hi as u16 as i16, (hi >> 16) as u16 as i16])
    }

    /// Puts the exceptions of a copy on the record `rec` about to be made; any other record stays as it is.
    #[inline(always)]
    pub(super) fn copy_record<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        rec: &mut CeRecord,
        pc: u16,
    ) -> Result<(), ExecError> {
        if rec.layer == layer::L1A {
            rec.regs = self.copy_except(g, rec, pc)?;
        }
        Ok(())
    }

    /// The registers of the copy `rec` about to be made: its own, and for a copy with exceptions the value with
    /// a patch of the template on top of the copied object's own exceptions (CR 707.9b).
    #[cold]
    #[inline(never)]
    fn copy_except<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        rec: &CeRecord,
        pc: u16,
    ) -> Result<[i16; 3], ExecError> {
        let [lo, hi, template] = rec.regs;
        let v = copy_val::from_regs([lo, hi, 0]);
        // Engine point (CR 707.9): wrong, the object is a plain copy.
        let template = if gx_state::mutant::on("become-copy-exceptions-dropped") {
            0
        } else {
            template as u16
        };
        let regs = if template == 0 {
            [lo, hi, 0]
        } else {
            let body = PatchBody {
                parent: copy_val::patch(v),
                template,
                size: None,
            };
            let id = self.stage_patch(g, &body, pc)?;
            copy_val::to_regs(v & 0x00FF_FFFF | u32::from(id) << 24)
        };
        Ok(regs)
    }

    /// Ends the older copies under `rec` if it is a copy; every other effect passes with one test.
    #[inline]
    pub(super) fn end_older_copies<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        rec: &CeRecord,
        pc: u16,
    ) -> Result<(), ExecError> {
        if rec.layer != layer::L1A {
            return Ok(());
        }
        self.end_copies_under(g, rec, pc)
    }

    /// A copy `rec` with exceptions and no end, on one object, ends the older copies on it: each is wholly under
    /// it for as long as it lasts (CR 613.7, 707.2). After the new record is staged, which may hold the same patch.
    #[cold]
    #[inline(never)]
    fn end_copies_under<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        rec: &CeRecord,
        pc: u16,
    ) -> Result<(), ExecError> {
        if rec.regs[2] == 0 || rec.dur_kind != dur::INDEFINITE || rec.scope == ce_scope::NONE {
            return Ok(());
        }
        let prog = self.work.derive.prog;
        for k in 0..g.regions().ce.len() {
            let r = g.regions();
            // A record with a second part does more than copy.
            let old = r.ce.get(k).is_some_and(|o| {
                let more = || prog.part(o.routine, o.part.wrapping_add(1)).is_some();
                o.layer == layer::L1A && o.scope == rec.scope && !more()
            });
            let ending = |e: &Event| e.event_kind() == Some(K::CeEnd) && e.c() as usize == k;
            let staged = self.work.staged.iter().take(self.staged);
            if old && !free(r.ce_free, k) && !staged.into_iter().any(ending) {
                self.stage(Event::new(K::CeEnd, 0).with_c(k as u32), pc)?;
            }
        }
        Ok(())
    }
}
