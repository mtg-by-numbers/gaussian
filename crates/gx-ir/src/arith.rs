//! `gx-ir::arith`: the typed IR: arithmetic over numbers (CR 107.1).
//!
//! A placeholder: the arith family replaces [`Expr`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// A number computed from other numbers (CR 107.1).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Expr {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
