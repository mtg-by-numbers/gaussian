//! `Reveal` (CR 701.20) and `LookAt`: `a` the object, `b` the seat mask that
//! now knows it. Both only OR the mask into the slot's `known` byte (01 slot
//! `known`); `Conceal` takes the mask `b` out of it: those seats may no longer
//! look at the object (CR 406.3). The byte is journalled while a mark is open
//! (D6). A move resets it (CR 400.7). `Reveal` and `LookAt` also give the
//! sight to the controller of each seat in the mask (CR 724.4,
//! `zone::widen_known`); `Conceal` takes out exactly the mask named.

use super::*;

/// The kinds this fold takes.
pub(super) const KINDS: u128 = K::Reveal.mask() | K::LookAt.mask() | K::Conceal.mask();

impl<B: MarkOps> Regions<'_, B> {
    /// `Reveal`, `LookAt` (CR 701.20, 701.30) or `Conceal` (CR 406.3).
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
            if matches!(kind, K::Conceal) {
                s.known &= !(ev.b as u8);
            } else if matches!(kind, K::Reveal) && crate::mutant::on("reveal-twice-hides") {
                // Engine point (CR 701.20c): wrong, revealing a revealed card
                // hides it again.
                s.known ^= ev.b as u8;
            } else {
                s.known |= crate::zone::widen_known(ev.b as u8, self.seat_facts);
            }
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
