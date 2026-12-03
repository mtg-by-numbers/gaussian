//! Per-member passes of a `chars` refresh: seeding the walk buffer from R and
//! `ce` sources ([`seed_walk`]), and layer 7c's +1/+1 and -1/-1 counters
//! ([`counter_pt_pass`], [`Walk::counter_pt`]).
//!
//! Design: [06-layers.md](../../../../docs/hld/06-layers.md) ("The walk over R",
//! "Incremental behaviour").

use super::{Walk, base, entry_at};
use crate::ce;
use crate::derive::{self, Facts, Refresh};
use gx_state::store::d06_layers::ChEntry;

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
/// (`seed_walk`, `keyword_counters`, `counter_pt`); compiled only under
/// `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub(super) fn bump_words_visited(n: usize) {
    word_probe::add(n);
}

/// Total slot-set words visited by `seed_walk`, `keyword_counters` and
/// `counter_pt` since process start; compiled only under
/// `cfg(debug_assertions)` for tests.
#[cfg(debug_assertions)]
pub fn words_visited() -> usize {
    word_probe::get()
}

/// Fills the walk before layer 1: layer 0 ([`base`]) for every slot in R,
/// and the committed entry for each `ce` entry's source outside R. The walk
/// reads a slot outside R only as a source (`live`, `effect_controller`):
/// `scoped`, `apply` and `commit` touch members of R alone. So a one-slot R
/// costs one slot plus the sources, not S (06 "Incremental behaviour").
/// Returns |R|.
pub(super) fn seed_walk(
    r: &mut Refresh<'_, '_, '_>,
    n_entries: usize,
    r_words: usize,
    hi: usize,
) -> u32 {
    let mut count = 0;
    let set = r.work.sets.get(..r_words).unwrap_or(&[]);
    #[cfg(debug_assertions)]
    bump_words_visited(set.len());
    for si in derive::members(set) {
        count += 1;
        if let Some(x) = r.work.walk.get_mut(si) {
            *x = base(r.facts, r.prog, si);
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

/// Layer 7c's counters (CR 613.4c, 122.1a; F16): each +1/+1 counter adds 1 to
/// power and toughness and each -1/-1 counter subtracts 1, for every member of
/// `set` (bounded by `high().div_ceil(32)`), before 7d switches.
pub(super) fn counter_pt_pass(f: &Facts<'_>, walk: &mut [ChEntry], set: &[u32]) {
    use crate::sba_cand::{counter, counters_of};
    #[cfg(debug_assertions)]
    bump_words_visited(set.len());
    for si in derive::members(set) {
        let (Some(s), Some(x)) = (f.slots.get(si), walk.get_mut(si)) else {
            continue;
        };
        // No inline cell and no spill chain: no counter at all, so no
        // lookup (`counters_of` would find 0 for both kinds).
        if s.counters_0 | s.counters_1 | s.counters_2 == 0 && s.spill == gx_state::zone::END {
            continue;
        }
        let d = i64::from(counters_of(f, s, counter::PLUS_ONE))
            - i64::from(counters_of(f, s, counter::MINUS_ONE));
        if d == 0 {
            continue;
        }
        let add =
            |v: i16| (i64::from(v) + d).clamp(i64::from(i16::MIN), i64::from(i16::MAX)) as i16;
        x.power = add(x.power);
        x.toughness = add(x.toughness);
    }
}

impl Walk<'_, '_> {
    pub(super) fn counter_pt(&mut self) {
        let set = self.sets.get(..self.words).unwrap_or(&[]);
        counter_pt_pass(self.f, self.walk, set);
    }
}
