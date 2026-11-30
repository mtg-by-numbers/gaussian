//! `gx-ir::pay`: the typed IR: payments made as an instruction resolves (CR 118.1, 608.2c).
//!
//! A placeholder: the `pay` family replaces [`Pay`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// One payment instruction.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Pay {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
