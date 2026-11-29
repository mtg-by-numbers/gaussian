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
//! summary, not over S. The dirty bits a stale view reads are never taken
//! by another view ([`takeable`]), so the summary holds every slot that
//! changed since the view's last build.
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

use super::{CHARS_OUT, COUNT};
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
/// facet's generation plus [`CHARS_OUT`] at its last build.
pub const TRIG_SEEN: usize = COUNT + 4;

/// `repl_index`'s seen word (07 "Data", quiet refresh): the `SHIELDS`
/// facet's generation plus [`CHARS_OUT`] at its last build.
pub const REPL_SEEN: usize = COUNT + 5;

/// The sum a view's seen word holds (quiet refresh): the generations of the
/// store-wide facets `f` (inputs with no slot dirty bit) plus [`CHARS_OUT`]
/// when `chars` is read. Every term only goes up (D11), so the sum is equal
/// to the stored one exactly when none of them moved.
pub(crate) fn seen_sum(dr: &DerivedRegions<'_>, f: FacetSet, chars: bool) -> u32 {
    let mut m = f;
    let mut sum = if chars {
        dr.view_generation(CHARS_OUT)
    } else {
        0
    };
    while m != 0 {
        sum = sum.wrapping_add(dr.generation(m.trailing_zeros() as usize));
        m &= m - 1;
    }
    sum
}

/// Whether some slot the dirty summary names holds a dirty facet of `f`
/// for which `hit` says yes: a walk over the summary's set bits only, never
/// over S (03 "Incremental behaviour").
pub(crate) fn any_dirty(
    dr: &DerivedRegions<'_>,
    f: FacetSet,
    mut hit: impl FnMut(usize) -> bool,
) -> bool {
    for k in 0..dr.slot_words() {
        let mut m = dr.summary_word(k);
        while m != 0 {
            let si = 64 * k + m.trailing_zeros() as usize;
            m &= m - 1;
            if dr.dirty_slot(si) & f != 0 && hit(si) {
                return true;
            }
        }
    }
    false
}
