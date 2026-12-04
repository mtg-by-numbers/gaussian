//! The combat frame of `hbot` (HB5).
//!
//! Design: `docs/hld/00-overview.md` (module map row `gx-policy`); the rules
//! land here in HB5 as the attacker and blocker reads shared by
//! [`super::attack`] and [`super::block`] (safe attackers, lethal pressure,
//! the unblocked-damage sum), over the creature-only census
//! [`super::board::Board`].
//!
//! HB2 leaves the declarations unimplemented: they answer `None`, so the
//! frame falls back to `heuristic-v0` for every declaration. This module is
//! the one dispatch the declarations share; the attacker rules themselves are
//! [`super::attack`]'s.

use gx_encode::{Pending, SeatView};

use super::board::Board;

/// The listed attacker HB5's rules pick, or `None` until HB5 fills this frame.
pub(super) fn choose(v: &SeatView<'_>, p: &Pending<'_>, b: &Board) -> Option<usize> {
    super::attack::choose(v, p, b)
}
