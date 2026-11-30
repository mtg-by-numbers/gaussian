//! `gx-ir::enter`: the typed IR: how a permanent enters the battlefield (CR 614.1c, 614.1d, 614.12).
//!
//! An [`Entry`] is a permanent's own entry modifiers: it enters tapped, or
//! with counters, by its own ability (CR 614.1d, 614.1c). It is a self-replacement
//! that reads the permanent as it would exist (614.12); "tapped" and "with N
//! counters" commute with every other replacement, so no CR 616.1 order
//! arises among them.
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::effect::Counter;
use crate::flow::Cond;
use crate::value::Value;

/// What a permanent's own replacement effects change as it enters (CR 614.1c).
#[derive(Clone, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Entry {
    /// It enters tapped (CR 614.1d).
    pub tapped: bool,
    /// It enters tapped when this condition holds, tested as the permanent
    /// would enter, before it is on the battlefield ("enters tapped unless
    /// you control ..." is `Not` of the condition; CR 614.1c, 614.12).
    pub tapped_if: Option<Cond>,
    /// It enters with these counters (CR 122.6): a kind and an amount, a
    /// constant or the X its spell was cast with (CR 107.3m).
    pub counters: Vec<(Counter, Value)>,
}
