//! The cast stage of `hbot` (HB3).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! land here in HB3, which ports gorge's `chooseCast` (`bots/botpolicy/cast.go`,
//! rules C1 to C8) to this crate's seat view and printed-facts table.
//!
//! HB2 leaves the stage unimplemented: it answers `None`, so the frame falls
//! back to `heuristic-v0` for every cast decision (gorge's priority order puts
//! the land drop first, then this stage, then the ability stage, then pass).

use gx_encode::{Pending, SeatView};

use super::board::Board;

/// The listed cast HB3's rules pick, or `None` until HB3 fills this stage.
pub(super) fn choose(_v: &SeatView<'_>, _p: &Pending<'_>, _b: &Board) -> Option<usize> {
    None
}
