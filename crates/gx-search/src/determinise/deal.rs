//! The deal: hidden identity units, sorted, shuffled and written back.

use super::memory::ObservationMemory;
use super::{Redeal, St};
use gx_state::event::EmitStore;
use gx_state::play::store as lay;
use gx_state::rng::Xoshiro256;
use gx_state::store::d01_store_identity_zones::Slot;
use gx_state::zone;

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
    /// Each unit carries its source slot through the sort and the shuffle:
    /// afterwards `heads[t x S + k]` is the slot unit `k` of owner `t`'s run
    /// was read from, and `dealt[t x S + k]` the slot it was written to.
    ///
    /// Cost: one walk of the zone order files each hidden slot straight into
    /// its owner's run, in canonical order, then one sort of 128-bit keys
    /// (unit, then source) per run.
    pub fn deal_identities(&mut self, g: &mut St, seat: u8, ws: u64) -> (u32, u32) {
        self.write_units(g, seat, Some(Xoshiro256::from_seed(ws)), false, None)
    }

    /// Like [`Self::deal_identities`], also saving each owner's sorted units
    /// into `self.sorted_units` for [`Self::deal_from_cache`].
    pub(crate) fn deal_identities_cached(
        &mut self,
        g: &mut St,
        seat: u8,
        ws: u64,
        p: Option<&ObservationMemory>,
    ) -> (u32, u32) {
        self.write_units(g, seat, Some(Xoshiro256::from_seed(ws)), true, p)
    }

    /// Re-shuffles and writes back the cached sorted hidden units from the
    /// same seat root, skipping the zone walk and `sort_unstable`.
    pub(crate) fn deal_from_cache(
        &mut self,
        g: &mut St,
        ws: u64,
        p: Option<&ObservationMemory>,
    ) -> (u32, u32) {
        let r = g.regions();
        let n = r.n;
        self.n_links = 0;
        let mut rng = Xoshiro256::from_seed(ws);
        let mut moved = 0;
        for (t, &c) in self.runs.iter().enumerate().take(n) {
            let run = t * lay::S..t * lay::S + c;
            let (Some(sorted), Some(slots), Some(heads), Some(units)) = (
                self.sorted_units.get(run.clone()),
                self.dealt.get(run.clone()),
                self.heads.get_mut(run),
                self.wide.get_mut(..c),
            ) else {
                continue;
            };
            units.copy_from_slice(sorted);
            shuffle(&mut rng, units);
            if let Some(p) = p.filter(|p| p.has_pins(t as u8)) {
                let lib = zone::segment(r.order, r.zones, r.index, zone::library(t));
                p.apply_pins(t, &mut rng, units, slots, (lib, r.slots));
            }
            for ((&u, &s), src) in units.iter().zip(slots).zip(heads.iter_mut()) {
                if let Some(x) = r.slots.get_mut(usize::from(s)) {
                    moved += u32::from(put(x, (u >> 32) as Head, (u >> 16) as u16));
                }
                *src = u64::from(u as u16);
            }
        }
        (self.runs.iter().sum::<usize>() as u32, moved)
    }

    /// [`Self::deal_identities`] without the shuffle: each owner's hidden
    /// units written back in ascending order over its hidden slots in
    /// canonical order, the sources recorded the same way. The seat root's
    /// arrangement (`seat::root`): a function of the hidden multiset and the
    /// hidden positions only.
    pub(crate) fn sort_identities(&mut self, g: &mut St, seat: u8) -> (u32, u32) {
        self.write_units(g, seat, None, false, None)
    }

    /// The deal's body: gather, sort, shuffle when `rng` is given, write back.
    fn write_units(
        &mut self,
        g: &mut St,
        seat: u8,
        mut rng: Option<Xoshiro256>,
        save_sorted: bool,
        pins: Option<&ObservationMemory>,
    ) -> (u32, u32) {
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
                if self.deals(x, seat, n)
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
        let mut moved = 0;
        for (t, &c) in count.iter().enumerate().take(n) {
            let run = t * lay::S..t * lay::S + c;
            let (Some(heads), Some(slots)) = (self.heads.get_mut(run.clone()), self.dealt.get(run))
            else {
                continue;
            };
            // The unit, then the source slot: sorting by the unit first
            // keeps the sequence of units; equal units tie-break by source.
            let Some(units) = self.wide.get_mut(..c) else {
                continue;
            };
            for ((u, &h), &s) in units.iter_mut().zip(heads.iter()).zip(slots) {
                // A subgame's run reads each origin back from its slot (no
                // slot of this run is written yet); another run has one.
                let o = if mixed[t] {
                    r.slots.get(usize::from(s)).map_or(0, |x| x.origin)
                } else {
                    origin[t]
                };
                *u = whole(h, o) << 16 | u128::from(s);
            }
            units.sort_unstable();
            if save_sorted && let Some(dst) = self.sorted_units.get_mut(t * lay::S..t * lay::S + c)
            {
                dst.copy_from_slice(units);
            }
            if let Some(rng) = rng.as_mut() {
                shuffle(rng, units);
                if let Some(p) = pins.filter(|p| p.has_pins(t as u8)) {
                    let lib = zone::segment(r.order, r.zones, r.index, zone::library(t));
                    p.apply_pins(t, rng, units, slots, (lib, r.slots));
                }
            }
            for ((&u, &s), src) in units.iter().zip(slots).zip(heads.iter_mut()) {
                if let Some(x) = r.slots.get_mut(usize::from(s)) {
                    moved += u32::from(put(x, (u >> 32) as Head, (u >> 16) as u16));
                }
                *src = u64::from(u as u16);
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
