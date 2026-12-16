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
        self.turned(e, self.cond_holds_plain(e))
    }

    /// [`Self::cond_holds_over_plain`], turned round when the gate is negated.
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn cond_holds_over(
        &self,
        e: &CeEntry,
        over: &[super::trial::Copy],
    ) -> bool {
        self.turned(e, self.cond_holds_over_plain(e, over))
    }

    /// `holds`, the answer of the gate entry `e` names, turned round when the
    /// gate is negated ([`crate::ce::part::static_cond::NOT`], CR 611.3a,
    /// 508.1c, 509.1b). A gate whose source slot is gone holds neither way.
    #[cold]
    #[inline(never)]
    pub(in crate::chars) fn turned(&self, e: &CeEntry, holds: bool) -> bool {
        use crate::ce::part::static_cond;
        if !matches!(
            e.reserve as u8,
            static_cond::CONTROLS_AT_LEAST
                | static_cond::LIFE_AT_LEAST
                | static_cond::LIFE_OVER_START
                | static_cond::DURING_YOUR_TURN
                | static_cond::YARD_AT_LEAST
                | static_cond::YARD_TYPES_AT_LEAST
                | static_cond::YARD_SUBTYPE_AT_LEAST
                | static_cond::HAND_AT_LEAST
                | static_cond::TURN_HISTORY
                | static_cond::SOURCE_MATCHES
        ) {
            return holds;
        }
        let Some(slot) = self.f.slots.get(e.src as u16 as usize) else {
            return holds;
        };
        let (card, face) = crate::ce::statics::entry_face(self.f, self.prog, slot, e);
        let idx = (e.reserve >> 8) as u8;
        if !crate::ce::cond::negated(self.prog, card, face, idx) {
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
