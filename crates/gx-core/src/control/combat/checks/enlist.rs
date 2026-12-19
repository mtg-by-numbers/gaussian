//! `gx-core::control::combat::checks::enlist`: active [`Kind::MayEnlist`] checks
//! (CR 702.154a). Design: [10-combat.md](../../../../../../docs/hld/10-combat.md).

use gx_prog::combat::Kind;

use super::{Active, matches_creature};
use crate::control::combat::Unit;

impl Active {
    /// Whether any active check offers an optional enlist attack cost.
    #[inline]
    pub(in crate::control::combat) fn has_may_enlist(&self) -> bool {
        self.rows
            .iter()
            .take(self.n)
            .any(|r| r.check.kind == Kind::MayEnlist)
    }

    /// Whether `u` carries a [`Kind::MayEnlist`] check.
    pub(in crate::control::combat) fn may_enlist(&self, u: &Unit) -> bool {
        self.rows.iter().take(self.n).any(|r| {
            r.check.kind == Kind::MayEnlist
                && matches_creature(r.check.scope, r.slot, r.attached, r.ctl, u)
        })
    }
}
