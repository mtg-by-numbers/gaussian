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
        let mut perm = [0u16; lay::S];
        for (t, &c) in self.runs.iter().enumerate().take(n) {
            let run = t * lay::S..t * lay::S + c;
            let (Some(sorted), Some(slots), Some(heads)) = (
                self.sorted_units.get(run.clone()),
                self.dealt.get(run.clone()),
                self.heads.get_mut(run),
            ) else {
                continue;
            };
            if let Some(p) = p.filter(|p| p.has_pins(t as u8)) {
                let Some(units) = self.wide.get_mut(..c) else {
                    continue;
                };
                units.copy_from_slice(sorted);
                let k = c - self.apart[t];
                shuffle(&mut rng, units, k);
                let lib = zone::segment(r.order, r.zones, r.index, zone::library(t));
                p.apply_pins(t, &mut rng, &mut units[..k], &slots[..k], (lib, r.slots));
                for ((&u, &s), src) in units.iter().zip(slots).zip(heads.iter_mut()) {
                    if let Some(x) = r.slots.get_mut(usize::from(s)) {
                        moved += u32::from(put(x, (u >> 32) as Head, (u >> 16) as u16));
                    }
                    *src = u64::from(u as u16);
                }
            } else {
                let idx = &mut perm[..c];
                for (k, slot) in idx.iter_mut().enumerate() {
                    *slot = k as u16;
                }
                shuffle(&mut rng, idx, c - self.apart[t]);
                for ((&pi, &s), src) in idx.iter().zip(slots).zip(heads.iter_mut()) {
                    let u = sorted[usize::from(pi)];
                    if let Some(x) = r.slots.get_mut(usize::from(s)) {
                        moved += u32::from(put(x, (u >> 32) as Head, (u >> 16) as u16));
                    }
                    *src = u64::from(u as u16);
                }
            }
        }
        (self.runs.iter().sum::<usize>() as u32, moved)
    }

    /// [`Self::deal_identities`] without the shuffle: each owner's hidden
    /// units written back in ascending order over its hidden slots in
    /// canonical order, the sources recorded the same way. Also saves each
    /// owner's post-sort `(unit, sr_slot)` keys into `self.sorted_units` so
    /// [`Self::world_of`] can reuse them without re-walking or re-sorting.
    pub(crate) fn sort_identities(&mut self, g: &mut St, seat: u8) -> (u32, u32) {
        self.write_units(g, seat, None, true, None)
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
        let (count, origin, mixed, has_base) =
            self.gather_runs((r.slots, r.order, r.zones, n), seat);
        self.runs = count;
        // A new world: the link owners of the last one are not this one's.
        self.n_links = 0;
        let mut moved = 0;
        let mut perm = [0u16; lay::S];
        for (t, &c) in count.iter().enumerate().take(n) {
            let has_pins = pins.is_some_and(|p| p.has_pins(t as u8));
            moved += if !mixed[t] && !has_base[t] && !has_pins {
                self.write_run_u64((t, c, origin[t]), r.slots, rng.as_mut(), save_sorted)
            } else {
                self.write_run_wide(
                    (t, c, origin[t], mixed[t]),
                    (&mut r.slots[..], r.order, &*r.zones, r.index),
                    (rng.as_mut(), save_sorted, pins.filter(|_| has_pins)),
                    &mut perm,
                )
            };
        }
        (count.iter().sum::<usize>() as u32, moved)
    }

    /// Walks zone order once and files each hidden slot into its owner's run.
    fn gather_runs(
        &mut self,
        (slots, order, zones, n): (&[Slot], &[u16], &[zone::ZoneHeader], usize),
        seat: u8,
    ) -> (
        [usize; OWNERS],
        [u16; OWNERS],
        [bool; OWNERS],
        [bool; OWNERS],
    ) {
        let mut count = [0usize; OWNERS];
        let mut origin = [0u16; OWNERS];
        let mut mixed = [false; OWNERS];
        let mut has_base = [false; OWNERS];
        self.apart = [0; OWNERS];
        for h in zones.iter() {
            let (start, len) = (usize::from(h.start), usize::from(h.len));
            for &s in order.get(start..start + len).unwrap_or(&[]) {
                let Some(x) = slots.get(usize::from(s)) else {
                    continue;
                };
                let t = usize::from(x.owner());
                if !self.deals(x, seat, n) || t >= OWNERS {
                    continue;
                }
                let k = count[t];
                let at = t * lay::S + k;
                let (Some(d), Some(hd)) = (self.dealt.get_mut(at), self.heads.get_mut(at)) else {
                    continue;
                };
                if k == 0 {
                    origin[t] = x.origin;
                }
                mixed[t] |= origin[t] != x.origin;
                has_base[t] |= x.base != 0;
                // The zones of the walk end with the Attraction decks, so its cards are the run's last ones.
                self.apart[t] += usize::from(x.zone == zone::attraction_deck(t));
                *d = s;
                *hd = head(x);
                count[t] = k + 1;
            }
        }
        (count, origin, mixed, has_base)
    }

    /// Fast path for an owner with constant `origin`, zero `base`, and no pins:
    /// sorts and shuffles packed 64-bit `(card, face, cmdr, src)` keys in place.
    fn write_run_u64(
        &mut self,
        (t, c, o): (usize, usize, u16),
        store_slots: &mut [Slot],
        rng: Option<&mut Xoshiro256>,
        save_sorted: bool,
    ) -> u32 {
        let run = t * lay::S..t * lay::S + c;
        let (Some(heads), Some(slots)) = (self.heads.get_mut(run.clone()), self.dealt.get(run))
        else {
            return 0;
        };
        for (h, &s) in heads.iter_mut().zip(slots) {
            let old = *h;
            *h = ((old >> 16) & 0xFFFF_FF00_0000) | ((old & 0xFF) << 16) | u64::from(s);
        }
        let k = c - self.apart[t];
        sort(heads, k);
        if save_sorted && let Some(dst) = self.sorted_units.get_mut(t * lay::S..t * lay::S + c) {
            save_u64_sorted(dst, heads, slots, o, rng.is_none());
        }
        if let Some(rng) = rng {
            shuffle(rng, heads, k);
        }
        let mut moved = 0;
        for (h, &s) in heads.iter_mut().zip(slots) {
            let k = *h;
            if let Some(x) = store_slots.get_mut(usize::from(s)) {
                let card = (k >> 32) as u16;
                moved += u32::from(x.card != card);
                x.card = card;
                x.face = (k >> 24) as u8;
                x.base = 0;
                x.cmdr = (k >> 16) as u8;
                x.origin = o;
            }
            *h = u64::from(k as u16);
        }
        moved
    }

    /// General 128-bit path for runs with mixed origins, non-zero `base`, or
    /// active belief pins.
    fn write_run_wide(
        &mut self,
        (t, c, o_first, mixed): (usize, usize, u16, bool),
        (store_slots, order, zones, zindex): (&mut [Slot], &[u16], &[zone::ZoneHeader], &[u8; 256]),
        (rng, save_sorted, pins): (Option<&mut Xoshiro256>, bool, Option<&ObservationMemory>),
        perm: &mut [u16; lay::S],
    ) -> u32 {
        let run = t * lay::S..t * lay::S + c;
        let (Some(heads), Some(slots), Some(units)) = (
            self.heads.get_mut(run.clone()),
            self.dealt.get(run),
            self.wide.get_mut(..c),
        ) else {
            return 0;
        };
        for ((u, &h), &s) in units.iter_mut().zip(heads.iter()).zip(slots) {
            let o = if mixed {
                store_slots.get(usize::from(s)).map_or(0, |x| x.origin)
            } else {
                o_first
            };
            *u = whole(h, o) << 16 | u128::from(s);
        }
        let k = c - self.apart[t];
        sort(units, k);
        if save_sorted && let Some(dst) = self.sorted_units.get_mut(t * lay::S..t * lay::S + c) {
            save_wide_sorted(dst, units, slots, rng.is_none());
        }
        if let Some(rng) = rng {
            if let Some(p) = pins {
                shuffle(rng, units, k);
                let lib = zone::segment(order, zones, zindex, zone::library(t));
                p.apply_pins(t, rng, &mut units[..k], &slots[..k], (lib, store_slots));
                return write_back_wide(units, slots, heads, store_slots);
            }
            let idx = &mut perm[..c];
            for (k, slot) in idx.iter_mut().enumerate() {
                *slot = k as u16;
            }
            shuffle(rng, idx, k);
            return write_back_indexed(units, idx, slots, heads, store_slots);
        }
        write_back_wide(units, slots, heads, store_slots)
    }
}

