//! `gx-ir::rule`: the typed IR: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1).
//!
//! A [`Rule`] is one change a static ability or a continuous effect makes
//! to a rule of the game, applied after the layers (CR 613.11): a
//! restriction on declaring attackers or blockers (CR 508.1c, 509.1b). The
//! affected set is the change's own, as for any other [`crate::change::Change`].
//! Requirements ("attacks each combat if able", CR 508.1d, 509.1c) are not
//! built: the engine has no hook that refuses the end of a declaration.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// One rule-changing effect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Rule {
    /// The objects can't attack (CR 508.1c).
    CantAttack,
    /// The objects can't block (CR 509.1b).
    CantBlock,
    /// The objects can't be blocked (CR 509.1b).
    CantBeBlocked,
}

impl Rule {
    /// A small number that orders the variants (`crate::statics::key`).
    pub const fn code(self) -> i32 {
        match self {
            Self::CantAttack => 0,
            Self::CantBlock => 1,
            Self::CantBeBlocked => 2,
        }
    }
}
