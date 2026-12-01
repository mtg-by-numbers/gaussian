//! `gx-view::trig_index::hear`: the no-listener answer read without a
//! refresh (03 "No listener"; audit W6-6).

use super::{ID, OWED, SLOT_INPUTS, has_defs, read};
use crate::derive::{self, Buffer, Program, Source};
use gx_state::event::facet;
use gx_state::zone;

/// The kinds a read of the index could show without a refresh (a superset;
/// 03 "No listener"), or `None` when only a refresh can tell: built, no
/// delayed record moved since, and no slot the dirty summary or the owed
/// set names is now a battlefield card with a triggered ability (the
/// `chars` tests only remove sources, so they are skipped). The last
/// build's kind mask then holds every entry a refresh would write. Costs a
/// walk over the dirty summary, nothing on a fresh index; pulls nothing.
pub fn may_hear<G, D>(g: &G, d: &mut D, prog: &dyn Program) -> Option<u128>
where
    G: Source + ?Sized,
    D: Buffer + ?Sized,
{
    if derive::fresh_by_mask(&*d, ID) {
        return read(&*d).ok().map(|r| r.kinds());
    }
    let parts = d.parts();
    // With a copy effect every battlefield slot may be a source: `chars` may be stale (CR 707.2).
    let (dr, copies) = (parts.dr, crate::chars::copies(parts.ce_orders));
    if dr.view_generation(ID as usize) == 0
        || dr.view_generation(derive::TRIG_SEEN) != derive::seen_sum(&dr, facet::DELAYED)
    {
        return None;
    }
    let mut facts = None;
    let new = derive::owed_within(&dr, SLOT_INPUTS, OWED, |si| {
        let f = facts.get_or_insert_with(|| g.facts());
        let bf = zone::battlefield(f.n);
        f.slots
            .get(si)
            .is_some_and(|s| s.zone == bf && (copies || has_defs(prog, (s.card, s.face))))
    });
    // Defer `read` (layout validation) until the index is actually usable.
    (new == Some(false))
        .then(|| read(&*d).ok().map(|r| r.kinds()))
        .flatten()
}
