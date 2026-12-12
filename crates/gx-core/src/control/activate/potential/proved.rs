//! `gx-core::control::activate::potential::proved`: the one typed amount a
//! mana ability is guaranteed to add on this board (CR 605.3a, 601.2g).

use gx_prog::spell::Ability;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;

use super::branch::branched_const;
use super::{Ctx, GameStore, SingleAdd, chosen_ty, single_add};

/// The one `(mana key, amount)` `ab`, an ability of the permanent in `slot`
/// controlled by `seat`, is guaranteed to add: an unbranched constant word, or
/// a branched ability's proved arm when that arm adds one constant amount of
/// one typed mana. This is the reading the mana potential takes of a source's
/// alternatives, so a caller planning a payment agrees with the engine on what
/// the source can pay. `None` when the ability proves no such single yield.
/// Read-only: nothing in the engine calls it.
#[cold]
#[inline(never)]
pub fn proved_yield<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> Option<(u16, u8)> {
    let src = (chosen_ty(cx, slot), crate::mana::slot_is_snow(&*cx.d, slot));
    match single_add(ab, src) {
        SingleAdd::Const(k, amt) => Some((k, amt)),
        SingleAdd::Branched => branched_const(cx, ab, seat, src),
        SingleAdd::Other => None,
    }
}

/// Activation budget for a mana-costed mana ability `ab` of `slot` for `seat`
/// (0 if not ready, 1 if tap/self-sac/once, else counter cap or `REPEAT`).
#[cold]
#[inline(never)]
pub fn coupled_ready<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    seat: u8,
    slot: u16,
    ab: &Ability<'_>,
) -> u8 {
    super::coupled::ready_cap(cx, seat, slot, ab)
}
