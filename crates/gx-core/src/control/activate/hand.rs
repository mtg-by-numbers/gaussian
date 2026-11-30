//! `gx-core::control::activate` abilities worked from a hand (CR 702.29, 602.2).
//!
//! A stub: [`list`] appends nothing and [`may_activate`] is false, so a
//! hand's cards offer no activation. The w11-cycling brief fills this
//! file: it lists the abilities `Program::hand_abilities` names for a
//! card in the seat's hand, and admits them in [`may_activate`].
//!
//! Cost: none; `list` returns at once and `may_activate` is asked only for
//! a slot in a hand.
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md); module map row in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use crate::control::{Ctx, GameStore};
use crate::legal::Sink;

/// Appends `seat`'s activations from its hand, as `class::ACTIVATE` codes:
/// none yet.
pub(super) fn list<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    sink: &mut Sink,
) {
    let _ = (cx, seat, sink);
}

/// Whether `seat` may activate an ability of the card in `slot`, which is
/// in a hand: false yet.
pub(super) fn may_activate<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
) -> bool {
    let _ = (cx, seat, slot);
    false
}
