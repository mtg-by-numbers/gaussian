//! `gx-view::chars::scope::yard_subtype`: the graveyard gate over one subtype
//! (CR 611.3a, 404.1, 205.3), moved out of [`super`].
//!
//! Design: [06-layers.md](../../../../../../docs/hld/06-layers.md) ("Static conditions").

use crate::chars::Walk;
use gx_state::store::d06_layers::CeEntry;

impl Walk<'_, '_> {
    /// Whether the `YARD_SUBTYPE_AT_LEAST` condition of entry `e` holds for its
    /// controller `ctl`: at least `n` cards of the subtype in `ctl`'s own
    /// graveyard (CR 611.3a, 404.1, 205.3), a card of any type counted. A
    /// source slot that is gone holds nothing.
    #[cold]
    #[inline(never)]
    pub(in crate::chars::scope) fn yard_subtype_holds(&self, e: &CeEntry, ctl: u8) -> bool {
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return false;
        };
        let (card, face) = crate::ce::statics::entry_face(self.f, self.prog, slot, e);
        let (subtype, n) = crate::ce::cond::arg(self.prog, card, face, (e.reserve >> 8) as u8);
        // Engine point: counts every card of the graveyard, not those of the subtype.
        let subtype = if gx_state::mutant::on("static-yard-subtype-ignored") {
            0
        } else {
            subtype
        };
        // Engine point: every seat's graveyard counts, not only the controller's own.
        let rel = if gx_state::mutant::on("static-yard-subtype-any-owner") {
            0
        } else {
            1
        };
        self.count_yards(0, rel, ctl, subtype) >= i32::from(n)
    }
}
