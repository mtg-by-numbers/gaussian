//! The attacker stage of `hbot` (HB5).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! land here in HB5, which ports gorge's attacker ranking
//! (`bots/botpolicy/combat.go`, rules AR1 to AR9) to this crate's creature
//! census ([`super::board::Creature`]) and seat view.
//!
//! HB2 leaves the stage unimplemented: it answers `None`, so the frame falls
//! back to `heuristic-v0` for every declaration.

use gx_encode::{Pending, SeatView};

use super::board::Board;

/// The listed attacker HB5's rules pick, or `None` until HB5 fills this stage.
pub(super) fn choose(_v: &SeatView<'_>, _p: &Pending<'_>, _b: &Board) -> Option<usize> {
    None
}
