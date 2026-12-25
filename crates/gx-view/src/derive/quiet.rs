//! The quiet-refresh words and tests `ce`, `trig_index` and `repl_index`
//! share (03 "Incremental behaviour": the record-write count and the seen
//! words).
//!
//! **Quiet refreshes.** A stale `ce`, `trig_index` or `repl_index` first
//! asks whether its rebuild would write the bytes it holds: its store-wide
//! inputs did not move (its seen word equals [`seen_sum`] now) and no slot
//! the dirty summary names is, or was at the last build, one of its
//! sources. Then it keeps its region and only re-seals; a game with no
//! statics, triggered or replacement abilities pays a walk over the dirty
//! summary, not over S. The dirty bits a stale `ce` reads are never taken
//! by another view ([`takeable`]), so the summary holds every slot that
//! changed since its last build. `trig_index` and `repl_index` hold nothing
//! back: a take of a bit they read records the slot in their **owed set**
//! (gx-state `DerivedRegions::owed_word`), and their quiet test walks the
//! summary and that set, so `chars` consumes its own dirty bits at once.
//!
//! **Dirty bits** are shared by every view. A refresh takes (clears) a facet's
//! slot (or seat) dirty bits only when every other built, already-built view
//! that reads that facet on slots (or seats) is fresh too, so no reader
//! misses a write (F9). A bit left set is re-tested by its readers at their
//! next refresh, which is harmless.
//!
//! **Inputs** (F6): every view's pull takes the store ([`Source`]), `derived`
//! ([`Buffer`]), the program ([`Program`]) and the caller's `Scratch`
//! ([`Work`], D2). Reads go through [`Buffer::view`], a shared borrow (F7).
//! Views not built yet report [`DeriveError::NotBuilt`]. Nothing here allocates.

use super::COUNT;
use gx_state::event::DerivedRegions;
use gx_state::event::facet::FacetSet;

/// View-generation index of the record-write count gx-state keeps
/// (`emit::CE_RECORDS`): one more per `CeAdd`, `CeEnd` and record restore.
pub const CE_RECORDS: usize = gx_state::event::emit::CE_RECORDS;

/// View-generation index of `ce`'s **seen** word (06 "Incremental
/// behaviour", quiet refresh): [`CE_RECORDS`] when `ce` last built its
/// entries. Equal now, no record or locked set was written since.
pub const CE_SEEN: usize = COUNT + 3;

/// `trig_index`'s seen word (08 "Data", quiet refresh): the `DELAYED`
/// facet's generation at its last build.
pub const TRIG_SEEN: usize = COUNT + 4;

/// `repl_index`'s seen word (07 "Data", quiet refresh): the `SHIELDS`
/// facet's generation at its last build.
pub const REPL_SEEN: usize = COUNT + 5;

/// The sum a view's seen word holds (quiet refresh): the generations of the
/// store-wide facets `f` (inputs with no slot dirty bit). Every term only
/// goes up (D11), so the sum is equal to the stored one exactly when none of
/// them moved. `chars` is not summed: the indexes read one of its bits per
/// slot (`LOST_ALL`), and a `chars` refresh that flips it owes the slot to
/// them ([`crate::chars`]).
pub(crate) fn seen_sum(dr: &DerivedRegions<'_>, f: FacetSet) -> u32 {
    let mut m = f;
    let mut sum = 0u32;
    while m != 0 {
        sum = sum.wrapping_add(dr.generation(m.trailing_zeros() as usize));
        m &= m - 1;
    }
    sum
}

/// [`any_dirty`] for a view with an owed set ([`super::owed_index`]): the
/// slots the summary names, plus the slots owed to `which` (a take by
/// another view cleared their bit, or `chars` changed their abilities),
/// each tested once with `hit`. An owed slot is tested whatever its dirty
/// bits are.
#[inline]
pub(crate) fn any_owed(
    dr: &DerivedRegions<'_>,
    f: FacetSet,
    which: usize,
    mut hit: impl FnMut(usize) -> bool,
) -> bool {
    let words = dr.slot_words();
    let summary_words = dr.marks.as_chunks::<8>().0;
    let owed_words = if which < gx_state::event::emit::OWED_VIEWS {
        let owed_at = (2 + which) * (dr.s / 8);
        dr.marks.get(owed_at..).unwrap_or(&[]).as_chunks::<8>().0
    } else {
        &[]
    };
    let dirty = dr.dirty.as_chunks::<8>().0;
    for k in 0..words {
        let owed = owed_words.get(k).map_or(0, |w| u64::from_le_bytes(*w));
        let sw = summary_words.get(k).map_or(0, |w| u64::from_le_bytes(*w));
        let mut m = sw | owed;
        if m == 0 {
            continue;
        }
        while m != 0 {
            let b = m.trailing_zeros();
            m &= m - 1;
            let si = 64 * k + b as usize;
            let matched = (owed >> b) & 1 != 0
                || dirty
                    .get(si)
                    .is_some_and(|w| u64::from_le_bytes(*w) & f != 0);
            if matched && hit(si) {
                return true;
            }
        }
    }
    false
}

