//! Timestamp order for simultaneous stamps (CR 613.7m, D15; 06 "Timestamps").
//!
//! `emit` hands out stamps from the header's counter (613.7: zone entry in
//! the `ZoneMove` fold, a `CeAdd` at creation). When several objects get
//! stamps at once, `act` emits their events in the order this module gives:
//! APNAP order of their controllers, then, within one player, the order that
//! player chose. The choice is a decision (D15), asked only when
//! [`needs_choice`] says two of one player's objects could order differently;
//! otherwise it is slot order. Nothing allocates.

/// The APNAP rank of `seat` with `active` the active seat at `n` seats
/// (CR 101.4): 0 for the active player, then turn order.
pub const fn apnap_rank(active: usize, n: usize, seat: usize) -> usize {
    if n == 0 {
        return 0;
    }
    (seat + n - active % n) % n
}

/// One object waiting for a simultaneous stamp.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Pending {
    /// Its controller.
    pub seat: u8,
    /// Its slot.
    pub slot: u16,
    /// Its place in its controller's chosen order (0 when no choice was asked).
    pub chosen: u16,
}

fn rank(p: &Pending, active: usize, n: usize) -> (usize, u16, u16) {
    (apnap_rank(active, n, p.seat as usize), p.chosen, p.slot)
}

/// Sorts `items` into stamp order (613.7m): APNAP, then each player's
/// chosen order, then slot order.
pub fn stamp_order(active: usize, n: usize, items: &mut [Pending]) {
    for i in 1..items.len() {
        let mut j = i;
        while j > 0 {
            let (Some(a), Some(b)) = (items.get(j - 1), items.get(j)) else {
                break;
            };
            if rank(a, active, n) <= rank(b, active, n) {
                break;
            }
            items.swap(j - 1, j);
            j -= 1;
        }
    }
}

/// Whether one player must choose an order (D15): two of `seat`'s pending
/// objects both have parts in one layer (a bit per layer code in
/// `layers_of[i]`, from `ce` entries the objects are sources of), where the
/// order can change a result.
pub fn needs_choice(items: &[Pending], layers_of: &[u16], seat: u8) -> bool {
    let mut seen = 0u16;
    for (p, &l) in items.iter().zip(layers_of) {
        if p.seat != seat {
            continue;
        }
        if seen & l != 0 {
            return true;
        }
        seen |= l;
    }
    false
}
