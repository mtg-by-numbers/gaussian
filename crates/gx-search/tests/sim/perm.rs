//! The two edits the fairness test needs: `P(R)`, the root with every identity
//! the searching seat cannot see permuted among its owner's hidden slots (and
//! the generator overwritten), and `P_known(R)`, the negative control, which
//! permutes identities the seat does know — its own hand against its own
//! library.
//!
//! `perturb` is `tests/fair/world.rs`'s (SR3B): the identity units of each
//! owner's hidden slots swapped among them, never the order array, the header
//! generator overwritten and every hidden-owner link's value rewritten.

use gx_search::determinise::Dv;
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;
use gx_view::seat_view;

use super::roots::{Dv as Derived, N, St};

/// The identity unit of a slot: what a redeal deals and nothing else.
pub fn unit(s: &Slot) -> (u16, u8, u32, u8, u16) {
    (s.card, s.face, s.base, s.cmdr, s.origin)
}

fn set_unit(s: &mut Slot, u: (u16, u8, u32, u8, u16)) {
    (s.card, s.face, s.base, s.cmdr, s.origin) = u;
}

fn hidden(s: &Slot, seat: u8) -> bool {
    seat_view::hidden(s, seat, N)
}

/// `P(R)` for `seat` and permutation seed `k`.
pub fn perturb(root: &St, seat: u8, k: u64) -> Box<St> {
    let mut p = Box::new(*root);
    let mut rng = Xoshiro256::from_seed(0x9e37_79b9 ^ k);
    for t in 0..N {
        let at: Vec<usize> = (0..p.slots.len())
            .filter(|&i| usize::from(p.slots[i].owner()) == t && hidden(&p.slots[i], seat))
            .collect();
        let units: Vec<_> = at.iter().map(|&i| p.slots[i]).collect();
        let mut pick: Vec<usize> = (0..at.len()).collect();
        for i in (1..pick.len()).rev() {
            let j = rng.below(i as u32 + 1) as usize;
            pick.swap(i, j);
        }
        for (&i, &from) in at.iter().zip(&pick) {
            set_unit(&mut p.slots[i], unit(&units[from]));
        }
    }
    p.set_rng(&Xoshiro256::from_seed(0x51ed_270b ^ k));
    for l in p.links.iter_mut() {
        let owner = usize::from(l.owner as u16);
        if l.owner != 0 && hidden(&p.slots[owner], seat) {
            l.value = l.value.wrapping_add(7 + k as u16);
        }
    }
    p
}

/// `P_known(R)`: the searching `seat`'s own hand cards and its own library
/// cards, their identity units swapped pairwise — a change the seat can see,
/// which the search must therefore see too.
pub fn perturb_known(root: &St, seat: u8) -> Box<St> {
    let mut p = Box::new(*root);
    let hand: Vec<usize> = p
        .zone_slots(zone::hand(usize::from(seat)))
        .iter()
        .map(|&s| usize::from(s))
        .collect();
    let lib: Vec<usize> = p
        .zone_slots(zone::library(usize::from(seat)))
        .iter()
        .map(|&s| usize::from(s))
        .collect();
    for (&a, &b) in hand.iter().zip(lib.iter()) {
        let (ua, ub) = (unit(&p.slots[a]), unit(&p.slots[b]));
        set_unit(&mut p.slots[a], ub);
        set_unit(&mut p.slots[b], ua);
    }
    p
}

/// An empty `derived`: views are rebuilt from the store, so an edited root is
/// never read through the old position's cache.
pub fn fresh() -> Box<Derived> {
    Box::new(Dv::ZERO)
}
