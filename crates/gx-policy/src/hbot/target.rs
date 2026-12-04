//! The target stage of `hbot` (HB7).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! land here in HB7, which ports gorge's `chooseTargets`
//! (`bots/botpolicy/target.go`) to this crate's seat view and printed-facts
//! table.
//!
//! HB2 leaves the stage unimplemented: it answers `None`, so the frame falls
//! back to `heuristic-v0` for every target choice.

use gx_encode::{Pending, SeatView};

use super::board::Board;

/// The listed target HB7's rules pick, or `None` until HB7 fills this stage.
pub(super) fn choose(_v: &SeatView<'_>, _p: &Pending<'_>, _b: &Board) -> Option<usize> {
    None
}
