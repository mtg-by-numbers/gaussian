//! `gx-core::control::activate::costs::requires`: "activate only if you
//! control ..." (`leg::REQUIRES_CONTROL`, CR 602.1b, 602.5): an activation
//! instruction, never paid, that keeps the ability from being begun while
//! its activator controls fewer than `n` phased-in permanents passing the
//! leg's filter.
//!
//! The count walks the battlefield's segment as a sacrifice leg's
//! candidates do ([`super::each`]): a permanent the activator controls
//! (layer 2), phased in (CR 702.26b), that passes the filter. The source
//! counts when it passes, unless the filter says "another" (the `SOURCE`
//! atom reads `FilterCx::source`). Only an ability that carries the leg
//! reaches this module.

use gx_prog::spell::Leg;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::super::super::{Ctx, GameStore};

/// Whether `seat`, activating the ability of the permanent in `slot`,
/// controls at least `l.n` (at least one when `n` is 0) permanents that
/// pass `l.filter`, stopping the walk at the count.
pub(super) fn holds<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> bool {
    let need = l.n.max(1);
    let mut have = 0u16;
    super::each(cx, l, (seat, slot, false, None, None), |_| {
        have += 1;
        have < need
    });
    have >= need
}

/// How many permanents `seat`, activating the ability of the permanent in
/// `slot`, controls that pass `l.filter` (CR 601.2f): the same walk as
/// [`holds`], without stopping at a count. The total is locked before any
/// cost is paid (CR 601.2f), so no slot is gone or tapped yet.
#[inline(never)]
pub(super) fn count<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    l: &Leg,
) -> u16 {
    let mut have = 0u16;
    super::each(cx, l, (seat, slot, false, None, None), |_| {
        have = have.saturating_add(1);
        true
    });
    have
}