/// The most slots [`owed_within`] tests before it gives up.
pub(crate) const OWED_BUDGET: u32 = 8;

/// [`any_owed`] for at most [`OWED_BUDGET`] slots: `Some` whether one of
/// them satisfies `hit`, `None` when more are named (the caller refreshes
/// instead, which clears the set). A reader that does not refresh pays a
/// bounded test, never a walk that grows with the slots left dirty.
pub(crate) fn owed_within(
    dr: &DerivedRegions<'_>,
    f: FacetSet,
    which: usize,
    mut hit: impl FnMut(usize) -> bool,
) -> Option<bool> {
    let mut seen = 0;
    let words = dr.slot_words();
    // Hoist mark bitmap and dirty slices once instead of per-word/slot bounds and offset math.
    let summary_words = dr.marks.as_chunks::<8>().0;
    let owed_words = if which < gx_state::event::emit::OWED_VIEWS {
        let owed_at = (2 + which) * (dr.s / 8);
        dr.marks.get(owed_at..).unwrap_or(&[]).as_chunks::<8>().0
    } else {
        &[]
    };
    let dirty = dr.dirty.as_chunks::<8>().0;
    for k in 0..words {
        let owed = owed_words.get(k).map_or(0, |w| u64::from_le_bytes(*w));
        let sw = summary_words.get(k).map_or(0, |w| u64::from_le_bytes(*w));
        let mut m = sw | owed;
        if m == 0 {
            continue;
        }
        while m != 0 {
            let b = m.trailing_zeros();
            m &= m - 1;
            let si = 64 * k + b as usize;
            if (owed >> b) & 1 != 0
                || dirty
                    .get(si)
                    .is_some_and(|w| u64::from_le_bytes(*w) & f != 0)
            {
                seen += 1;
                if seen > OWED_BUDGET {
                    return None;
                }
                if hit(si) {
                    return Some(true);
                }
            }
        }
    }
    Some(false)
}

/// Whether some slot the dirty summary names holds a dirty facet of `f`
/// for which `hit` says yes: a walk over the summary's set bits only, never
/// over S (03 "Incremental behaviour").
#[inline]
pub(crate) fn any_dirty(
    dr: &DerivedRegions<'_>,
    f: FacetSet,
    mut hit: impl FnMut(usize) -> bool,
) -> bool {
    any_dirty_mask(dr, f, |si, _| hit(si))
}

/// [`any_dirty`] passing each matching slot's already-loaded dirty facet mask
/// to `hit`, avoiding a second load per dirty slot.
#[inline]
pub(crate) fn any_dirty_mask(
    dr: &DerivedRegions<'_>,
    f: FacetSet,
    mut hit: impl FnMut(usize, FacetSet) -> bool,
) -> bool {
    let words = dr.slot_words();
    let summary_words = dr.marks.as_chunks::<8>().0;
    let dirty = dr.dirty.as_chunks::<8>().0;
    for k in 0..words {
        let mut m = summary_words.get(k).map_or(0, |w| u64::from_le_bytes(*w));
        if m == 0 {
            continue;
        }
        while m != 0 {
            let si = 64 * k + m.trailing_zeros() as usize;
            m &= m - 1;
            let d = dirty.get(si).map_or(0, |w| u64::from_le_bytes(*w));
            if d & f != 0 && hit(si, d) {
                return true;
            }
        }
    }
    false
}

/// Bit `i` of a word set.
#[inline]
pub(crate) fn has(words: &[u32], i: usize) -> bool {
    words.get(i / 32).is_some_and(|w| w & (1 << (i % 32)) != 0)
}

/// The set bits of a word set, ascending: a walk over R touches its members
/// only, a word at a time, instead of testing every slot.
pub(crate) fn members(words: &[u32]) -> impl Iterator<Item = usize> + '_ {
    words.iter().enumerate().flat_map(|(k, &w)| {
        let mut m = w;
        core::iter::from_fn(move || {
            if m == 0 {
                return None;
            }
            let b = m.trailing_zeros() as usize;
            m &= m - 1;
            Some(32 * k + b)
        })
    })
}

/// Sets bit `i` of a word set.
#[inline]
pub(crate) fn put(words: &mut [u32], i: usize, on: bool) {
    if let Some(w) = words.get_mut(i / 32) {
        if on {
            *w |= 1 << (i % 32);
        } else {
            *w &= !(1 << (i % 32));
        }
    }
}
