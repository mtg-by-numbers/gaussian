//! Resume (`Config::node_cache`, S2 layer (c)): the states a simulation in a
//! held world stood in at the searched points it reached, so a later
//! simulation in the same world descends to the deepest of them without
//! playing the path again.
//!
//! A snapshot is keyed by the snapshot it was played from (or its world's
//! root, [`ROOT`]) and the tree edge played, inside one world: a path, not a
//! node, so a node the transposition table shares between two paths has one
//! snapshot per path. It holds the store and `derived` (a live-bytes fork),
//! every seat's walk-policy memory, the two path counters (`Sim::ord`,
//! `Sim::spent`), and the point's posed decision, legal list and candidates.
//!
//! Exact against the same search without it, under `Config::world_seeds`:
//! every input of a walk is then a function of (world, path), a fork copies
//! the live bytes exactly, and `Scratch` carries nothing across a decision
//! (docs/hld/14-speed-alloc.md, "Scratch"), so a restore clears the list tag
//! as a held copy does. The descent repeats the tree's own calls in the same
//! order; every case where the loop reads the world goes live first.
//!
//! Slots are allocated in [`Snaps::reserve`], before a search's first
//! simulation and inside `alloc_scope!(search.fork)` (its sign-off: at
//! most [`MAX_SNAPS`] snapshot forks a search, shared over the held worlds),
//! grow only; a run
//! allocates nothing else. A world holds `cap / worlds` slots (rounded up);
//! at its share it replaces its childless snapshot whose edge has the fewest
//! visits, when the new point's edge has more, so the pool follows the hot
//! part of the tree. A slot with a live child is never replaced, so no live
//! snapshot's parent is reused; the index is rebuilt on a replacement.
//!
//! Design: [14-speed-alloc.md](../../../../../docs/hld/14-speed-alloc.md)
//! ("Scratch", "Live-bytes fork") for what a copy carries; the module map row
//! of `gx-search` in [00-overview](../../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::Decision;
use gx_core::legal;
use gx_state::play::fork as fk;

use crate::determinise::{Dv, St};
use crate::sim::world::{MAX_HELD, World};
use crate::sim::{CODES, SEATS};
use crate::tree::key::Cands;
use crate::tree::pay::Plans;

/// The most snapshots one search keeps: 4,096 store plus `derived` blocks
/// (about 900 MB at four seats); [`Config::snap_slots`] picks the count, 256
/// by default and 1,024 above 5,000 simulations.
///
/// [`Config::snap_slots`]: crate::sim::Config::snap_slots
pub const MAX_SNAPS: u32 = 4096;

/// A world's root: its held deal, the policies freshly reset.
pub(super) const ROOT: u16 = u16::MAX;
/// No snapshot: the simulation passed a point the pool had no slot for, so
/// nothing below it is saved.
pub(super) const NO_SNAP: u16 = u16::MAX - 1;

/// Reusable `'static` store/derived/code buffers for one snapshot slot.
pub(crate) struct SnapBuf {
    g: Box<St>,
    d: Box<Dv>,
    codes: Box<[u32; CODES]>,
}

/// One saved point's metadata (the heavy buffers live in [`SnapBuf`]).
pub(super) struct Snap<P> {
    /// The held world it belongs to (its world index).
    world: u32,
    /// The snapshot it was played from, or [`ROOT`].
    parent: u16,
    /// The tree edge played from there.
    edge: u32,
    /// The posed decision at the point (`None` in a slot never saved).
    pub(super) dec: Option<Decision>,
    /// `Sim::ord` at the point.
    pub(super) ord: u32,
    /// `Sim::spent` at the point.
    pub(super) spent: u32,
    /// Every seat's walk policy at the point.
    pols: [P; SEATS],
    /// The point's legal list length.
    pub(super) n: usize,
    /// The point's candidates.
    pub(super) cands: Cands,
    /// The payment plans its lead cast's edges stand for.
    pub(super) plans: Plans,
    /// Live snapshots saved from this one: a slot with any is never evicted,
    /// so no live snapshot's parent is ever reused.
    kids: u16,
}

/// Index size for `cap` slots: `2 x cap` rounded up to a power of two.
fn index_len(cap: u16) -> usize {
    (usize::from(cap) * 2).next_power_of_two().max(2)
}

#[inline(always)]
fn snap_hash(world: u32, parent: u16, edge: u32, mask: usize) -> usize {
    let mut h = (u64::from(world) << 48) ^ (u64::from(parent) << 32) ^ u64::from(edge);
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    (h as usize) & mask
}

