//! The band fold (CR 508.1e, 702.22c, 702.22e; design 10-combat.md): a
//! `BandJoin` writes the `band` of one attacker row.

use super::combat::role;
use super::*;

impl<B: MarkOps> Regions<'_, B> {
    /// The attacker `a` joins band `b` (1 to 15), which its row holds until
    /// the row goes (CR 702.22e, 702.22f).
    pub(super) fn fold_band(&mut self, ev: &Event) -> Result<(ObjRef, Touched), EmitError> {
        let k = K::BandJoin;
        let si = self.live(ev.a)?;
        let row = self.row_of(si).ok_or(EmitError::BadOperand(k))?;
        let flags = self.combatants.get(row).map_or(0, |c| c.flags);
        if flags & role::MASK != role::ATTACKER || !(1..=15).contains(&ev.b) {
            return Err(EmitError::BadOperand(k));
        }
        self.save_combatant(row, ev.batch)?;
        if let Some(c) = self.combatants.get_mut(row) {
            c.bits_band = c.bits_band & 0xF0 | ev.b as u8;
        }
        Ok((ObjRef::NONE, Touched::default()))
    }
}
