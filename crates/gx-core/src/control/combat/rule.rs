//! `gx-core::control::combat::rule` the rules of the game that limit combat (CR 508.1, 509.1, 613.11).
//!
//! A stub: all three are true, so no rule limits an attack or a block. The
//! w11-rule brief fills this file alone, from `Program::has_rules` and what
//! `gx_view::ce::rules::step` records after the layer walk.
//!
//! Cost: none; each is an inlined constant.
//!
//! Design: [10-combat.md](../../../../../docs/hld/10-combat.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::Unit;
use crate::control::{Ctx, GameStore};

/// Whether creature `u`, which `seat` controls, may attack (CR 508.1): true yet.
#[inline]
pub(super) fn may_attack<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
) -> bool {
    let _ = (cx, u, seat);
    true
}

/// Whether creature `u`, which `seat` controls, may block (CR 509.1): true yet.
#[inline]
pub(super) fn may_block<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    u: &Unit,
    seat: u8,
) -> bool {
    let _ = (cx, u, seat);
    true
}

/// Whether attacker `a` may be blocked by `b` (CR 509.1b): true yet.
#[inline]
pub(super) fn blockable<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    a: &Unit,
    b: &Unit,
) -> bool {
    let _ = (cx, a, b);
    true
}
