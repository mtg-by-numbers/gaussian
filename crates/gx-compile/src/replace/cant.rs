//! `gx-compile::replace::cant`: which definitions say that an event a cost may hold can't happen (CR 614.17,
//! 614.17b).

use super::{ENTER, ReplDef, class, kind};

impl ReplDef {
    /// Whether it says that an object can't move out of the zone it is in
    /// ("can't be sacrificed", CR 614.17), and not only that it can't enter; or
    /// that counters can't be put or removed. A cost may hold any of these events.
    pub fn cant_move(&self) -> bool {
        let moves = self.kind == kind::ZONE_MOVE && self.zq != ENTER;
        let counters = matches!(self.kind, kind::ADD_COUNTERS | kind::REMOVE_COUNTERS);
        self.class == class::CANT && (moves || counters)
    }
}
