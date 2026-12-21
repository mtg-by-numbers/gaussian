//! Compact fixed-size transposition table for [`crate::pvs`].
//!
//! Design: [14-speed-alloc.md](../../../../docs/hld/14-speed-alloc.md); module
//! map row in [00-overview](../../../../docs/hld/00-overview.md#module-map).

use gx_core::control::Decision;
use gx_core::control::loops::fingerprint;
use gx_prog::spell::tally::Clamp;

use crate::determinise::St;

use super::{SCORE_INF, SCORE_MATE_THRESH};

pub const DEFAULT_TT_ENTRIES: u32 = 16_384;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum Bound {
    #[default]
    Exact = 0,
    Lower = 1,
    Upper = 2,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TtEntry {
    pub key: u64,
    pub epoch: u32,
    pub score: i16,
    pub best_move: u16,
    pub depth: u8,
    pub bound: Bound,
}

pub struct PvsTt {
    entries: Box<[TtEntry]>,
    mask: usize,
    epoch: u32,
}

impl PvsTt {
    pub fn new(entries: u32) -> Self {
        let cap = entries.max(64).next_power_of_two() as usize;
        Self {
            entries: vec![TtEntry::default(); cap].into_boxed_slice(),
            mask: cap - 1,
            epoch: 1,
        }
    }
    pub fn clear(&mut self) {
        self.epoch = self.epoch.wrapping_add(1);
        if self.epoch == 0 {
            self.entries.fill(TtEntry::default());
            self.epoch = 1;
        }
    }
    #[inline]
    pub fn probe(&self, key: u64) -> Option<TtEntry> {
        let e = self.entries[(key as usize) & self.mask];
        (e.epoch == self.epoch && e.key == key).then_some(e)
    }
    #[inline]
    pub fn store(&mut self, key: u64, depth: u8, score: i32, bound: Bound, best_move: u16) {
        let s = &mut self.entries[(key as usize) & self.mask];
        let live = s.epoch == self.epoch;
        if !(live && s.key == key && s.depth > depth && bound != Bound::Exact)
            && (!live || s.key == key || depth >= s.depth)
        {
            let score = score.clamp(-SCORE_INF, SCORE_INF) as i16;
            *s = TtEntry {
                key,
                epoch: self.epoch,
                score,
                best_move,
                depth,
                bound,
            };
        }
    }
}

#[inline]
pub fn adjust_mate(s: i32, d: i32) -> i32 {
    if s >= SCORE_MATE_THRESH {
        s + d
    } else if s <= -SCORE_MATE_THRESH {
        s - d
    } else {
        s
    }
}

pub fn position_key(g: &mut St, dec: &Decision) -> u64 {
    let dw = (u64::from(dec.answerer) << 56)
        | (u64::from(dec.kind as u8) << 48)
        | (u64::from(dec.topic as u8) << 40)
        | (u64::from(dec.frame) << 16)
        | u64::from(dec.count);
    let h = fingerprint(g, &Clamp::MASKED) ^ dw.wrapping_mul(0x9e37_79b9_7f4a_7c15);
    let h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb)
}
