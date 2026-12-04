//! The deal: hidden identity units, sorted, shuffled and written back.

use super::{Redeal, St};
use gx_state::event::EmitStore;
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::store::n4 as lay;
use gx_view::seat_view;

/// Owners dealt: the layout's seats. A slot owned past them is not dealt.
pub(crate) const OWNERS: usize = lay::N;

/// The identity fields a shuffle permutes as one unit (D20) but the
/// subgame origin, packed so integer order is the order of the fields:
/// card, face, copiable values, commander marker.
type Head = u64;

/// `s`'s identity unit but its origin, as a sort key.
const fn head(s: &Slot) -> Head {
    (s.card as u64) << 48 | (s.face as u64) << 40 | (s.base as u64) << 8 | s.cmdr as u64
}

/// The whole unit (D20) as one sort key: the head, then the origin.
const fn whole(h: Head, origin: u16) -> u128 {
    (h as u128) << 16 | origin as u128
}

/// Writes unit (`h`, `origin`) into `s`; returns whether the card changed.
const fn put(s: &mut Slot, h: Head, origin: u16) -> bool {
    let card = (h >> 48) as u16;
    let moved = s.card != card;
    s.card = card;
    s.face = (h >> 40) as u8;
    s.base = (h >> 8) as u32;
    s.cmdr = h as u8;
    s.origin = origin;
    moved
}

impl Redeal {
    /// Redeals the identity units of every slot hidden from `seat`, owner by
    /// owner: the slots in canonical order (zone header, then position), the
    /// units sorted ascending (card, face, copiable values, commander marker,
    /// origin), Fisher-Yates shuffled by one `Xoshiro256::from_seed(ws)`
    /// that runs through the owners in seat order, written back in canonical
    /// order. Sorting first makes the world depend on the hidden multiset,
    /// the hidden positions and `ws`, never on the root's arrangement.
    /// Nothing else changes (no incarnation, `known` or order). Returns the
    /// slots dealt and how many changed card.
    ///
    /// Cost: one walk of the zone order files each hidden slot straight into
    /// its owner's run, in canonical order. A run whose units share one
    /// origin (every run but a subgame's) sorts 64-bit keys; another sorts
    /// the whole 80-bit unit, in the same order.
    pub fn deal_identities(&mut self, g: &mut St, seat: u8, ws: u64) -> (u32, u32) {
        let r = g.regions();
        let n = r.n;
        let mut count = [0usize; OWNERS];
        // Each owner's first origin, and whether another differs from it.
        let mut origin = [0u16; OWNERS];
        let mut mixed = [false; OWNERS];
        for h in r.zones.iter() {
            let (start, len) = (usize::from(h.start), usize::from(h.len));
            for &s in r.order.get(start..start + len).unwrap_or(&[]) {
                let Some(x) = r.slots.get(usize::from(s)) else {
                    continue;
                };
                let t = usize::from(x.owner());
                if seat_view::hidden(x, seat, n)
                    && let (Some(k), Some(o), Some(m)) =
                        (count.get_mut(t), origin.get_mut(t), mixed.get_mut(t))
                    && let at = t * lay::S + *k
                    && let (Some(d), Some(hd)) = (self.dealt.get_mut(at), self.heads.get_mut(at))
                {
                    if *k == 0 {
                        *o = x.origin;
                    }
                    *m |= *o != x.origin;
                    *d = s;
                    *hd = head(x);
                    *k += 1;
                }
            }
        }
        self.runs = count;
        // A new world: the link owners of the last one are not this one's.
        self.n_links = 0;
        let mut rng = Xoshiro256::from_seed(ws);
        let mut moved = 0;
        for (t, &c) in count.iter().enumerate().take(n) {
            let run = t * lay::S..t * lay::S + c;
            let (Some(heads), Some(slots)) = (self.heads.get_mut(run.clone()), self.dealt.get(run))
            else {
                continue;
            };
            if !mixed[t] {
                heads.sort_unstable();
                shuffle(&mut rng, heads);
                for (&h, &s) in heads.iter().zip(slots) {
                    if let Some(x) = r.slots.get_mut(usize::from(s)) {
                        moved += u32::from(put(x, h, origin[t]));
                    }
                }
                continue;
            }
            // A subgame's run: the whole unit, origins read back from the
            // slots (no slot of this run is written yet).
            let Some(units) = self.wide.get_mut(..c) else {
                continue;
            };
            for ((u, &h), &s) in units.iter_mut().zip(heads.iter()).zip(slots) {
                *u = whole(h, r.slots.get(usize::from(s)).map_or(0, |x| x.origin));
            }
            units.sort_unstable();
            shuffle(&mut rng, units);
            for (&u, &s) in units.iter().zip(slots) {
                if let Some(x) = r.slots.get_mut(usize::from(s)) {
                    moved += u32::from(put(x, (u >> 16) as Head, u as u16));
                }
            }
        }
        (count.iter().sum::<usize>() as u32, moved)
    }
}

/// Fisher-Yates over `v`, last position first, one `below` per position.
fn shuffle<T>(rng: &mut Xoshiro256, v: &mut [T]) {
    for k in (1..v.len()).rev() {
        let j = rng.below(k as u32 + 1) as usize;
        v.swap(k, j);
    }
}
