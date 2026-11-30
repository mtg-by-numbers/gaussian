//! `gx-core::control::admit` which units of mana may pay a cost (CR 106.12, 601.2g, 601.2h).
//!
//! A stub: both functions give 0, the `admit` argument every `mana::plan`,
//! `mana::pays` and `mana::pay` call took before this file existed (all
//! units admitted). The w11-mana brief fills it: a unit with a restriction
//! on how it may be spent is admitted only for the payment that satisfies
//! it, read from `Program::has_restricted_mana`.
//!
//! Cost: none; both are inlined constants.
//!
//! Design: [05-cast-resolve.md](../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::{Ctx, FrameRef, GameStore};

/// The `admit` argument for the payment the `Cast` or `Activate` frame `f`
/// makes or tests: 0 yet.
#[inline]
pub(super) fn admit<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    f: FrameRef,
) -> u64 {
    let _ = (cx, f);
    0
}

/// The `admit` argument for a listing's affordability test of `seat` for
/// the permanent or card in `slot`: `ab` is the ability tested, `None` for
/// a cast. 0 yet.
#[inline]
pub(super) fn listing<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: Option<&Ability<'_>>,
) -> u64 {
    let _ = (cx, seat, slot, ab);
    0
}
