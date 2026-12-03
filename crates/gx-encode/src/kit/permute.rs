//! `gx-encode::kit::permute`: the hidden-information permutation a seat
//! encoder's conformance run shuffles the store with, and its undo.
//!
//! Design: [22-encoders.md](../../../../docs/hld/22-encoders.md) ("Conformance
//! kit"); [00-decisions.md](../../../../docs/hld/00-decisions.md) D20 (the
//! identity fields shuffled as one unit); module map row in
//! [00-overview](../../../../docs/hld/00-overview.md#module-map).

use std::vec::Vec;

use gx_state::event::EmitStore;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone::{self, ZoneKind};
use gx_view::seat_view;

use super::seats_in;

/// A small deterministic generator (xorshift64*): the kit's permutations
/// are the same on every run.
struct Gen(u64);

impl Gen {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// What [`permute`] changed, to put back with [`restore`].
pub struct Undo {
    slots: Vec<(usize, Slot)>,
    order: Vec<(usize, u16)>,
    /// Hidden cards whose identity moved.
    pub moved: u32,
    /// Of those, cards in a zone the viewer lists.
    pub listed_moved: u32,
}

/// The identity fields a shuffle permutes as one unit (D20): card, face,
/// copiable values, commander marker, subgame origin.
fn swap_identity(slots: &mut [Slot], a: usize, b: usize) {
    let (Some(&x), Some(&y)) = (slots.get(a), slots.get(b)) else {
        return;
    };
    for (to, from) in [(a, y), (b, x)] {
        if let Some(s) = slots.get_mut(to) {
            s.card = from.card;
            s.face = from.face;
            s.base = from.base;
            s.cmdr = from.cmdr;
            s.origin = from.origin;
        }
    }
}

/// Shuffles, in place, the order of the cards hidden from `viewer` within
/// every hand and library.
fn shuffle_order<G: EmitStore + ?Sized>(g: &mut G, viewer: u8, rng: &mut Gen, undo: &mut Undo) {
    let r = g.regions();
    let n = r.n;
    for t in 0..seats_in(r.header.seat_fields[0], n) {
        for z in [zone::library(t), zone::hand(t)] {
            let Some(h) = zone::header_of(r.index, z).and_then(|h| r.zones.get(h)) else {
                continue;
            };
            let (start, len) = (usize::from(h.start), usize::from(h.len));
            let pos: Vec<usize> = (start..start + len)
                .filter(|&i| {
                    r.order
                        .get(i)
                        .and_then(|&s| r.slots.get(usize::from(s)))
                        .is_some_and(|s| seat_view::hidden(s, viewer, n))
                })
                .collect();
            undo.order
                .extend(pos.iter().filter_map(|&i| Some((i, *r.order.get(i)?))));
            for k in (1..pos.len()).rev() {
                let j = rng.below(k + 1);
                if let (Some(&a), Some(&b)) = (pos.get(k), pos.get(j)) {
                    r.order.swap(a, b);
                }
            }
        }
    }
}

/// Permutes, in place, every card hidden from seat `viewer`: per owner, the
/// identities of all its cards the viewer does not know, in any zone
/// (another seat's hand and library, the viewer's own library, a face-down
/// object on the battlefield or in exile), are shuffled among their slots,
/// and the hidden order within each hand and library is shuffled. Known
/// cards keep their place; zone sizes, owners, controllers, status, counters
/// and every known object are unchanged.
pub fn permute<G: EmitStore + ?Sized>(g: &mut G, viewer: u8, seed: u64) -> Undo {
    let mut rng = Gen(seed | 1);
    let mut undo = Undo {
        slots: Vec::new(),
        order: Vec::new(),
        moved: 0,
        listed_moved: 0,
    };
    shuffle_order(g, viewer, &mut rng, &mut undo);
    let r = g.regions();
    let n = r.n;
    for t in 0..seats_in(r.header.seat_fields[0], n) {
        let hidden: Vec<usize> = (0..r.slots.len())
            .filter(|&i| {
                r.slots
                    .get(i)
                    .is_some_and(|s| usize::from(s.owner()) == t && seat_view::hidden(s, viewer, n))
            })
            .collect();
        let before: Vec<Slot> = hidden
            .iter()
            .filter_map(|&s| r.slots.get(s).copied())
            .collect();
        undo.slots
            .extend(hidden.iter().copied().zip(before.iter().copied()));
        for k in (1..hidden.len()).rev() {
            let j = rng.below(k + 1);
            if let (Some(&a), Some(&b)) = (hidden.get(k), hidden.get(j)) {
                swap_identity(r.slots, a, b);
            }
        }
        for (&s, b) in hidden.iter().zip(&before) {
            let Some(now) = r.slots.get(s) else { continue };
            if now.card != b.card {
                undo.moved += 1;
                let listed = !matches!(zone::kind(now.zone, n), ZoneKind::Library | ZoneKind::Hand);
                undo.listed_moved += u32::from(listed);
            }
        }
    }
    undo
}

/// Puts back what [`permute`] changed.
pub fn restore<G: EmitStore + ?Sized>(g: &mut G, u: &Undo) {
    let r = g.regions();
    for &(i, s) in &u.slots {
        if let Some(x) = r.slots.get_mut(i) {
            *x = s;
        }
    }
    for &(i, o) in &u.order {
        if let Some(x) = r.order.get_mut(i) {
            *x = o;
        }
    }
}
