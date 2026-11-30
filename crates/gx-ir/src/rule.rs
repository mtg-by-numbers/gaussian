//! `gx-ir::rule`: the typed IR: rule-changing static effects, such as what may attack or block (CR 613.11, 508.1).
//!
//! A placeholder: the `rule` family replaces [`Rule`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// One rule-changing effect.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Rule {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