/// A search's snapshots: slots grown once, the first `used` in use, and each
/// held world's count (worlds past [`MAX_HELD`] never resume).
pub(super) struct Snaps<P> {
    slots: Vec<Snap<P>>,
    bufs: Vec<SnapBuf>,
    /// Open-addressed hash table (`slot index` or `NO_SNAP`), `2 x cap`
    /// rounded up to a power of two long, grown only; `mask` is the length in
    /// use, less one.
    index: Box<[u16]>,
    mask: usize,
    used: u16,
    cap: u16,
    /// Slots one held world may hold: `cap / worlds`, at least one.
    quota: u16,
    per: [u16; MAX_HELD as usize],
    /// A world's lower bound on the visits of its least-visited childless
    /// slot's edge, from its last scan (edge visits only grow); `0` after a
    /// save or a slot turning childless. A save with no more visits than the
    /// bound has no victim, without a scan.
    lo: [u32; MAX_HELD as usize],
}

impl<P: Clone + gx_policy::Policy> Snaps<P> {
    /// No slots.
    pub(super) fn new() -> Self {
        Self {
            slots: Vec::new(),
            bufs: Vec::new(),
            index: Box::new([]),
            mask: 0,
            used: 0,
            cap: 0,
            quota: 0,
            per: [0; MAX_HELD as usize],
            lo: [0; MAX_HELD as usize],
        }
    }

    /// Swaps the reusable heavy snapshot buffers with `bufs`, resetting live
    /// slot occupancy.
    pub(super) fn swap_bufs(&mut self, bufs: &mut Vec<SnapBuf>) {
        core::mem::swap(&mut self.bufs, bufs);
        self.used = 0;
        self.cap = 0;
    }

    /// Empties the pool and sizes it for a search: `cap` slots, grown (inside
    /// `alloc_scope!(search.fork)`) when fewer are held. `base` fills a new
    /// slot's policies.
    pub(super) fn reserve(&mut self, cap: u16, quota: u16, base: &P) {
        let want = usize::from(cap);
        if self.slots.len() < want {
            gx_alloc::alloc_scope!(search.fork);
            self.slots.reserve_exact(want - self.slots.len());
            while self.slots.len() < want {
                self.slots.push(Snap {
                    world: 0,
                    parent: NO_SNAP,
                    edge: 0,
                    dec: None,
                    ord: 0,
                    spent: 0,
                    pols: core::array::from_fn(|_| base.clone()),
                    n: 0,
                    cands: Cands::default(),
                    plans: Plans::default(),
                    kids: 0,
                });
            }
        }
        // Reserve pointer slots up front; materialize each `SnapBuf` (~230 KiB)
        // lazily on first save so shallow searches avoid cold page faults and
        // L3 pressure while staying zero-alloc on repeat runs.
        if self.bufs.capacity() < want {
            gx_alloc::alloc_scope!(search.fork);
            self.bufs.reserve_exact(want - self.bufs.len());
        }
        let need = index_len(cap);
        if self.index.len() < need {
            gx_alloc::alloc_scope!(search.fork);
            self.index = vec![NO_SNAP; need].into_boxed_slice();
        }
        self.mask = need - 1;
        self.used = 0;
        self.cap = cap;
        self.quota = quota.max(1);
        self.per = [0; MAX_HELD as usize];
        self.lo = [0; MAX_HELD as usize];
        self.index[..need].fill(NO_SNAP);
    }

    /// The snapshot played from `parent` by edge `edge` in world `world`.
    #[inline]
    pub(super) fn find(&self, world: u32, parent: u16, edge: u32) -> Option<u16> {
        if parent == NO_SNAP || self.used == 0 {
            return None;
        }
        let mut h = snap_hash(world, parent, edge, self.mask);
        loop {
            let slot = self.index[h];
            if slot == NO_SNAP {
                return None;
            }
            let s = &self.slots[usize::from(slot)];
            if s.edge == edge && s.parent == parent && s.world == world {
                return Some(slot);
            }
            h = (h + 1) & self.mask;
        }
    }

    /// Snapshot `i`.
    pub(super) fn get(&self, i: u16) -> &Snap<P> {
        &self.slots[usize::from(i)]
    }

    /// Snapshot `i`'s saved legal codes slice (`..n`).
    pub(super) fn codes(&self, i: u16) -> &[u32] {
        let idx = usize::from(i);
        &self.bufs[idx].codes[..self.slots[idx].n]
    }

