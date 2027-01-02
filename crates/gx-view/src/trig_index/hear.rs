//! `gx-view::trig_index::hear`: the no-listener answer read without a
//! refresh (03 "No listener"; audit W6-6).

use super::rebuild::own_discard;
use super::{ID, OWED, SLOT_INPUTS, has_defs, read};
use crate::derive::{self, Buffer, Program, Source};
use gx_state::event::facet;
use gx_state::zone;

/// The kinds a read of the index could show without a refresh (a superset;
/// 03 "No listener"), or `None` when only a refresh can tell: built, no
/// delayed record moved since, and no slot the dirty summary or the owed
/// set names is now a battlefield card with a triggered ability, or a spell
/// with a row of its own ([`super::stack_rows`]: cast, countered) (the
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
        let (bf, st) = (zone::battlefield(f.n), zone::stack(f.n));
        f.slots.get(si).is_some_and(|s| {
            (s.zone == bf && (copies || has_defs(prog, (s.card, s.face))))
                || (s.zone == st && stack_source(prog, s))
                || (s.zone < bf && s.zone % 3 == 2 && yard_source(prog, s))
                || (s.zone == zone::command(f.n) && command_source(prog, s))
                || (s.zone == zone::exile(f.n) && exile_source(prog, s))
        })
    });
    // Defer `read` (layout validation) until the index is actually usable.
    (new == Some(false))
        .then(|| read(&*d).ok().map(|r| r.kinds()))
        .flatten()
}

/// Whether graveyard slot `s` may list a trigger that works there (CR
/// 113.6b): a card newly put into a graveyard is a new source.
#[cold]
#[inline(never)]
pub(super) fn yard_source(
    prog: &dyn Program,
    s: &gx_state::store::d01_store_identity_zones::Slot,
) -> bool {
    prog.has_graveyard_triggers()
        && (0..gx_prog::spell::MAX_TRIGGERS)
            .map_while(|k| prog.trigger(s.card, s.face, k).map(|_| k))
            .any(|k| prog.trigger_zone(s.card, s.face, k) == 2)
}

/// Whether command-zone slot `s` may list a trigger that works there (CR
/// 113.6b, 903.6): a card newly put into the command zone is a new source.
#[cold]
#[inline(never)]
pub(super) fn command_source(
    prog: &dyn Program,
    s: &gx_state::store::d01_store_identity_zones::Slot,
) -> bool {
    prog.has_command_triggers()
        && (0..gx_prog::spell::MAX_TRIGGERS)
            .map_while(|k| prog.trigger(s.card, s.face, k).map(|_| k))
            .any(|k| prog.trigger_zone(s.card, s.face, k) >= 4)
}

/// Whether some card may have a trigger that works in exile (CR 113.6b): one with suspend (CR 702.62a) or
/// plot (CR 702.170a), one that says so, or one on its own discard.
pub(super) fn lists_exile(prog: &dyn Program) -> bool {
    prog.has_suspend() || prog.has_plot() || prog.has_graveyard_triggers()
}

/// Whether exile slot `s` may list a trigger that works there (CR 113.6b,
/// 702.62), or one on its own discard that a replacement effect sent here (CR
/// 702.29c, 701.9c): a face-up card newly exiled is a new source.
#[cold]
#[inline(never)]
pub(super) fn exile_source(
    prog: &dyn Program,
    s: &gx_state::store::d01_store_identity_zones::Slot,
) -> bool {
    lists_exile(prog)
        && s.status & gx_state::zone::status::FACE_DOWN == 0
        && (0..gx_prog::spell::MAX_TRIGGERS)
            .map_while(|k| prog.trigger(s.card, s.face, k).map(|_| k))
            .any(|k| {
                prog.trigger_zone(s.card, s.face, k) == 6
                    || prog
                        .trigger(s.card, s.face, k)
                        .is_some_and(|t| own_discard(&t))
            })
}

/// Whether stack slot `s` may list a row of its own (CR 113.6c, 603.10e): a
/// spell, not an ability, whose printed face has an own-cast or
/// own-countered row. Engine point (CR 113.6c): a newly cast spell is never
/// a new source, so a stale index misses its cast row.
#[cold]
#[inline(never)]
fn stack_source(prog: &dyn Program, s: &gx_state::store::d01_store_identity_zones::Slot) -> bool {
    !gx_state::mutant::on("cast-spell-not-a-new-source")
        && s.stack_source == 0
        && prog.features().triggers
        && super::stack_rows::rows(prog, (s.card, s.face))
            .next()
            .is_some()
}
