//! The `GET` of `prop::MONARCH` (CR 726.2, 726.3), split out of `each.rs` to
//! keep it under its line cap.

use super::{Exec, seats};
use gx_state::event::EmitStore;

impl Exec<'_> {
    /// `GET` of `MONARCH` (CR 726.2, 726.3): 1 when seat `v` holds designation
    /// `id`, the monarch's or another (CR 727.2), 0 when it does not or nobody
    /// does; no value for a non-seat.
    pub(super) fn monarch_of<G: EmitStore + ?Sized>(g: &mut G, v: u32, id: u8) -> Option<u32> {
        let s = usize::try_from(v).ok().filter(|&s| s < seats(g))?;
        let bit = crate::trigger::cond::designation_bit(id);
        let rows = g.regions().seats;
        // Engine points: any-seat, never and none-as-crown reads (CR 726.3).
        let held = if gx_state::mutant::on("monarch-read-any-seat") {
            rows.iter().any(|x| x.designations & bit != 0)
        } else {
            rows.get(s).is_some_and(|x| x.designations & bit != 0)
        };
        let none = gx_state::mutant::on("monarch-read-true-with-none")
            && !rows.iter().any(|x| x.designations & bit != 0);
        Some(u32::from(
            (held || none) && !gx_state::mutant::on("monarch-read-zero"),
        ))
    }
}
