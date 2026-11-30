//! `gx-ir::cda`: the typed IR: characteristic-defining abilities (CR 604.3, 613.3).
//!
//! A placeholder: the `cda` family replaces [`Cda`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// One characteristic-defining ability.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Cda {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
