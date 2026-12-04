//! The blocker stage of `hbot` (HB6).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! land here in HB6, which ports gorge's blocker ranking
//! (`bots/botpolicy/blocks.go`, rules BR1 to BR5) to this crate's creature
//! census ([`super::board::Creature`]) and seat view.
//!
//! HB2 leaves the stage unimplemented: it answers `None`, so the frame falls
//! back to `heuristic-v0` for every declaration.

use gx_encode::{Pending, SeatView};

use super::board::Board;

/// The listed blocker HB6's rules pick, or `None` until HB6 fills this stage.
pub(super) fn choose(_v: &SeatView<'_>, _p: &Pending<'_>, _b: &Board) -> Option<usize> {
    None
}
