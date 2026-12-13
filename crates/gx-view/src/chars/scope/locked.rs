//! `gx-view::chars::scope::locked`: the wrong engines that fix a continuous
//! effect to the objects that were there before it (CR 611.2c, 611.3b).
//!
//! Design: [06-layers.md](../../../../../docs/hld/06-layers.md); module map row
//! in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use super::{CeEntry, Cx, NO_RECORD};

impl Cx<'_, '_> {
    /// Engine points (debug builds only), both wrong: `live-effect-locked`
    /// (CR 611.2c) locks a live effect as it is made, and
    /// `static-locked-at-entry` (CR 611.3b) fixes a static ability's effect
    /// to the objects on the battlefield before its source; an object that
    /// came later is outside it.
    #[inline]
    pub(super) fn locked_out(&self, e: &CeEntry, o: usize) -> bool {
        let wrong = if e.record != NO_RECORD {
            gx_state::mutant::on("live-effect-locked")
        } else {
            gx_state::mutant::on("static-locked-at-entry")
        };
        wrong && self.f.slots.get(o).is_some_and(|x| x.timestamp > e.ts)
    }
}