fn save_u64_sorted(dst: &mut [u128], heads: &[u64], slots: &[u16], o: u16, post_sort: bool) {
    for ((d, &k), &s) in dst.iter_mut().zip(heads.iter()).zip(slots) {
        let hd = ((k & 0xFFFF_FF00_0000) << 16) | ((k >> 16) & 0xFF);
        let src = if post_sort { s } else { k as u16 };
        *d = whole(hd, o) << 16 | u128::from(src);
    }
    if post_sort {
        sort_tie_runs(dst);
    }
}

fn save_wide_sorted(dst: &mut [u128], units: &[u128], slots: &[u16], post_sort: bool) {
    if post_sort {
        for ((d, &u), &s) in dst.iter_mut().zip(units.iter()).zip(slots) {
            *d = (u & !0xFFFFu128) | u128::from(s);
        }
        sort_tie_runs(dst);
    } else {
        dst.copy_from_slice(units);
    }
}

fn write_back_wide(units: &[u128], slots: &[u16], heads: &mut [u64], store: &mut [Slot]) -> u32 {
    let mut moved = 0;
    for ((&u, &s), src) in units.iter().zip(slots).zip(heads.iter_mut()) {
        if let Some(x) = store.get_mut(usize::from(s)) {
            moved += u32::from(put(x, (u >> 32) as Head, (u >> 16) as u16));
        }
        *src = u64::from(u as u16);
    }
    moved
}

