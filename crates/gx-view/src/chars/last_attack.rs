//! `gx-view::chars::last_attack`: whether a creature attacked in a player's last turn (CR 508.1).
//!
//! The mark is one link row ([`LAST_ATTACKS_LINK`]) on the creature: the seats in whose last finished
//! turn it was declared as an attacker, written as a turn ends (`gx-core::control::last_attacks`).
//! It is of the object (CR 400.7) and of the player whose turn it was, so a creature that changed
//! controller answers for its new controller's last turn. [`bit`] is the mark's one reader.
//!
//! Cost: nothing but to a filter that asks; then one pass over the live link rows.

use crate::repl_index::unearth::live_links;
use gx_prog::enter::LAST_ATTACKS_LINK;
use gx_prog::filter::atom::{last_turn, worn};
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
    let seats = live_links(free, links.len())
        .filter_map(|i| links.get(i))
        .find(|r| r.link == LAST_ATTACKS_LINK && r.owner == obj)
        .map_or(0, |r| r.value);
    // Engine point (wrong, CR 109.4): any player's last turn counts, a former controller's too.
    let hit = seats.checked_shr(seat.into()).unwrap_or(0) & 1 != 0
        || seats != 0 && gx_state::mutant::on("last-attack-of-any-player");
    if hit { worn::ATTACKED_LAST_TURN } else { 0 }
}
