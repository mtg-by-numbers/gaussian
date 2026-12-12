//! Per-game deterministic reservoir buffering for `pair --train-record`.
//!
//! Design: `docs/search-bot.md` ("Nets: the model contract").
//!
//! When `--train-samples-per-seat K` or `--train-record-leaves N` is active,
//! samples are kept in per-seat Knuth Algorithm R reservoirs seeded strictly
//! from `(game_seed, rotation, seat, kind)` and flushed in ascending `at`
//! order at the end of the game so output bytes match at any `--jobs`.

use gx_log::train::{Cand, Header};

use crate::pair::game::N;

/// One encoded sample held until the game frame is flushed in `at` order.
pub(super) struct Saved {
    pub at: u64,
    pub turn: u32,
    pub seat: u8,
    pub choice: u16,
    pub rows: Vec<u16>,
    pub cells: Vec<i32>,
    pub options: Vec<i32>,
    pub cands: Vec<Cand>,
    pub value: Vec<i64>,
    pub random: Option<u16>,
    pub is_leaf: bool,
    pub is_alt_view: bool,
    pub pol_gated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Slot {
    Skip,
    Push,
    Replace(usize),
}

fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^ (z >> 31)
}

struct Reservoir {
    cap: usize,
    seen: u64,
    rng: u64,
    items: Vec<Vec<Saved>>,
}

impl Reservoir {
    fn new(cap: usize) -> Self {
        Self {
            cap,
            seen: 0,
            rng: 0,
            items: Vec::with_capacity(cap),
        }
    }

    fn reset(&mut self, seed: u64, rotation: u8, seat: u8, kind: u8) {
        self.seen = 0;
        self.items.clear();
        let mut s = seed
            ^ u64::from(rotation).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ u64::from(seat).wrapping_mul(0xbf58_476d_1ce4_e5b9)
            ^ u64::from(kind).wrapping_mul(0x94d0_49bb_1331_11eb);
        let _ = splitmix(&mut s);
        self.rng = s;
    }

    fn pick(&mut self) -> Slot {
        if self.cap == 0 {
            return Slot::Skip;
        }
        if self.items.len() < self.cap {
            return Slot::Push;
        }
        self.seen += 1;
        let j = ((u128::from(splitmix(&mut self.rng)) * u128::from(self.seen)) >> 64) as u64;
        if j < self.cap as u64 {
            Slot::Replace(j as usize)
        } else {
            Slot::Skip
        }
    }

    fn put(&mut self, slot: Slot, item: Vec<Saved>) {
        match slot {
            Slot::Push => {
                self.items.push(item);
                self.seen += 1;
            }
            Slot::Replace(i) => self.items[i] = item,
            Slot::Skip => {}
        }
    }
}

/// Per-game sample buffer holding optional per-seat root and leaf reservoirs.
pub(super) struct GamePool {
    root_cap: Option<u32>,
    leaf_cap: u32,
    uncapped_roots: Vec<Saved>,
    root_res: [Reservoir; N],
    leaf_res: [Reservoir; N],
}

impl GamePool {
    pub(super) fn new(root_cap: Option<u32>, leaf_cap: u32) -> Self {
        let (rc, lc) = (root_cap.unwrap_or(0) as usize, leaf_cap as usize);
        Self {
            root_cap,
            leaf_cap,
            uncapped_roots: Vec::new(),
            root_res: core::array::from_fn(|_| Reservoir::new(rc)),
            leaf_res: core::array::from_fn(|_| Reservoir::new(lc)),
        }
    }

    pub(super) fn root_cap(&self) -> Option<u32> {
        self.root_cap
    }

    pub(super) fn leaf_cap(&self) -> u32 {
        self.leaf_cap
    }

    pub(super) fn buffered(&self) -> bool {
        self.root_cap.is_some() || self.leaf_cap > 0
    }

    pub(super) fn reset(&mut self, seed: u64, rotation: u8) {
        self.uncapped_roots.clear();
        for seat in 0..N {
            self.root_res[seat].reset(seed, rotation, seat as u8, 0);
            self.leaf_res[seat].reset(seed, rotation, seat as u8, 1);
        }
    }

    pub(super) fn pick_root(&mut self, seat: usize) -> Slot {
        match self.root_cap {
            None => Slot::Push,
            Some(_) => self.root_res[seat].pick(),
        }
    }

    pub(super) fn put_root(&mut self, seat: usize, slot: Slot, items: Vec<Saved>) {
        match self.root_cap {
            None => self.uncapped_roots.extend(items),
            Some(_) => self.root_res[seat].put(slot, items),
        }
    }

    pub(super) fn pick_leaf(&mut self, seat: usize) -> Slot {
        self.leaf_res[seat].pick()
    }

    pub(super) fn put_leaf(&mut self, seat: usize, slot: Slot, items: Vec<Saved>) {
        self.leaf_res[seat].put(slot, items);
    }

    pub(super) fn drain_sorted(&mut self) -> Vec<Saved> {
        let mut out = core::mem::take(&mut self.uncapped_roots);
        for seat in 0..N {
            for mut grp in self.root_res[seat].items.drain(..) {
                out.append(&mut grp);
            }
            for mut grp in self.leaf_res[seat].items.drain(..) {
                out.append(&mut grp);
            }
        }
        out.sort_unstable_by_key(|s| (s.at, s.is_leaf, s.seat));
        out
    }
}

pub(super) fn pack_cells(h: &Header, rows: &[u16], cells: &[i32]) -> Vec<i32> {
    let total = h
        .blocks
        .iter()
        .zip(rows)
        .map(|(s, &r)| usize::from(s.width) * usize::from(r))
        .sum();
    let mut out = Vec::with_capacity(total);
    let mut at = 0;
    for (s, &r) in h.blocks.iter().zip(rows) {
        let (w, used) = (usize::from(s.width), usize::from(r) * usize::from(s.width));
        out.extend_from_slice(&cells[at..at + used]);
        at += w * usize::from(s.max);
    }
    out
}

pub(super) fn unpack_cells(h: &Header, rows: &[u16], packed: &[i32], dst: &mut [i32]) {
    let (mut src, mut at) = (0, 0);
    for (s, &r) in h.blocks.iter().zip(rows) {
        let (w, used) = (usize::from(s.width), usize::from(r) * usize::from(s.width));
        dst[at..at + used].copy_from_slice(&packed[src..src + used]);
        src += used;
        at += w * usize::from(s.max);
    }
}
