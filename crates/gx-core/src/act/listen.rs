//! The no-listener tests of `act` (03 "No listener"; P6): whether no
//! replacement or trigger entry can hear a batch, known from the indexes as
//! they stand, without a refresh.

use gx_state::event::Event;
use gx_state::event::emit::kind_of;
use gx_view::derive::{Buffer, Source, ViewId};

/// Whether no replacement entry can hear `rows`, known without a refresh:
/// no row writes a facet a listener or combatant reads ([`Event::may_write`]
/// is empty or `SEAT_MARKS`, which only `sba_cand` reads, so a batch of casts
/// or of the state-based pass's bookkeeping qualifies, and one that moves
/// permanents, damages or changes a step does not, and pays one test), and
/// [`gx_view::repl_index::may_hear`] holds none of their kinds. `false`
/// means only "ask the index".
pub(super) fn unlistened<G: Source + ?Sized, D: Buffer + ?Sized>(
    g: &G,
    d: &mut D,
    prog: &dyn gx_view::derive::Program,
    rows: &[Event],
) -> bool {
    if rows
        .iter()
        .any(|e| e.may_write() & !gx_state::event::facet::SEAT_MARKS != 0)
    {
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

/// Slot facets `chars` refreshes by a status patch alone, never a walk (no
/// layer, `ce` filter or other slot reads them; gx-view `chars::patch`'s
/// `STATUS_ONLY`), unless `ce` says a static reads them (`STATUS_SCOPE`).
const STATUS: gx_state::event::facet::FacetSet = gx_state::event::facet::TAPPED
    | gx_state::event::facet::COMBAT
    | gx_state::event::facet::CONTROL_SINCE
    | gx_state::event::facet::STACK;

/// Whether phase 4 matches nothing with no pull (03 "No listener"; owner
/// decision 12-05): a pull now would leave `trig_index`'s bytes as phase 2
/// pulled them, and their kind mask holds no row's kind.
///
/// `fresh`: phase 2's pull left the index and its closure (`ce`, `chars`)
/// fresh by the mask, so no dynamic static condition is live; nothing but
/// the rows has been written since (the caller's test: no LKI snapshot, no
/// phase-2 match pended, no ascend grant). Then if no row writes a facet of
/// the closure outside [`STATUS`] and `ce` (still fresh: it reads none of
/// them) has no status-scoped static, a refresh finds `ce` unchanged, patches
/// the status of each written `chars` slot (no ability, grant or copy field
/// moves, so no slot is owed to the index) and the index refresh is quiet:
/// no delayed record moved and no slot input is dirty or owed. `collect`
/// would then see the same kind mask and find no candidate for any row.
pub(super) fn after_unheard<D: Buffer + ?Sized>(d: &D, rows: &[Event], fresh: bool) -> bool {
    if !fresh
        || rows
            .iter()
            .any(|e| e.may_write() & TRIG_READS & !STATUS != 0)
    {
        return false;
    }
    if gx_view::ce::status_scoped(&d.view()) {
        return false;
    }
    let Ok(idx) = gx_view::trig_index::read(d) else {
        return false;
    };
    let kinds = idx.kinds();
    rows.iter()
        .all(|e| kind_of(e.kind).is_none_or(|k| kinds & k.mask() == 0))
}
