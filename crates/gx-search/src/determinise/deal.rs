//! The deal: hidden identity units, sorted, shuffled and written back.

use super::{Redeal, St};
use gx_state::event::EmitStore;
use gx_state::rng::Xoshiro256;
use gx_view::seat_view;

/// The identity fields a shuffle permutes as one unit (D20), in sort order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default, Debug)]
pub struct Unit {
    card: u16,
    face: u8,
    base: u32,
    cmdr: u8,
    origin: u16,
}

impl Redeal {
    /// Redeals the identity units of every slot hidden from `seat`, owner by
    /// owner: the slots in canonical order (zone header, then position), the
    /// units sorted ascending, Fisher-Yates shuffled by one
    /// `Xoshiro256::from_seed(ws)` that runs through the owners in seat order,
    /// written back in canonical order. Sorting first makes the world depend
    /// on the hidden multiset, the hidden positions and `ws`, never on the
    /// root's arrangement. Nothing else changes (no incarnation, `known` or
    /// order). Returns the slots dealt and how many changed card.
    pub fn deal_identities(&mut self, g: &mut St, seat: u8, ws: u64) -> (u32, u32) {
        let r = g.regions();
        let n = r.n;
        let mut cand = 0;
        for h in r.zones.iter() {
            let (start, len) = (usize::from(h.start), usize::from(h.len));
            for &s in r.order.get(start..start + len).unwrap_or(&[]) {
                if r.slots
                    .get(usize::from(s))
                    .is_some_and(|x| seat_view::hidden(x, seat, n))
                    && let Some(c) = self.cand.get_mut(cand)
                {
                    *c = s;
                    cand += 1;
                }
            }
        }
        let mut rng = Xoshiro256::from_seed(ws);
        self.n_dealt = 0;
        // A new world: the link owners of the last one are not this one's.
        self.n_links = 0;
        let mut moved = 0;
        for t in 0..n {
            let base = self.n_dealt;
            for &s in self.cand.iter().take(cand) {
                if r.slots
                    .get(usize::from(s))
                    .is_some_and(|x| usize::from(x.owner()) == t)
                    && let Some(d) = self.dealt.get_mut(self.n_dealt)
                {
                    *d = s;
                    self.n_dealt += 1;
                }
            }
            let slots = self.dealt.get(base..self.n_dealt).unwrap_or(&[]);
            let Some(units) = self.units.get_mut(..slots.len()) else {
                continue;
            };
            for (u, &s) in units.iter_mut().zip(slots) {
                if let Some(x) = r.slots.get(usize::from(s)) {
                    *u = Unit {
                        card: x.card,
                        face: x.face,
                        base: x.base,
                        cmdr: x.cmdr,
                        origin: x.origin,
                    };
                }
            }
            units.sort_unstable();
            for k in (1..units.len()).rev() {
                let j = rng.below(k as u32 + 1) as usize;
                units.swap(k, j);
            }
            for (u, &s) in units.iter().zip(slots) {
                if let Some(x) = r.slots.get_mut(usize::from(s)) {
                    moved += u32::from(x.card != u.card);
                    x.card = u.card;
                    x.face = u.face;
                    x.base = u.base;
                    x.cmdr = u.cmdr;
                    x.origin = u.origin;
                }
            }
        }
        (self.n_dealt as u32, moved)
    }
}
