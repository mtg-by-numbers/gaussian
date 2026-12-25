//! The last-removal row (CR 603.2, 122.1, 702.63a): "when the last time
//! counter is removed from this permanent". The entry hears `RemoveCounters`
//! of the time kind (`gx_view::trig_index`; a counters row is the only entry
//! on that event). It fires for the removal that leaves the object with no
//! counter of the kind, whatever removed it; an object that leaves the
//! battlefield with counters on it is never a removal. The store is already
//! written when the observe step runs (08 "Observe"), so the count left is
//! read from it. A removal row with a mode code hears every removal of its
//! kind (CR 122.6), and each counter when it says so (CR 603.2c); the seat a
//! removal row names is the player who removed them, none for damage or a
//! state-based action.

use super::{Match, Matches, TrigError, slot_of};
use gx_prog::spell::On;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::derive::{Program, Source};
use gx_view::sba_cand::{counter, counters_in};
use gx_view::trig_index::{ABILITY_RECORD, filter, removal_each, removal_mode};

/// The most occurrences one removal row is for a row that hears each counter
/// (CR 603.2c): more counters at once trigger it this many times (pending
/// rows are 40 a seat, 01 "Bookkeeping worst cases").
pub const EACH_MAX: u32 = 16;

/// Whether a counters row of kind `qualifier` hears `ev`: the counter kind it
/// names matches (never a step id, CR 122.1a), and a removal is one that
/// leaves its object none (CR 702.63a); an entry of no kind, or one `every`
/// says hears any number, hears every removal (CR 122.6). Any other event passes.
pub(super) fn heard<G: EmitStore + ?Sized>(
    g: &mut G,
    ev: &Event,
    qualifier: u8,
    every: impl FnOnce() -> bool,
) -> bool {
    let kind = gx_state::event::emit::kind_of(ev.kind);
    if !matches!(kind, Some(K::AddCounters | K::RemoveCounters)) {
        return true;
    }
    if qualifier != 0 && ev.c() & 0xff != u32::from(qualifier) {
        return false;
    }
    kind != Some(K::RemoveCounters) || qualifier == 0 || every() || leaves_none(g, ev)
}

/// The removal row program entry `e` is, by its `this` byte: `None` for any
/// other entry.
fn removal_row(prog: &dyn Program, e: &TrigEntry) -> Option<u8> {
    if e.subject_filter & filter::PROGRAM == 0 {
        return None;
    }
    let t = prog.trigger_by_routine(e.ability & !ABILITY_RECORD)?;
    (t.on == On::Enter).then_some(t.this)
}

/// Whether `ev` takes counters off an object and entry `e` hears "one or more" of them: what one
/// event takes off is one occurrence (CR 603.2c). Engine point: each removal is its own.
#[inline(always)]
pub(super) fn one_or_more(prog: &dyn Program, e: &TrigEntry, ev: &Event) -> bool {
    ev.kind == K::RemoveCounters as u8
        && ev.a != 0
        && removal_row(prog, e).is_some_and(|this| !removal_each(this))
        && !(gx_state::mutant::LIVE && gx_state::mutant::on("removals-at-once-trigger-each"))
}

/// Whether entry `e` hears a removal of any number, not only the last one.
pub(super) fn every(prog: &dyn Program, e: &TrigEntry) -> bool {
    removal_row(prog, e).is_some_and(|this| removal_mode(this) != 0)
}

/// Pushes match `m` of entry `e`, then again for each more counter the
/// removal row `ev` took off when `e` hears each (CR 603.2c: each counter
/// removed is an occurrence of its own), at most [`EACH_MAX`] in all. Any
/// other event pays one byte compare.
#[inline(always)]
pub(super) fn push_each(
    prog: &dyn Program,
    e: &TrigEntry,
    ev: &Event,
    m: Match,
    out: &mut Matches,
) -> Result<(), TrigError> {
    out.push(m)?;
    if ev.kind != K::RemoveCounters as u8 {
        return Ok(());
    }
    each_again_cold(prog, e, ev, m, out)
}

#[cold]
#[inline(never)]
fn each_again_cold(
    prog: &dyn Program,
    e: &TrigEntry,
    ev: &Event,
    m: Match,
    out: &mut Matches,
) -> Result<(), TrigError> {
    if !removal_row(prog, e).is_some_and(removal_each)
        // Engine point (CR 603.2c): a removal of several counters is one occurrence.
        || (gx_state::mutant::LIVE && gx_state::mutant::on("removed-counters-one-occurrence"))
    {
        return Ok(());
    }
    for _ in 1..(ev.c() >> 8).min(EACH_MAX) {
        out.push(m)?;
    }
    Ok(())
}

/// The seat that removed the counters of an object's removal row `ev` (CR
/// 122.6, 602.2b): its seat, or [`SEAT_NONE`] when no player did (damage to a
/// planeswalker or battle, a stun or shield counter, a state-based action).
/// Engine point: that row is the active player's.
pub(super) fn remover<G: Source + ?Sized>(g: &G, ev: &Event) -> u8 {
    let s = ev.seat();
    if s == SEAT_NONE
        && gx_state::mutant::LIVE
        && gx_state::mutant::on("removal-by-no-player-is-the-active-seat")
    {
        return g.facts().active;
    }
    s
}

/// Whether the `RemoveCounters` row `ev` is a removal that leaves its object
/// no time counter.
pub(super) fn leaves_none<G: EmitStore + ?Sized>(g: &mut G, ev: &Event) -> bool {
    // A seat's counters are never an object's (an object row names the remover).
    if ev.a == 0 || ev.c() >> 8 == 0 {
        return false;
    }
    // Engine point (CR 603.2, 702.63a): every removal counts, not only the last.
    if gx_state::mutant::on("last-counter-fires-each-removal") {
        return true;
    }
    let Some(si) = slot_of(g, ev.a) else {
        return false;
    };
    let r = g.regions();
    r.slots
        .get(si)
        .is_some_and(|s| counters_in(r.counter_spill, s, counter::TIME) == 0)
}
