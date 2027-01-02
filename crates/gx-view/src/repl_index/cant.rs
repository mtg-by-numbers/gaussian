//! `gx-view::repl_index::cant`: which definitions say that an event a cost may hold can't happen (CR 614.17,
//! 614.17b).

use super::{EventKind, ReplDef, ZoneClass, class};

impl ReplDef {
    /// Whether it says that an object can't move out of the zone it is in
    /// ("can't be sacrificed", CR 614.17), and not only that it can't enter; or
    /// that counters can't be put or removed. A cost may hold any of these events.
    pub const fn cant_move(&self) -> bool {
        let moves =
            self.kind as u8 == EventKind::ZoneMove as u8 && self.zq != 1 << ZoneClass::Enter as u16;
        let counters = matches!(
            self.kind,
            EventKind::AddCounters | EventKind::RemoveCounters
        );
        self.class == class::CANT && (moves || counters)
    }

    /// Whether it says that an object can't enter the battlefield (CR 614.17d).
    pub const fn cant_enter(&self) -> bool {
        self.class == class::CANT
            && self.kind as u8 == EventKind::ZoneMove as u8
            && self.zq & 1 << ZoneClass::Enter as u16 != 0
    }
}
