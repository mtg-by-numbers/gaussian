//! `gx-ir::scoped`: the typed IR: an ability that works from another zone than the battlefield, such as cycling (CR 702.29).
//!
//! A placeholder: the `scoped` family replaces [`Scoped`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// A scoped ability.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Scoped {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
