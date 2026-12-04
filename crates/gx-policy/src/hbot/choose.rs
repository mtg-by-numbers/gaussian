//! The other choices of `hbot` (HB7): HAND, PERMANENT, LIBRARY, YES_NO,
//! ANNOUNCE, REPLACEMENT, STATE_BASED and the trigger order.
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! land here in HB7, which ports gorge's per-topic choosers
//! (`bots/botpolicy/choose.go`) to this crate's seat view and printed-facts
//! table.
//!
//! HB2 leaves the stage unimplemented: it answers `None`, so the frame falls
//! back to `heuristic-v0` for every such decision.

use gx_encode::{Pending, SeatView};

use super::board::Board;

/// The listed answer HB7's rules pick, or `None` until HB7 fills this stage.
pub(super) fn choose(_v: &SeatView<'_>, _p: &Pending<'_>, _b: &Board) -> Option<usize> {
    None
}
