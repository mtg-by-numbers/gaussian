//! `gx-core::control::activate::costs::yard`: where each chosen cost leg draws
//! its cards from (CR 602.2b, 118.3): the battlefield for a sacrifice, tap or
//! move, the activator's hand for a discard, and the activator's graveyard for
//! [`spell_legs::EXILE_FROM_GRAVEYARD`] (CR 406.2). A card in a graveyard has
//! no controller, so only the zone says whose it is. Legs drawing from the
//! same zone meet Hall's condition together ([`super::pool_ok`]); legs of
//! different zones cannot compete for one card.

use gx_prog::spell::leg;
use gx_prog::spell_legs;
use gx_state::zone;

/// The zone class of leg kind `k`: 0 the battlefield, 1 the hand, 2 the graveyard.
pub(super) const fn class(k: u8) -> u8 {
    match k {
        leg::DISCARD => 1,
        spell_legs::EXILE_FROM_GRAVEYARD => 2,
        _ => 0,
    }
}

/// The zone leg kind `k` draws from for `seat`, with `n` seats in the game.
pub(super) fn zone_of(k: u8, seat: u8, n: usize) -> u8 {
    match class(k) {
        1 => zone::hand(usize::from(seat)),
        2 => zone::graveyard(usize::from(seat)),
        _ => zone::battlefield(n),
    }
}
