//! `gx-core::control::activate::costs::identity_life`: the life a cost part
//! pays for the number of colours in the activator's commanders' colour
//! identity (`leg::LIFE_IDENTITY`, CR 903.4, 119.4).
//!
//! The seat's `identity` byte is the union of its commanders' identities,
//! written once at setup by `Designate` (13, CR 903.4). It is 0 both for a
//! colourless commander (which has one, so pays 0) and for a seat with no
//! commander at all, whose quantity is undefined (CR 903.4f). Those two
//! cases are told apart by the commander marker, which stays on the card in
//! every zone (13 "Commander marker", D20).
//!
//! Cost: only an ability that carries the leg reaches this module.

use gx_prog::spell_legs;
use gx_state::event::emit::commander;

use super::super::super::GameStore;

/// The life `seat`'s `LIFE_IDENTITY` cost part pays: the number of colours
/// in its commanders' identity (CR 903.4, 119.4), or `None` when it has no
/// commander and the quantity is undefined (CR 903.4f).
pub(in super::super) fn of<G: GameStore>(g: &mut G, seat: u8, kind: u8) -> Option<u32> {
    let r = g.regions();
    // CR 119.4, 107.1a: half the seat's life rounded up; none when it is 0 or less.
    if kind == spell_legs::LIFE_HALF {
        let life = r.seats.get(usize::from(seat)).map_or(0, |s| s.life);
        let half = u32::try_from(life.max(0)).map_or(0, |l| l.div_ceil(2));
        // Engine point (CR 119.4): the half rounds down.
        return Some(if gx_state::mutant::on("half-life-rounds-down") {
            half - u32::from(life % 2 != 0 && life > 0)
        } else {
            half
        });
    }
    let identity = r
        .seats
        .get(usize::from(seat))
        .map_or(0, commander::identity);
    if identity != 0 {
        return Some(identity.count_ones());
    }
    // A colourless commander's identity is 0, the same byte a seat with no
    // commander reads: a commander marker on a card the seat owns says it
    // has one, so the cost pays 0 rather than being unpayable.
    // Only slots below the allocation high-water mark can hold a marker; the
    // rest are zero, so the scan stops there instead of covering the table.
    let hi = usize::from(r.header.slot_high);
    r.slots
        .iter()
        .take(hi)
        .any(|sl| {
            usize::from(sl.owner()) == usize::from(seat) && commander::index_of(sl.cmdr).is_some()
        })
        .then_some(0)
}
