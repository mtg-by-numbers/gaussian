//! `gx-ir::enter`: the typed IR: how a permanent enters the battlefield (CR 614.1c, 614.12).
//!
//! A placeholder: the enter family replaces [`Entry`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// What a permanent's own replacement effects change as it enters (CR 614.1c).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entry {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
