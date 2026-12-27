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
//! state-based action. A placement row that says "a counter" hears each one put
//! the same way.

use super::slot_of;
use gx_prog::spell::On;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::d08_triggers::TrigEntry;
use gx_view::derive::{Program, Source};
use gx_view::sba_cand::{counter, counters_in};
use gx_view::trig_index::{
    ABILITY_RECORD, counters, filter, flags, put_each, removal_each, removal_mode,
};

/// The most occurrences one removal is for a row that hears each counter
/// removed (CR 603.2c). A placement has no such cap: as many triggers as
/// counters, and one more than the pending area holds is a counted stall, never
/// a dropped trigger (08 "Cost and allocation").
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

/// The marks of the counters row program entry `e` is: `None` for an entry
/// with no such row.
fn removal_row(prog: &dyn Program, e: &TrigEntry) -> Option<u8> {
    if e.subject_filter & filter::PROGRAM == 0 {
        return None;
    }
    let t = prog.trigger_by_routine(e.ability & !ABILITY_RECORD)?;
    match t.on {
        On::Enter => Some(t.this),
        // CR 122.6: a row about another kind of counter keeps only the mark that hears each one.
        On::Counter(_) => Some(t.this & counters::EACH | counters::THIS),
        _ => None,
    }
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

/// Whether entry `e`, of a counters row, hears each counter put or removed as an
/// occurrence of its own (CR 603.2c).
#[cold]
pub(super) fn each(prog: &dyn Program, e: &TrigEntry) -> bool {
    removal_row(prog, e).is_some_and(|this| removal_each(this) || put_each(this))
}

/// How many times entry `e` triggers for `ev`, and the amount each match
/// carries: once, with `amount`, for every event but counters put or removed
/// that `e` hears one by one ([`each`]; CR 603.2c). Each of those is an event of
/// one counter (a removal is at most [`EACH_MAX`]); an ability that triggers only
/// once, or once each turn, hears the first (CR 603.2h, 603.7b). Any other event
/// pays one compare.
#[inline(always)]
pub(super) fn occurrences(
    prog: &dyn Program,
    e: &TrigEntry,
    ev: &Event,
    amount: u16,
) -> (u32, u16) {
    if ev.kind != K::AddCounters as u8 && ev.kind != K::RemoveCounters as u8 {
        return (1, amount);
    }
    counters_moved(prog, e, ev, amount)
}

#[cold]
#[inline(never)]
fn counters_moved(prog: &dyn Program, e: &TrigEntry, ev: &Event, amount: u16) -> (u32, u16) {
    if !each(prog, e) {
        return (1, amount);
    }
    let put = ev.kind == K::AddCounters as u8;
    // Engine points (CR 603.2c): several counters at once are one occurrence.
    let whole = gx_state::mutant::LIVE
        && ((put && gx_state::mutant::on("put-counters-one-occurrence"))
            || (!put && gx_state::mutant::on("removed-counters-one-occurrence")));
    if whole || e.flags & (flags::ONCE_EACH_TURN | flags::ONCE) != 0 {
        return (1, 1);
    }
    let n = ev.c() >> 8;
    (if put { n } else { n.min(EACH_MAX) }, 1)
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
