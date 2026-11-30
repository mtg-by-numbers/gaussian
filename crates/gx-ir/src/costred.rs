//! `gx-ir::costred`: the typed IR: spell cost increases and reductions (CR 601.2f, 118.7).
//!
//! A placeholder: the costred family replaces [`CostMod`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// A static ability's change to the cost of spells (CR 601.2f).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct CostMod {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
