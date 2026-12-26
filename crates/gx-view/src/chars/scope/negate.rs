//! `gx-view::chars::scope::negate`: the negation flag of a walk-time static
//! gate (CR 611.3a, 508.1c, 509.1b), moved out of [`super`].
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md) ("Static conditions").

use super::Walk;
use gx_state::store::d06_layers::CeEntry;

impl Walk<'_, '_> {
    /// [`Self::cond_holds_plain`], turned round when the gate is negated.
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn cond_holds(&self, e: &CeEntry) -> bool {
        self.turned(e, self.cond_holds_plain(e, None))
    }

    /// [`Self::cond_holds_plain`] over trial entries `over`, turned round when
    /// the gate is negated.
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn cond_holds_over(
        &self,
        e: &CeEntry,
        over: &[super::trial::Copy],
    ) -> bool {
        self.turned(e, self.cond_holds_plain(e, Some(over)))
    }

    /// `holds`, the answer of the gate entry `e` names, turned round when the
    /// gate is negated ([`crate::ce::part::static_cond::NOT`], CR 611.3a,
    /// 508.1c, 509.1b). A gate whose source slot is gone holds neither way.
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn turned(&self, e: &CeEntry, holds: bool) -> bool {
        if !crate::ce::part::static_cond::negatable(e.reserve as u8) {
            return holds;
        }
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return holds;
        };
        if !crate::ce::cond::entry_negated(self.f, self.prog, slot, e) {
            return holds;
        }
        // Engine point: the negation is dropped, the gate reads as it was.
        if gx_state::mutant::on("static-not-ignored") {
            holds
        } else {
            !holds
        }
    }
}
