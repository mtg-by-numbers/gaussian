//! An effect with no end that takes every ability from the objects a put
//! just made drops the triggers those objects' arrival pended (CR 603.6a,
//! 613.1f, 614.12, 611.3c): the removal applies as the permanent enters, so
//! the permanent never had the "when this enters" ability to trigger.
//!
//! The lowered put and the effect on what arrived are two instructions
//! (`gx-front`'s `arrive_changes`), so the put's batch pends the object's own
//! triggers before the effect is made. A trigger of another source, or one
//! that triggered on something other than the object itself, stays.
//!
//! Cost: nothing unless the record has a layer-6 `RemoveAll` part over a
//! locked set; then one walk of the pending rows.

use gx_state::event::emit::{pflag, trig_put};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::ObjRef;
use gx_view::ce::part::{Op, layer};

use super::{Exec, ExecError, free};

impl Exec<'_> {
    /// Stages a drop of each pending trigger the locked set `set` (a set
    /// register plus one) made on arrival, when the record's parts from
    /// `part` of routine `rid` take every ability in layer 6.
    pub(super) fn drop_arrival_triggers<G: EmitStore + ?Sized>(
        &mut self,
        g: &mut G,
        (rid, part, set): (u16, u8, usize),
        pc: u16,
    ) -> Result<(), ExecError> {
        let prog = self.work.derive.prog;
        let removes = (part..part.saturating_add(gx_view::ce::RECORD_PARTS))
            .map_while(|i| prog.part(rid, i))
            .any(|p| p.op == Op::RemoveAll && p.layer == layer::L6);
        if set == 0 || !removes || gx_state::mutant::on("arrival-no-abilities-keeps-enter-triggers")
        {
            return Ok(());
        }
        let mut words = [0u16; 2 * super::LOCKED_WORDS_MAX];
        let n = g.regions().slots.len() / 16;
        let t = words.get_mut(..n).ok_or(ExecError::Staging(pc))?;
        self.set_words(g, set - 1, t, pc)?;
        let r = g.regions();
        let mut rows = [0u32; 64];
        let mut k = 0;
        for (row, p) in r.pending.iter().enumerate() {
            let me = ObjRef::from_u32(p.source);
            let in_set = words
                .get(usize::from(me.slot) / 16)
                .is_some_and(|w| w & (1 << (me.slot % 16)) != 0);
            if free(r.pending_free, row)
                || !in_set
                || p.subject != p.source
                || p.flags & pflag::DELAYED != 0
            {
                continue;
            }
            *rows.get_mut(k).ok_or(ExecError::Staging(pc))? = row as u32;
            k += 1;
        }
        for &row in rows.iter().take(k) {
            let ev = Event::new(K::TriggerPut, 0)
                .with_c(row)
                .with_cause(trig_put::DROP);
            self.stage(ev, pc)?;
        }
        Ok(())
    }
}
