//! `gx-ir::library`: the typed IR: searching, shuffling, scrying and putting onto the battlefield (CR 701.23, 701.22).
//!
//! A placeholder: the library family replaces [`Library`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// One library instruction (CR 701.23, 701.22).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Library {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
