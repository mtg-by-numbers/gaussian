//! `gx-ir::modal`: the typed IR: modal spells (CR 700.2a, 601.2b).
//!
//! A placeholder: the modal family replaces [`Modal`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// A modal spell's modes and what each one does (CR 700.2a).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Modal {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
