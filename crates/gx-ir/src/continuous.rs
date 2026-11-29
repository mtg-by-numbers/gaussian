//! `gx-ir::continuous`: the typed IR: a continuous effect a spell or an
//! ability makes as it resolves (CR 611.2).
//!
//! Such an effect is made once, lasts until the end of the turn here (CR
//! 611.2a, 514.2) and affects a fixed set of objects: one object, or the
//! objects of a set as it stood when the effect was made (CR 611.2c). Its
//! numbers, X among them, are fixed then too (CR 611.2d). The changes are
//! the [`Change`]s a static ability makes.
//!
//! [`Change`] derives no order or hash, so [`Continuous`] orders and
//! hashes by [`crate::statics::key`], as `StaticAbility` does.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md), [06-layers.md](../../../docs/hld/06-layers.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::change::Change;
use crate::effect::Recipient;
use crate::statics::key;

/// A continuous effect made at resolution, until end of turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Continuous {
    /// What it does, in printed order.
    pub changes: Vec<Change>,
    /// Whom: a target, or the objects of a set when it is made (611.2c).
    pub on: Recipient,
}

impl PartialOrd for Continuous {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Continuous {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.on.cmp(&other.on).then_with(|| {
            self.changes
                .iter()
                .map(key)
                .cmp(other.changes.iter().map(key))
        })
    }
}

impl core::hash::Hash for Continuous {
    fn hash<H: core::hash::Hasher>(&self, h: &mut H) {
        self.on.hash(h);
        self.changes.len().hash(h);
        for c in &self.changes {
            key(c).hash(h);
        }
    }
}
