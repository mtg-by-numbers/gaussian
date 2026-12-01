//! The commander-return candidates (CR 704.6d, 903.9a).

use super::{Facts, Slot, put_bit, seat_bit, status, zone};

/// CR 704.6d, 903.9a: slot `s` is a commander (its physical `cmdr` marker,
/// not a token or a copy) in a graveyard or exile whose owner's
/// pending-return bit for it is set, and its owner is still in the game
/// (09 "704.6d is edge-triggered").
pub fn commander_returns(f: &Facts<'_>, s: &Slot) -> bool {
    use gx_state::event::emit::commander as cmdr;
    let Some(k) = cmdr::index_of(s.cmdr) else {
        return false;
    };
    let owner = s.owner() as usize;
    s.status & (status::TOKEN | status::COPY) == 0
        && cmdr::returns_from(s.zone, f.n)
        && owner < 8
        && f.left & seat_bit(owner) == 0
        && f.seats
            .get(owner)
            .is_some_and(|x| cmdr::flags(x) & cmdr::return_bit(k) != 0)
}

/// The 704.6d set (CR 903.9a): only with a pending-return bit, and then
/// only the graveyards' and exile's segments, never every slot.
pub(super) fn return_set(f: &Facts<'_>, set: &mut [u8]) -> bool {
    use gx_state::event::emit::commander as cmdr;
    let any = cmdr::return_bit(0) | cmdr::return_bit(1);
    if !f.seats.iter().take(f.n).any(|x| cmdr::flags(x) & any != 0) {
        return false;
    }
    let mut found = false;
    let zones = (0..f.n)
        .map(zone::graveyard)
        .chain(core::iter::once(zone::exile(f.n)));
    for z in zones {
        for &si in zone::segment(f.order, f.zones, f.index, z) {
            if f.slots
                .get(si as usize)
                .is_some_and(|s| commander_returns(f, s))
            {
                put_bit(set, si as usize, true);
                found = true;
            }
        }
    }
    found
}
