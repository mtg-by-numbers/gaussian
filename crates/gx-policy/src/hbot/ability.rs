//! The ability stage of `hbot` (HB4).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! land here in HB4, which ports gorge's `chooseAbility` (`bots/botpolicy/ability.go`,
//! rules A1 to A7) to this crate's seat view and printed-facts table.
//!
//! HB2 leaves the stage unimplemented: it answers `None`, so the frame falls
//! back to `heuristic-v0` for every activation decision.

use gx_encode::{Pending, SeatView};

use super::board::Board;

/// The listed activation HB4's rules pick, or `None` until HB4 fills this
/// stage.
pub(super) fn choose(_v: &SeatView<'_>, _p: &Pending<'_>, _b: &Board) -> Option<usize> {
    None
}
