//! `gx-ir::mana`: the typed IR: mana productions beyond a fixed amount, and restrictions on spending it (CR 106.1, 106.12).
//!
//! A placeholder: the `mana` family replaces [`ManaMore`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// One mana production beyond the fixed ones.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ManaMore {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
