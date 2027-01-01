//! `gx-ir::again`: the typed IR: an ability that makes another ability
//! trigger an additional time (CR 603.2d).
//!
//! Design: [02-ir-program-filters.md](../../../docs/hld/02-ir-program-filters.md); module map row in [00-overview](../../../docs/hld/00-overview.md#module-map).

use crate::ability::TriggerEvent;
use crate::filter::Filter;
use crate::statics::StaticCond;

/// "A triggered ability of [sources] triggers an additional time", for the
/// events `causes` names when it names any (CR 603.2d).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct TriggersAgain {
    /// The events the extra trigger needs one of, no two of them one occurrence; none: any trigger of the
    /// sources.
    pub causes: Vec<TriggerEvent>,
    /// What the triggering ability's source must be, its controller included.
    pub sources: Filter,
    /// The ability does not trigger at all for that event (CR 603.2, 101.2) instead of once more.
    pub never: bool,
    /// "As long as ...": the extra trigger happens only while the
    /// condition holds for the permanent that makes it (CR 603.2d, 611.3a);
    /// `None`: always.
    pub condition: Option<StaticCond>,
    /// Granted to the permanent this permanent is attached to (CR 603.2d, 613.1f).
    pub granted: bool,
}
