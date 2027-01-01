//! `gx-core::control::cast::origin_sig`: the zone a spell is cast from and its
//! owner, set into the signature a cost modifier's filter reads, or a count of the spells
//! cast (`act::tally::cast`) (CR 601.2a, 404.1, 108.3). Split from `costmods` (its file's size).
//!
//! Design: [05-cast-resolve.md](../../../../../docs/hld/05-cast-resolve.md).

use gx_prog::filter::sig;
use gx_state::journal::{FullLog, Journal};
use gx_state::rng::ChanceSource;
use gx_view::derive::seat_bit;

use super::super::{Ctx, GameStore};

/// `sig` with the zone code `from` set as the zone a spell is cast from
/// ([`sig::CAST_FROM`], CR 601.2a), and, given a card's `owner`, that seat as its
/// owner: a card in a hand or a graveyard is its owner's (CR 404.1, 108.3), which
/// is not the caster's when a graveyard of another player is cast from.
pub(crate) fn with_origin(sig: u128, from: u8, owner: Option<u8>) -> u128 {
    let from_bits = if gx_state::mutant::on("cast-from-of-cost-ignored") {
        0x7f
    } else {
        1u128 << from
    };
    let sig = sig | from_bits << sig::CAST_FROM;
    match owner {
        Some(o) => owned(sig, o),
        None => sig,
    }
}

/// Whether a card of `owner` cast from the zone of code `from` leaves the hand of `caster`: a card in a
/// hand is its owner's (CR 108.3, 402.1).
pub(super) fn own_hand(from: u8, owner: Option<u8>, caster: u8) -> bool {
    from == crate::exec::zone_code::HAND && !gx_state::facts::anothers_hand(owner, caster)
}

/// [`with_origin`] for what asks whether `caster` casts a spell from "their hand" (CR 101.2, 601.3): the hand
/// of another player sets no zone.
pub(super) fn with_own_origin(sig: u128, from: u8, owner: Option<u8>, caster: u8) -> u128 {
    if from == crate::exec::zone_code::HAND && !own_hand(from, owner, caster) {
        return sig;
    }
    with_origin(sig, from, None)
}

/// `sig` of a card of `owner` (CR 108.3).
pub(crate) fn owned(sig: u128, owner: u8) -> u128 {
    (sig & !(0xff << sig::OWNER)) | u128::from(seat_bit(usize::from(owner))) << sig::OWNER
}

/// `sig` of the card in `slot`, with the zone it would be cast from and its owner (CR 601.2a, 404.1).
pub(super) fn listing_origin<J: Journal, L: FullLog + ?Sized, G: GameStore, C: ChanceSource>(
    cx: &mut Ctx<'_, '_, J, L, G, C>,
    reads: bool,
    slot: u16,
    sig: u128,
) -> u128 {
    if !reads {
        return sig;
    }
    let r = cx.g.regions();
    match r.slots.get(usize::from(slot)) {
        Some(s) => match crate::target::code_of(s.zone, r.n) {
            Some(from) => with_origin(sig, from, Some(s.owner())),
            None => sig,
        },
        None => sig,
    }
}
