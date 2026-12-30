//! Saga chapter abilities (CR 715.2b): "when one or more lore counters are
//! put onto this Saga, if its lore count was below N and became at least N".
//!
//! The entry is keyed on `AddCounters` of the lore kind (`trig_index`), so
//! other counter kinds never reach here. The test reads the lore count after
//! the batch (phase 4 sees the written store, 08 "Observe") and derives the
//! count before it from the row's amount; that holds because a batch carries
//! at most one lore row per object ([`one_lore_row_each`]).

use super::super::{Seen, TrigError, slot_of};
use gx_prog::spell::{MAX_TRIGGERS, Trigger};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};
use gx_view::sba_cand::{counter, counters_in};

/// The chapter number of the trigger row of `(card, face)` whose routine is
/// `routine`, 0 when it is not a chapter ability.
pub(crate) fn number_of(prog: &dyn Program, card: u16, face: u8, routine: u16) -> u8 {
    (0..MAX_TRIGGERS)
        .find(|&k| {
            prog.trigger(card, face, k)
                .is_some_and(|r| r.effect.routine == routine)
        })
        .map_or(0, |k| prog.trigger_chapter(card, face, k))
}

/// CR 715.2b: whether the lore `AddCounters` row at `at` fires chapter row
/// `t` of the Saga `e.source`: onto this Saga itself, the count below the
/// chapter's number before the row and at least it after (exactly it, on the
/// turn a Saga with read ahead entered, CR 702.155a).
#[cold]
#[inline(never)]
pub(super) fn fires<G: EmitStore + Source + ?Sized, D: Buffer + ?Sized>(
    g: &mut G,
    d: &D,
    prog: &dyn Program,
    t: &Trigger<'_>,
    e: &TrigEntry,
    at: &Seen<'_>,
) -> bool {
    // Engine point (CR 107.15a): a chapter row hears lore counters put onto
    // any Saga, not only its own.
    if at.subject != e.source && !gx_state::mutant::on("chapter-hears-any-saga") {
        return false;
    }
    let Some(si) = slot_of(g, e.source) else {
        return false;
    };
    let r = g.regions();
    let patches = &*r.patches;
    let Some(slot) = r.slots.get(si) else {
        return false;
    };
    let v = d.view();
    // CR 707.2, 702.140e: a copy has the copied face's chapters, a merged permanent every component's.
    let faces = chars::ability_faces(
        prog,
        (chars::copies(v.ce_orders), patches),
        slot,
        v.chars,
        si,
    );
    if gx_state::mutant::on("creature-saga-no-chapters")
        && chars::get(&v, si)
            .is_some_and(|c| chars::types(&c) & gx_view::trig_index::TYPE_CREATURE != 0)
    {
        return false;
    }
    let n = faces
        .map(|(card, face)| number_of(prog, card, face, t.effect.routine))
        .find(|&n| n != 0)
        .map_or(0, u32::from);
    let after = counters_in(r.counter_spill, slot, counter::LORE);
    // CR 702.155a: the turn a Saga with read ahead entered, a chapter ability
    // triggers only if it has exactly that many lore counters.
    if crate::chosen::read_ahead_of(r.links, r.links_free, e.source).is_some() {
        return n != 0 && after == n;
    }
    // Engine point (CR 107.15a): the count before is taken as one below the
    // count after, whatever number of counters the batch put on.
    let put = if gx_state::mutant::on("chapter-before-assumes-one-counter") {
        1
    } else {
        at.ev.c() >> 8
    };
    let before = after.saturating_sub(put);
    if gx_state::mutant::on("chapter-exact-count") {
        return n != 0 && after == n;
    }
    if gx_state::mutant::on("chapter-ignores-count-before") {
        return n != 0 && n <= after;
    }
    n != 0 && before < n && n <= after
}

/// Whether `ev` is an add or remove of lore counters on an object.
fn lore_row(ev: &Event) -> Option<u32> {
    let kind = matches!(ev.event_kind(), Some(K::AddCounters | K::RemoveCounters));
    // An object row names it in `a` (and the seat that puts or removes them).
    (kind && ev.a != 0 && (ev.c() & 0xff) as u8 == counter::LORE).then_some(ev.a)
}

/// One lore row per object per batch (CR 715.2b, 122.6): two rows naming one
/// object are a counted capacity stall, never a trigger fired twice. Runs
/// only for a program that serves Sagas.
#[cold]
#[inline(never)]
pub(crate) fn one_lore_row_each(rows: &[Event]) -> Result<(), TrigError> {
    for (i, ev) in rows.iter().enumerate() {
        let Some(a) = lore_row(ev) else { continue };
        if rows.iter().skip(i + 1).any(|o| lore_row(o) == Some(a)) {
            return Err(TrigError::Full);
        }
    }
    Ok(())
}
