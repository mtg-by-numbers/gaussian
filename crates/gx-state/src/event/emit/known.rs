//! `Reveal` (CR 701.20) and `LookAt`: `a` the object, `b` the seat mask that
//! now knows it. Both only OR the mask into the slot's `known` byte (01 slot
//! `known`); the byte is journalled while a mark is open (D6). Hiding again
//! is the zone fold's job (a move resets `known`, CR 400.7).

use super::*;

impl<B: MarkOps> Regions<'_, B> {
    /// `Reveal` or `LookAt` (CR 701.20, 701.30).
    pub(super) fn fold_known(
        &mut self,
        kind: K,
        ev: &Event,
    ) -> Result<(ObjRef, Touched), EmitError> {
        let si = self.live(ev.a)?;
        let all = (1u32 << self.n) - 1;
        if ev.b == 0 || ev.b & !all != 0 {
            return Err(EmitError::BadOperand(kind));
        }
        self.save_slot(si, slot_at::KNOWN, 1, ev.batch)?;
        if let Some(s) = self.slots.get_mut(si) {
            s.known |= ev.b as u8;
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
