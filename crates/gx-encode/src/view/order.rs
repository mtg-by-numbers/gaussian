//! A `TriggerOrder` option's source ([`SeatView::order_source`]).
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("What a
//! choice names"). A trigger on the stack is public: every seat sees which
//! permanent it fired for (CR 603.2), so the source is a listed object like
//! any other, named by its position and never by its slot (12 "Redact").

use gx_state::store::{ObjRef, resolve};

use super::{Named, SeatView};

impl SeatView<'_> {
    /// A `TriggerOrder` option's trigger source, as a listed position (CR
    /// 603.2, 603.3b): the object the pending row `row` fired for, found
    /// through the row's `source` ref. [`Named::None`] for a row that is not
    /// live, [`Named::Unlisted`] for a source that is no longer an object (a
    /// delayed trigger whose source has ceased to exist). A source that left
    /// the battlefield is still listed in the zone it went to, so a dies
    /// trigger names its card.
    pub(super) fn order_source(&self, row: usize) -> Named {
        let used = self
            .b
            .pending_free
            .get(row / 32)
            .is_some_and(|w| w & (1 << (row % 32)) == 0);
        if !used {
            return Named::None;
        }
        let Some(p) = self.b.pending.get(row) else {
            return Named::None;
        };
        match resolve(self.b.slots, ObjRef::from_u32(p.source)) {
            Some(slot) => self.named_slot(slot),
            None => Named::Unlisted,
        }
    }
}
