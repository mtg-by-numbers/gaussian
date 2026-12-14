//! `gx-core::control::activate::costs::yard`: where each chosen cost leg draws
//! its cards from (CR 602.2b, 118.3): the battlefield for a sacrifice, tap or
//! move, the activator's hand for a discard, and the activator's graveyard for
//! [`spell_legs::EXILE_FROM_GRAVEYARD`] (CR 406.2). A card in a graveyard has
//! no controller, so only the zone says whose it is. Legs drawing from the
//! same zone meet Hall's condition together ([`super::pool_ok`]); legs of
//! different zones cannot compete for one card. A behold leg
//! ([`spell_legs::BEHOLD`], CR 701.4a) draws from two: the battlefield, where
//! the payer must control the permanent, and the payer's hand; it moves
//! nothing, so it is a pool of its own (class 3).

use gx_prog::spell::leg;
use gx_prog::spell_legs;
use gx_state::zone;

/// The zone class of leg kind `k`: 0 the battlefield, 1 the hand, 2 the graveyard.
pub(super) const fn class(k: u8) -> u8 {
    match k {
        leg::DISCARD | spell_legs::EXILE_FROM_HAND => 1,
        spell_legs::EXILE_FROM_GRAVEYARD
        | spell_legs::RETURN_FROM_GRAVEYARD
        | spell_legs::REQUIRES_YARD
        | spell_legs::COLLECT_EVIDENCE => 2,
        spell_legs::BEHOLD => 3,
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

/// Whether an object in zone `z` may pay leg kind `k` for `seat`, with `n`
/// seats in the game: the leg's own zone, or for a behold leg the
/// battlefield or `seat`'s hand (CR 701.4a).
pub(super) fn in_zone(k: u8, z: u8, seat: u8, n: usize) -> bool {
    if k != spell_legs::BEHOLD {
        return z == zone_of(k, seat, n);
    }
    z == zone::battlefield(n)
        || (z == zone::hand(usize::from(seat)) && !gx_state::mutant::on("behold-hand-unread"))
}

/// Whether leg kind `k` needs an object in zone `z` controlled by its payer:
/// a battlefield leg's permanent, a beheld permanent (CR 701.4a).
pub(super) fn controlled(k: u8, z: u8, n: usize) -> bool {
    (class(k) == 0 && k != spell_legs::COULD_PRODUCE)
        || (k == spell_legs::BEHOLD && z == zone::battlefield(n))
}

/// The card the ability's source became, for a leg whose filter names it (CR
/// 400.7, 400.7e): "exile it" from a graveyard pays with the source's own card
/// after the source left the battlefield. 0 when the filter does not read it.
pub(super) fn source_card<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    f: &gx_prog::filter::Filter,
    src: u32,
) -> u32 {
    if f.reads_source_card() && !gx_state::mutant::on("cost-source-card-unread") {
        crate::act::lki::source_card_for_target(g, src, 0)
    } else {
        0
    }
}
