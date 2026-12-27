//! `gx-view::chars::scope::yard_subtype`: the graveyard gate over one subtype
//! (CR 611.3a, 404.1, 205.3), moved out of [`super`].
//!
//! Design: [06-layers.md](../../../../../../docs/hld/06-layers.md) ("Static conditions").

use crate::chars::Walk;

impl Walk<'_, '_> {
    /// Whether the `YARD_SUBTYPE_AT_LEAST` condition holds for its
    /// controller `ctl`: at least `n` cards of the subtype in `ctl`'s own
    /// graveyard (CR 611.3a, 404.1, 205.3), a card of any type counted.
    #[cold]
    #[inline(never)]
    pub(in crate::chars::scope) fn yard_subtype_holds(
        &self,
        (subtype, n): (u16, u8),
        ctl: u8,
    ) -> bool {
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