    /// Saves the world as it stands, reached from `parent` by `edge` in world
    /// `world`, with the point `(dec, codes, cands, plans)`, the policies and
    /// the two counters. A world at its quota (or a full pool) replaces its
    /// childless snapshot whose edge has the fewest visits (`visits`), when
    /// that is fewer than `edge`'s; `None` when it has no such slot. The
    /// flag is whether the slot replaced one.
    pub(super) fn save(
        &mut self,
        key: (u32, u16, u32),
        w: &World,
        pols: &[P; SEATS],
        point: (Decision, &[u32], &Cands, &Plans),
        counters: (u32, u32),
        visits: impl Fn(u32) -> u32,
    ) -> Option<(u16, bool)> {
        let wi = key.0 as usize;
        let per = *self.per.get(wi)?;
        let fresh = self.used < self.cap && per < self.quota;
        let i = if fresh {
            self.per[wi] += 1;
            self.used += 1;
            self.used - 1
        } else {
            let mine = visits(key.2);
            if mine <= self.lo[wi] {
                debug_assert!(self.victim(key.0, key.1, mine, &visits).0.is_none());
                return None;
            }
            let (v, low) = self.victim(key.0, key.1, mine, &visits);
            self.lo[wi] = low;
            let v = v?;
            self.remove(v);
            let old = self.slots[usize::from(v)].parent;
            if old < NO_SNAP {
                self.slots[usize::from(old)].kids -= 1;
            }
            v
        };
        let idx = usize::from(i);
        if idx >= self.bufs.len() {
            gx_alloc::alloc_scope!(search.fork);
            while self.bufs.len() <= idx {
                self.bufs.push(SnapBuf {
                    g: Box::new(St::EMPTY),
                    d: Box::new(Dv::ZERO),
                    codes: Box::new([0u32; CODES]),
                });
            }
        }
        let s = &mut self.slots[idx];
        let b = &mut self.bufs[idx];
        (s.world, s.parent, s.edge) = key;
        s.kids = 0;
        fk::fork(&w.g, &w.d, &mut b.g, &mut b.d);
        for (q, p) in s.pols.iter_mut().zip(pols) {
            q.fork_from(p);
        }
        let (dec, codes, cands, plans) = point;
        s.dec = Some(dec);
        s.n = codes.len().min(CODES);
        b.codes[..s.n].copy_from_slice(&codes[..s.n]);
        s.cands.copy_live_from(cands);
        s.plans.copy_live_from(plans);
        (s.ord, s.spent) = counters;
        if key.1 < NO_SNAP {
            self.slots[usize::from(key.1)].kids += 1;
        }
        self.lo[wi] = 0;
        self.insert(i);
        Some((i, !fresh))
    }

    /// Enters slot `i` under its key.
    fn insert(&mut self, i: u16) {
        let s = &self.slots[usize::from(i)];
        let mut h = snap_hash(s.world, s.parent, s.edge, self.mask);
        while self.index[h] != NO_SNAP {
            h = (h + 1) & self.mask;
        }
        self.index[h] = i;
    }

    /// Takes slot `i` out of the index (backward-shift delete: no tombstone).
    fn remove(&mut self, i: u16) {
        let m = self.mask;
        let home = |s: &Snap<P>| snap_hash(s.world, s.parent, s.edge, m);
        let mut hole = home(&self.slots[usize::from(i)]);
        while self.index[hole] != i {
            hole = (hole + 1) & m;
        }
        let mut j = hole;
        loop {
            j = (j + 1) & m;
            let t = self.index[j];
            if t == NO_SNAP {
                break;
            }
            let k = home(&self.slots[usize::from(t)]);
            if (j.wrapping_sub(k) & m) >= (j.wrapping_sub(hole) & m) {
                self.index[hole] = t;
                hole = j;
            }
        }
        self.index[hole] = NO_SNAP;
    }

    /// The slot a save in `world` from `parent` with `mine` visits replaces:
    /// the world's childless snapshot (never `parent`) with the fewest edge
    /// visits, if fewer than `mine`; and the fewest visits over the world's
    /// childless snapshots, `parent` too (the new lower bound).
    fn victim(
        &self,
        world: u32,
        parent: u16,
        mine: u32,
        visits: &impl Fn(u32) -> u32,
    ) -> (Option<u16>, u32) {
        let mut best: Option<(u32, u16)> = None;
        let mut low = u32::MAX;
        for j in 0..self.used {
            let s = &self.slots[usize::from(j)];
            if s.world != world || s.kids > 0 {
                continue;
            }
            let v = visits(s.edge);
            low = low.min(v);
            if j != parent && best.is_none_or(|(bv, _)| v < bv) {
                best = Some((v, j));
            }
        }
        (best.filter(|&(v, _)| v < mine).map(|(_, j)| j), low)
    }

    /// Puts snapshot `i` back into the world buffers and the policies: the
    /// store and `derived` copied back, the saved legal list kept for the
    /// posed decision (so the first `apply` does not re-enumerate), and every
    /// seat's policy copied.
    pub(super) fn restore(&self, i: u16, w: &mut World, pols: &mut [P; SEATS]) {
        let idx = usize::from(i);
        let s = &self.slots[idx];
        let b = &self.bufs[idx];
        fk::fork(&b.g, &b.d, &mut w.g, &mut w.d);
        if let Some(dec) = s.dec {
            let list = (&mut w.x.legal[..], &mut w.x.legal_tag);
            legal::keep(list, &*w.g, &dec, &b.codes[..s.n]);
        } else {
            legal::clear_tag(&mut w.x.legal_tag);
        }
        for (p, q) in pols.iter_mut().zip(&s.pols) {
            p.fork_from(q);
        }
    }
}
