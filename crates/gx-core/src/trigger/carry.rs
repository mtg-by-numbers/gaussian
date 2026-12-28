//! The count a look-back match carries to resolution (08 "Observe"; CR
//! 603.10a, 702.43a).
//!
//! A compiled trigger of the source's own leaving the battlefield ("when
//! this dies, ... for each +1/+1 counter on this") reads the counters the
//! source had as it last existed. Phase 2 matches the event before its batch
//! is written, so the moving slot still holds its cells; the move clears
//! them (CR 400.7, 122.2). The count is taken here, kept in the match, and
//! written into the pending row's amount, which resolution hands the routine
//! as `ctx.event_n` (`control::resolve`). `gx-compile` reads it only on such a
//! row (`routine::counters_lki`). The match of a card discarded to be cycled
//! carries the X of that ability (CR 107.3a), which its trigger reads; the amount
//! any other `ZoneMove` match carries is never read.
//!
//! Cost: one kind compare and one source compare per phase-2 match; a slot
//! lookup and a walk of its counter cells only for a program trigger of its
//! own source's move. A card discarded for a cycling cost costs one flag test more.

use gx_state::event::emit::CYCLED;
use gx_state::event::{EmitStore, EventKind as K};
use gx_state::store::ObjRef;
use gx_state::store::d08_triggers::TrigEntry;
use gx_state::zone::Cause;
use gx_view::sba_cand::counter::PLUS_ONE;
use gx_view::sba_cand::counters_in;
use gx_view::trig_index::filter;

use super::Seen;

/// The +1/+1 counters the source of program entry `e` had as its own move
/// `at` occurs (CR 603.10a), saturated to the pending row's two bytes; 0 for
/// any other match. Engine point: the count reads as 0.
pub(super) fn amount<G: EmitStore + ?Sized>(
    g: &mut G,
    e: &TrigEntry,
    at: &Seen<'_>,
    back: bool,
) -> u16 {
    let cycled = !back
        && at.ev.flags() & CYCLED != 0
        && at.ev.cause == Cause::Discard as u8
        && at.ev.kind == K::ZoneMove as u8;
    if cycled {
        return cycled_x(g);
    }
    if !own_move(e, at) {
        return 0;
    }
    if back { counters(g, at) } else { cast_x(g, at) }
}

/// Whether `at` is the move of program entry `e`'s own source: what both counts are about.
#[inline]
fn own_move(e: &TrigEntry, at: &Seen<'_>) -> bool {
    at.ev.kind == K::ZoneMove as u8
        && e.subject_filter & filter::PROGRAM != 0
        && at.subject == e.source
}

/// The +1/+1 counters of [`amount`], out of line: few entries hear their own source leave.
#[inline(never)]
fn counters<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>) -> u16 {
    if gx_state::mutant::on("dies-counters-read-zero") {
        return 0;
    }
    let r = g.regions();
    let n = gx_state::store::resolve(r.slots, ObjRef::from_u32(at.subject))
        .and_then(|si| r.slots.get(usize::from(si)))
        .map_or(0, |s| counters_in(r.counter_spill, s, PLUS_ONE));
    u16::try_from(n).unwrap_or(u16::MAX)
}

/// The X announced for the cycling ability whose cost the card is discarded for (CR 107.3a, 702.29c),
/// kept in the pending row's amount: the ability on the stack still reads it when the cycling ability is
/// countered or has resolved. Engine point: it reads as 0.
#[cold]
#[inline(never)]
fn cycled_x<G: EmitStore + ?Sized>(g: &mut G) -> u16 {
    match gx_state::mutant::on("cycled-x-reads-zero") {
        true => 0,
        false => crate::control::activate::x_of_cost_paid(g),
    }
}

/// The X the source was cast with as its own enters trigger matches (CR 107.3m,
/// 113.7a): kept in the pending row's amount, so the ability on the stack still
/// reads it when its source is gone by resolution (`ctx.x`, `control::resolve`).
/// `gx-compile` lets only that row read X. Out of line, as [`counters`] is.
#[inline(never)]
fn cast_x<G: EmitStore + ?Sized>(g: &mut G, at: &Seen<'_>) -> u16 {
    u16::try_from(super::cond::source_cast_x(g, at.subject)).unwrap_or(0)
}
