//! `gx-ir::casting`: the typed IR: alternative and additional ways to cast a spell (CR 601.2b, 118.9).
//!
//! A placeholder: the `casting` family replaces [`Casting`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// One way to cast.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Casting {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
