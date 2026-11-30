//! `gx-ir::players`: the typed IR: instructions done for each player in turn (CR 608.2c, 101.4).
//!
//! A placeholder: the `players` family replaces [`ForEach`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// An instruction done for each player.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ForEach {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
