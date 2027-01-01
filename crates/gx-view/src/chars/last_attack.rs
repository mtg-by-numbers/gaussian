//! `gx-view::chars::last_attack`: whether a creature attacked in a player's last turn (CR 508.1), and
//! whether a permanent has dealt damage since it is the object it is (CR 120.2a, 400.7).
//!
//! The mark is one link row ([`LAST_ATTACKS_LINK`]) on the creature: the seats in whose last finished
//! turn it was declared as an attacker, written as a turn ends (`gx-core::control::last_attacks`).
//! It is of the object (CR 400.7) and of the player whose turn it was, so a creature that changed
//! controller answers for its new controller's last turn. [`bit`] is the mark's one reader.
//! The damage is another row ([`HAS_DEALT_LINK`]), written with the damage
//! (`gx-core::replace::has_dealt`) and kept whoever controls the permanent; [`dealt`] reads it.
//! What happened to it this turn, that it blocked (CR 509.1g), is a third ([`DONE_THIS_TURN`]): [`done`].
//!
//! Cost: nothing but to a filter that asks; then one pass over the live link rows.

use crate::repl_index::unearth::live_links;
use gx_prog::enter::{HAS_DEALT_LINK, LAST_ATTACKS_LINK, has_dealt};
use gx_prog::filter::atom::{last_turn, worn};
use gx_prog::spell::DONE_THIS_TURN;
use gx_state::store::d05_cast_resolve::LinkedAbilityRecord;

/// The [`worn`] bit of the object `obj` for a test of [`last_turn`] `of`, where seat `controller`
/// controls the object and seat `you` the ability (CR 508.1, 109.5).
pub fn bit(
    (links, free): (&[LinkedAbilityRecord], &[u32]),
    obj: u32,
    of: i16,
    (controller, you): (u8, u8),
) -> u8 {
    let seat = if of == last_turn::YOURS {
        you
    } else {
        controller
    };
    let seats = mark((links, free), obj, LAST_ATTACKS_LINK);
    // Engine point (wrong, CR 109.4): any player's last turn counts, a former controller's too.
    let hit = seats.checked_shr(seat.into()).unwrap_or(0) & 1 != 0
        || seats != 0 && gx_state::mutant::on("last-attack-of-any-player");
    if hit { worn::ATTACKED_LAST_TURN } else { 0 }
}

/// The [`worn`] bit of the permanent `obj` for a test of the [`has_dealt`] bits `of` (CR 120.2a).
pub fn dealt(cells: (&[LinkedAbilityRecord], &[u32]), obj: u32, of: u16) -> u8 {
    let has = mark(cells, obj, HAS_DEALT_LINK);
    // Engine point (wrong, CR 510.2): any damage counts as combat damage.
    let any = has & has_dealt::ANY != 0 && gx_state::mutant::on("any-damage-dealt-is-combat");
    if has & of != 0 || any {
        worn::HAS_DEALT
    } else {
        0
    }
}

/// The [`worn`] bit of the object `obj` for a test of the bits `of` of what happened to it this turn
/// ([`DONE_THIS_TURN`]; CR 509.1g).
pub fn done(cells: (&[LinkedAbilityRecord], &[u32]), obj: u32, of: u16) -> u8 {
    if mark(cells, obj, DONE_THIS_TURN) & of != 0 {
        worn::DONE_THIS_TURN
    } else {
        0
    }
}

/// The value of the row of `link` on `obj`, 0 for none.
fn mark((links, free): (&[LinkedAbilityRecord], &[u32]), obj: u32, link: u16) -> u16 {
    live_links(free, links.len())
        .filter_map(|i| links.get(i))
        .find(|r| r.link == link && r.owner == obj)
        .map_or(0, |r| r.value)
}
