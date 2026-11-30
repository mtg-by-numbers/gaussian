//! `gx-ir::dmgtrig`: the typed IR: damage as a trigger event (CR 603.2, 120.1).
//!
//! A placeholder: the `dmgtrig` family replaces [`DamageEvent`]'s one field with its
//! design. Nothing lowers to it yet, so no card reaches it.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

/// A damage trigger event.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DamageEvent {
    /// Reserved until the family's design replaces it.
    pub reserved: u8,
}