fn write_back_indexed(
    units: &[u128],
    idx: &[u16],
    slots: &[u16],
    heads: &mut [u64],
    store: &mut [Slot],
) -> u32 {
    let mut moved = 0;
    for ((&pi, &s), src) in idx.iter().zip(slots).zip(heads.iter_mut()) {
        let u = units[usize::from(pi)];
        if let Some(x) = store.get_mut(usize::from(s)) {
            moved += u32::from(put(x, (u >> 32) as Head, (u >> 16) as u16));
        }
        *src = u64::from(u as u16);
    }
    moved
}

/// Sorts consecutive runs sharing the same upper 112-bit identity unit so
/// their low 16-bit source slots are ascending.
fn sort_tie_runs(units: &mut [u128]) {
    let mut i = 0;
    while i < units.len() {
        let key = units[i] >> 16;
        let mut j = i + 1;
        while j < units.len() && (units[j] >> 16) == key {
            j += 1;
        }
        if j - i > 1 {
            units[i..j].sort_unstable();
        }
        i = j;
    }
}

/// Sorts the units of a run, its first `k` and those of the Attraction deck after them each among themselves.
fn sort<T: Ord>(units: &mut [T], k: usize) {
    let (own, apart) = units.split_at_mut(k);
    own.sort_unstable();
    apart.sort_unstable();
}

/// Fisher-Yates over the first `k` of `v`, last position first, one `below` per position; then the same over the rest,
/// an Attraction deck (CR 718.2), whose cards are never in a library or a hand.
fn shuffle<T>(rng: &mut Xoshiro256, v: &mut [T], k: usize) {
    let (own, apart) = v.split_at_mut(k);
    for part in [own, apart] {
        for k in (1..part.len()).rev() {
            let j = rng.below(k as u32 + 1) as usize;
            part.swap(k, j);
        }
    }
}
