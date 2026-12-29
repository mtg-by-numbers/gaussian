//! `gx-core::control::combat::checks::exert`: active [`Kind::MayExert`] checks
//! (CR 701.43d, 508.1g). Design: [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_prog::combat::Kind;

use super::{Active, matches_creature};
use crate::control::combat::Unit;

impl Active {
    /// Whether any active check offers an optional exert attack cost.
    #[inline]
    pub(in crate::control::combat) fn has_may_exert(&self) -> bool {
        self.rows
            .iter()
            .take(self.n)
            .any(|r| r.check.kind == Kind::MayExert)
    }

    /// Linked trigger index + 1 (`0` for none) if `u` carries `Kind::MayExert`, and the card and face
    /// that say it.
    pub(in crate::control::combat) fn may_exert(&self, u: &Unit) -> Option<(u8, (u16, u8))> {
        self.rows.iter().take(self.n).find_map(|r| {
            (r.check.kind == Kind::MayExert
                && matches_creature(r.check.scope, r.slot, r.attached, r.ctl, u))
            .then_some((r.check.pips[0], (r.card, r.face)))
        })
    }
}
