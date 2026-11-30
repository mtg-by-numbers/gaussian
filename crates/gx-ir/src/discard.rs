//! `gx-ir::discard`: the typed IR: discarding cards (CR 701.9).
//!
//! A placeholder: the `discard` family replaces [`Discard`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// A discard instruction or event.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Discard {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
