//! `gx-core::control::activate::costs::yard`: where a cost part takes its objects from, as its entry
//! says (`gx_prog::part::from`; CR 602.2b, 118.3): the battlefield, where the payer must control the
//! permanent, the payer's hand, the payer's graveyard or every player's, or two of them. A card in a graveyard has no
//! controller, so only the zone says whose it is. Parts that take from the same zones meet Hall's
//! condition together ([`super::pool_ok`]).

use gx_prog::part::{Does, Part, To, flag, from};
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

/// The zones the part `p` takes from for `seat`, the battlefield first.
pub(in crate::control) fn zones(p: Part, seat: u8, n: usize) -> impl Iterator<Item = u8> {
    let s = usize::from(seat);
    let others = if any_yard(p) { 0..n } else { 0..0 };
    [
        (from::FIELD, zone::battlefield(n)),
        (from::HAND, zone::hand(s)),
        (from::YARD, zone::graveyard(s)),
        (from::WARPED, zone::exile(n)),
    ]
    .into_iter()
    .filter_map(move |(f, z)| p.draws(f).then_some(z))
    .chain(others.filter(move |&x| x != s).map(zone::graveyard))
}

/// Whether the part `p` takes cards of every player's graveyard ("a card from a graveyard", CR 406.2).
const fn any_yard(p: Part) -> bool {
    p.draws(from::YARD) && p.has(flag::ANYONE)
}

/// Whether the object `o` is where the part `p` takes from for `seat`, with `n` seats in the game: a
/// behold's hand card (CR 701.4a) or a craft material of the graveyard (CR 702.167a) as well as a
/// permanent. A token or a copy in a hand or graveyard is no card and pays nothing, though it is
/// there until the next check of state-based actions (CR 108.2, 111.7, 704.5d, 704.5e).
#[inline]
pub(in crate::control) fn takes_from(p: Part, o: &Slot, seat: u8, n: usize) -> bool {
    let (s, z) = (usize::from(seat), o.zone);
    if z == zone::battlefield(n) {
        return p.draws(from::FIELD);
    }
    let there = if z == zone::exile(n) {
        // That it is warped is asked of its mark ([`crate::control::cast::origin::exile_permit::is_warped`]).
        p.draws(from::WARPED)
    } else if z == zone::hand(s) {
        p.draws(from::HAND)
            && (p.from != from::FIELD | from::HAND || !gx_state::mutant::on("behold-hand-unread"))
    } else {
        (z == zone::graveyard(s) || any_yard(p) && (0..n).any(|x| z == zone::graveyard(x)))
            && p.draws(from::YARD)
            && (p.from != from::FIELD | from::YARD
                || p.to == To::Forage
                || !gx_state::mutant::on("craft-yard-unread"))
    };
    there && !zone::no_card(o, n)
}

/// Whether the part `p` needs an object in zone `z` controlled by its payer: a permanent (CR 109.5),
/// as a card in a hand or graveyard has no controller.
pub(super) fn controlled(p: Part, z: u8, n: usize) -> bool {
    z == zone::battlefield(n)
        && !p.has(flag::ANYONE)
        // Mutants: a sacrifice takes any seat's permanent, a blight a creature of any seat, a craft any
        // seat's permanent.
        && !(p.to == To::Sacrificed && gx_state::mutant::on("sacrifice-cost-takes-anyones"))
        && !(p.does == Does::Put && gx_state::mutant::on("blight-opponents-creatures"))
        && !(p.to == To::Exile
            && p.draws(from::YARD)
            && gx_state::mutant::on("craft-opponents-permanents"))
}

/// The card the ability's source became, for a leg whose filter names it (CR
/// 400.7, 400.7e): "exile it" from a graveyard pays with the source's own card
/// after the source left the battlefield. 0 when the filter does not read it.
pub(super) fn source_card<G: gx_state::event::EmitStore + ?Sized>(
    g: &mut G,
    f: &gx_prog::filter::Filter,
    src: u32,
) -> u32 {
    if f.reads_source_card() {
        crate::act::lki::source_card_for_target(g, src, 0)
    } else {
        0
    }
}
