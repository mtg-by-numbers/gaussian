//! Per-member passes of a `chars` refresh: seeding the walk buffer from R and
//! `ce` sources ([`seed_walk`]), and layer 7c's +1/+1 and -1/-1 counters
//! ([`counter_pt_pass`], [`Walk::counter_pt`]).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("The walk over R",
//! "Incremental behaviour").

use super::{ID, Walk, base, entry_at};
use crate::ce;
use crate::derive::{self, DeriveError, Facts, Refresh};
use gx_state::store::d06_layers::ChEntry;

/// Multi-member dynamic multi-part effects backed by `Scratch::walk_members[1..64]`.
pub(super) const FIXED_SETS: usize = 63;

/// Single-slot or empty dynamic multi-part effects stored inline on `Walk`
/// without consuming a `Scratch::walk_members` bitset (`n8::S / 4 = 320`: the
/// most multi-part effects that can fit in `ce_entries` at the largest layout).
const FIXED_SMALL: usize = gx_state::store::n8::S / 4;

/// Sentinel slot value in [`FixedSets::small`] for an empty fixed member set.
const EMPTY_SLOT: u16 = u16::MAX;

/// A started dynamic multi-part effect's fixed member set (CR 613.6).
#[derive(Clone, Copy)]
pub(super) enum Fixed {
    /// Zero members in R when the effect started.
    Empty,
    /// Exactly one slot in R when the effect started.
    One(u16),
    /// Two or more slots, stored in `Walk.sets` at index `k` (`1..=FIXED_SETS`).
    Set(usize),
}

/// Two-tier fixed-member storage for started dynamic-scope multi-part effects:
/// 0/1-member effects stay in the lazily-initialized `small` tier; only
/// effects reaching 2+ objects consume a `Scratch::walk_members` bitset.
pub(super) struct FixedSets {
    sets: [u16; FIXED_SETS],
    nsets: usize,
    small: Option<[(u16, u16); FIXED_SMALL]>,
    nsmall: usize,
}

impl FixedSets {
    pub(super) const fn new() -> Self {
        Self {
            sets: [0; FIXED_SETS],
            nsets: 0,
            small: None,
            nsmall: 0,
        }
    }

    pub(super) fn get(&self, effect: u16) -> Option<Fixed> {
        if self.nsmall != 0
            && let Some(arr) = self.small.as_ref()
            && let Some(&(_, slot)) = arr.get(..self.nsmall)?.iter().find(|&&(e, _)| e == effect)
        {
            return Some(if slot == EMPTY_SLOT {
                Fixed::Empty
            } else {
                Fixed::One(slot)
            });
        }
        self.sets
            .get(..self.nsets)?
            .iter()
            .position(|&x| x == effect)
            .map(|i| Fixed::Set(i + 1))
    }

    pub(super) fn record(
        &mut self,
        effect: u16,
        mem: &[u32],
        sets: &mut [u32],
        stride: usize,
        words: usize,
    ) -> Result<(), DeriveError> {
        let mut first = None;
        let mut multi = false;
        for si in derive::members(mem) {
            if first.is_none() {
                first = Some(si);
            } else {
                multi = true;
                break;
            }
        }
        if !multi {
            let slot = first.map_or(EMPTY_SLOT, |s| s as u16);
            let arr = self.small.get_or_insert([(0, 0); FIXED_SMALL]);
            let Some(dst) = arr.get_mut(self.nsmall) else {
                return Err(DeriveError::Capacity(ID));
            };
            *dst = (effect, slot);
            self.nsmall += 1;
            return Ok(());
        }
        if self.nsets >= FIXED_SETS {
            return Err(DeriveError::Capacity(ID));
        }
        let k = self.nsets + 1;
        let dst = sets
            .get_mut(k * stride..k * stride + words)
            .ok_or(DeriveError::Mismatch)?;
        dst.copy_from_slice(mem);
        if let Some(slot) = self.sets.get_mut(self.nsets) {
            *slot = effect;
        }
        self.nsets += 1;
        Ok(())
    }
}

#[cfg(debug_assertions)]
mod word_probe {
    use core::sync::atomic::{AtomicUsize, Ordering};

    static WORDS: AtomicUsize = AtomicUsize::new(0);

    pub(super) fn add(n: usize) {
        WORDS.fetch_add(n, Ordering::Relaxed);
    }

    pub(super) fn get() -> usize {
        WORDS.load(Ordering::Relaxed)
    }
}

/// Records `n` slot-set words visited by a `chars` member pass
/// (`seed_walk`, `keyword_counters`, `counter_pt`) or by the seed's
/// whole-segment fallback for a counted reach it cannot decide before the
/// walk (`seed::counted_segment`); compiled only under
/// `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub(super) fn bump_words_visited(n: usize) {
    word_probe::add(n);
}

