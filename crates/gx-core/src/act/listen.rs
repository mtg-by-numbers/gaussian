//! The no-listener tests of `act` (03 "No listener"; P6): whether no
//! replacement or trigger entry can hear a batch, known from the indexes as
//! they stand, without a refresh.

use gx_state::event::Event;
use gx_state::event::emit::kind_of;
use gx_view::derive::{Buffer, Source, ViewId};

/// Whether no replacement entry can hear `rows`, known without a refresh:
/// no row writes a facet a listener or combatant reads ([`Event::may_write`]
/// is empty, so a batch of casts qualifies, and one that moves permanents,
/// damages or changes a step does not, and pays one test), and
/// [`gx_view::repl_index::may_hear`] holds none of their kinds. `false`
/// means only "ask the index".
pub(super) fn unlistened<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &mut D,
    prog: &dyn gx_view::derive::Program,
    rows: &[Event],
) -> bool {
    if rows.iter().any(|e| e.may_write() != 0) {
        return false;
    }
    gx_view::repl_index::may_hear(g, d, prog).is_some_and(|k| {
        rows.iter()
            .all(|e| kind_of(e.kind).is_none_or(|e| k & e.mask() == 0))
    })
}

/// Store facets `trig_index` reads through its closure (`ce`, `chars`, the
/// index itself): an event that writes none of them leaves a fresh index
/// fresh (06 "Incremental behaviour").
const TRIG_READS: gx_state::event::facet::FacetSet =
    ViewId::Ce.spec().inputs() | ViewId::Chars.spec().inputs() | ViewId::TrigIndex.spec().inputs();

// The closure `TRIG_READS` names is the whole of `trig_index`'s (D4 order).
const _: () = assert!(
    gx_view::derive::closure(ViewId::TrigIndex)
        == ViewId::Ce.bit() | ViewId::Chars.bit() | ViewId::TrigIndex.bit()
);

/// Whether no trigger entry can hear `rows` (03 "Event batches", "No
/// listener"; P6): `trig_index` is fresh, so its kind mask is the pre-batch
/// one, no row's kind is in it (phase 2 matches nothing), and no row writes
/// a facet the index reads, so after phase 3 it is still fresh with the same
/// mask (phase 4 matches nothing). Replacements were settled in phase 1.
pub(super) fn unheard<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &mut D,
    prog: &dyn gx_view::derive::Program,
    rows: &[Event],
) -> bool {
    if rows.iter().any(|e| e.may_write() & TRIG_READS != 0) {
        return false;
    }
    let Some(kinds) = gx_view::trig_index::may_hear(g, d, prog) else {
        return false;
    };
    rows.iter()
        .all(|e| kind_of(e.kind).is_some_and(|k| kinds & k.mask() == 0))
}
