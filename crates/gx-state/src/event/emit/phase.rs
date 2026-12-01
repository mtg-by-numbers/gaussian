//! The phasing folds (CR 702.26, 502.1): `PhaseOut` sets and `PhaseIn`
//! clears the slot status bit [`status::PHASED_OUT`]. The object stays the
//! same object, in the same zone, with the same incarnation: phasing is not
//! a zone change (CR 702.26d), so nothing leaves and nothing enters. No new
//! kind and no store layout change; the bit is read by every walk that
//! treats a phased-out permanent as though it does not exist (702.26b).

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    /// Folds `PhaseOut` or `PhaseIn` (`kind`) on object `a`. A permanent
    /// already in the state asked for is left alone.
    pub(super) fn fold_phase(
        &mut self,
        kind: K,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        let out = kind == K::PhaseOut;
        self.save_slot(si, slot_at::STATUS, 2, ev.batch)?;
        let s = self.slots.get_mut(si).ok_or(EmitError::Stale(ev.a))?;
        if out {
            s.status |= status::PHASED_OUT;
        } else {
            s.status &= !status::PHASED_OUT;
        }
        Ok((
            ObjRef::NONE,
            Touched {
                slot: Some(si as u16),
                ..Touched::default()
            },
        ))
    }
}