/// Total slot-set words visited by `seed_walk`, `keyword_counters`,
/// `counter_pt` and the counted reach's whole-segment fallback since process
/// start; compiled only under `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn words_visited() -> usize {
    word_probe::get()
}

/// Fills the walk before layer 1: layer 0 ([`base`]) for every slot in R,
/// and the committed entry for each `ce` entry's source outside R. The walk
/// reads a slot outside R only as a source (`live`, `effect_controller`):
/// `scoped`, `apply` and `commit` touch members of R alone. So a one-slot R
/// costs one slot plus the sources, not S (06 "Incremental behaviour"). With
/// a live counted size (`counted`), the count reads every battlefield and
/// graveyard slot, so those outside R get their committed entry too: no dirty
/// input moved them, so it is what a fresh walk would give them (CR 604.3).
/// Returns |R|.
pub(super) fn seed_walk(
    r: &mut Refresh<'_, '_, '_>,
    n_entries: usize,
    r_words: usize,
    hi: usize,
    counted: bool,
) -> u32 {
    let mut count = 0;
    let set = r.work.sets.get(..r_words).unwrap_or(&[]);
    #[cfg(debug_assertions)]
    bump_words_visited(set.len());
    let sizes = base::sizes_live(r.facts, r.prog);
    for si in derive::members(set) {
        count += 1;
        if let Some(x) = r.work.walk.get_mut(si) {
            *x = base::base(r.facts, r.prog, si, sizes);
        }
    }
    if counted {
        let f = r.facts;
        let field = gx_state::zone::battlefield(f.n);
        for &si in gx_state::zone::segment(f.order, f.zones, f.index, field) {
            committed_outside_r(r.work.walk, r.parts.chars, set, hi, usize::from(si));
        }
        for seat in 0..f.n {
            let gy = gx_state::zone::graveyard(seat);
            for &si in gx_state::zone::segment(f.order, f.zones, f.index, gy) {
                committed_outside_r(r.work.walk, r.parts.chars, set, hi, usize::from(si));
            }
        }
    }
    for i in 0..n_entries {
        let src = ce::src_at(r.parts.ce_entries, i) as u16 as usize;
        if src < hi
            && !derive::has(set, src)
            && let Some(x) = r.work.walk.get_mut(src)
        {
            *x = entry_at(r.parts.chars, src);
        }
    }
    count
}

/// Gives a slot outside R its committed entry in the walk, so a counted
/// size's `count` reads it without a walk (`count`, `count_yards`,
/// `count_over` keep reading `walk`).
#[inline]
fn committed_outside_r(walk: &mut [ChEntry], chars: &[u8], set: &[u32], hi: usize, si: usize) {
    if si < hi
        && !derive::has(set, si)
        && let Some(x) = walk.get_mut(si)
    {
        *x = entry_at(chars, si);
    }
}

/// Layer 7c's counters (CR 613.4c, 122.1a; F16): applies every P/T counter
/// (`+1/+1`, `-1/-1`, and other `±P/±T` kinds via [`counter::pt_delta`]) for
/// every member of `set` (bounded by `high().div_ceil(32)`), before 7d switches.
pub(super) fn counter_pt_pass(f: &Facts<'_>, walk: &mut [ChEntry], set: &[u32]) {
    use crate::sba_cand::counter;
    #[cfg(debug_assertions)]
    bump_words_visited(set.len());
    let pool = f.counter_spill;
    for si in derive::members(set) {
        let (Some(s), Some(x)) = (f.slots.get(si), walk.get_mut(si)) else {
            continue;
        };
        // No inline cell and no spill chain, or a stack ability (CR 122.1):
        // no P/T counters to apply.
        if s.stack_source != 0
            || (s.counters_0 | s.counters_1 | s.counters_2 == 0 && s.spill == gx_state::zone::END)
        {
            continue;
        }
        let (mut dp, mut dt) = (0i64, 0i64);
        let mut add_cell = |cell: u32| {
            let n = i64::from(cell >> 8);
            if n != 0
                && let Some((p, t)) = counter::pt_delta(cell as u8)
            {
                dp += i64::from(p) * n;
                dt += i64::from(t) * n;
            }
        };
        for c in [s.counters_0, s.counters_1, s.counters_2] {
            add_cell(c);
        }
        let mut cell = s.spill;
        for _ in 0..pool.len() {
            let Some(c) = pool.get(usize::from(cell)) else {
                break;
            };
            add_cell(c.cell);
            cell = c.next;
        }
        if dp == 0 && dt == 0 {
            continue;
        }
        let add = |v: i16, d: i64| {
            (i64::from(v) + d).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16
        };
        x.power = add(x.power, dp);
        x.toughness = add(x.toughness, dt);
    }
}

impl Walk<'_, '_> {
    pub(super) fn counter_pt(&mut self) {
        let set = self.sets.get(..self.words).unwrap_or(&[]);
        counter_pt_pass(self.f, self.walk, set);
    }
}
