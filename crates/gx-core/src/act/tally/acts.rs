//! `gx-core::act::tally::acts`: the watches of what no move of an object shows: counters put on an
//! object (CR 122.6; `edge::COUNTERS_PUT`, `edge::PLUS_ONE_PUT`), each counted for the player who puts
//! it, a scry or surveil (CR 701.22d, 701.25d; `edge::SCRIED`, `edge::SURVEILLED`), an upkeep step
//! that begins (CR 503.1; `edge::UPKEEP_BEGAN`), and an extra turn that does (CR 500.7;
//! `edge::EXTRA_TURN_BEGAN`), and a player who becomes the monarch (CR 726.3; `edge::OPPONENT_CROWNED`).
//!
//! An object may enter with its counters (CR 122.6a), so it is read once the batch is written.

use gx_state::event::emit::act_kind;
use gx_state::event::emit::kind_of;
use gx_state::event::{EmitStore, Event, EventKind as K, SEAT_NONE};
use gx_state::store::ObjRef;
use gx_state::zone;
use gx_view::chars;
use gx_view::derive::{Buffer, Program, Source};
use gx_view::sba_cand::counter;

use super::{MAX_ROWS, Pre, WatchDied, edge, watch_hits};

/// Whether `rows` hold an event one of these watches may count. A program that watches nothing
/// pays one length test.
#[inline]
pub(in crate::act) fn may_watch(prog: &dyn Program, rows: &[Event]) -> bool {
    !prog.history_watches().is_empty() && any(prog, rows)
}

#[cold]
fn any(prog: &dyn Program, rows: &[Event]) -> bool {
    const KINDS: u128 = K::AddCounters.mask() | K::Act.mask();
    let watched = |e: u8| prog.history_watches().iter().any(|w| w.edge == e);
    rows.iter().take(MAX_ROWS).any(|e| {
        kind_of(e.kind).is_some_and(|k| KINDS & k.mask() != 0)
            || begun(e).is_some_and(watched)
            || e.kind == K::RemoveCounters as u8 && watched(edge::ENERGY_LOST)
    })
}

/// The edge of the row `ev`, no action of its own kind: the beginning of an upkeep step (CR 503.1) or of an extra turn
/// (CR 500.7), a permanent turned face up (CR 708.8), or a player who becomes the monarch (CR 726.3). A card shown as it is cast names no player and counts for none.
fn begun(ev: &Event) -> Option<u8> {
    if ev.kind == K::TurnFaceUp as u8 {
        return Some(edge::TURNED_UP);
    }
    let crown = u32::from(gx_state::event::designation::MONARCH);
    if ev.kind == K::Designate as u8 {
        return (ev.seat() != SEAT_NONE && ev.c() & 0xff == crown)
            .then_some(edge::OPPONENT_CROWNED);
    }
    // Engine point (CR 500.7): wrong, every turn is an extra one.
    let extra = ev.flags() & 1 != 0 || gx_state::mutant::on("every-turn-is-an-extra-turn");
    if ev.kind == K::TurnBegin as u8 && extra {
        return Some(edge::EXTRA_TURN_BEGAN);
    }
    let upkeep = ev.c() == u32::from(crate::control::step::id::UPKEEP);
    (ev.kind == K::StepBegin as u8 && upkeep).then_some(edge::UPKEEP_BEGAN)
}

/// The look at row `i`, `ev`, before the batch is written: counts a scry or a surveil, and has the
/// object that counters are put on read afterwards.
/// Each of the `n` seats but the event's counts an opponent who becomes the monarch.
pub(super) fn watch(prog: &dyn Program, (i, ev): (usize, &Event), n: u8, pre: &mut Pre<'_>) {
    let watches = prog.history_watches();
    if ev.kind == K::AddCounters as u8 {
        let asked = |e: u8| e == edge::COUNTERS_PUT || e == edge::PLUS_ONE_PUT;
        if ev.a != 0 && ev.seat() != SEAT_NONE && watches.iter().any(|w| asked(w.edge)) {
            pre.read_after(i);
        }
        return;
    }
    if ev.kind == K::RemoveCounters as u8 {
        return energy(watches, ev, pre);
    }
    let what = match ev.cause {
        _ if ev.kind != K::Act as u8 => match begun(ev) {
            // Engine point (CR 603.2): wrong, no upkeep is counted.
            Some(edge::UPKEEP_BEGAN) if gx_state::mutant::on("upkeep-watch-counts-none") => return,
            Some(what) => what,
            None => return,
        },
        act_kind::SCRIED => edge::SCRIED,
        act_kind::SURVEILED => edge::SURVEILLED,
        act_kind::INVESTIGATED => edge::INVESTIGATED,
        // An Attraction visited earlier this turn is counted already.
        act_kind::VISITED if ev.c() != 0 => return,
        act_kind::VISITED => edge::VISITED,
        _ => return,
    };
    // Engine point (CR 701.22, 701.25): wrong, a scry and a surveil are one action.
    let one = gx_state::mutant::on("scry-watch-counts-a-surveil");
    let both = |e: u8| one && (e == edge::SCRIED || e == edge::SURVEILLED);
    for (k, _) in (watches.iter().enumerate()).filter(|(_, w)| w.edge == what || both(w.edge)) {
        let others = what == edge::OPPONENT_CROWNED;
        for s in (0..n).filter(|&s| (s != ev.seat()) == others) {
            pre.watched(s, k);
        }
    }
}

/// Counts the energy a player paid for a cost or lost by an effect, each counter one (CR 107.14), of the
/// `RemoveCounters` row `ev`.
fn energy(watches: &[gx_prog::spell::tally::Watch], ev: &Event, pre: &mut Pre<'_>) {
    if ev.a != 0 || ev.c() & 0xff != u32::from(gx_state::event::counter::ENERGY) {
        return;
    }
    let n = (ev.c() >> 8).min(u32::from(u16::MAX)) as u16;
    // Engine point (CR 107.14): wrong, a payment counts once, however much it was.
    let n = if gx_state::mutant::on("energy-lost-counts-once") {
        n.min(1)
    } else {
        n
    };
    for (k, _) in (watches.iter().enumerate()).filter(|(_, w)| w.edge == edge::ENERGY_LOST) {
        pre.watched_points(ev.seat(), k, n);
    }
}

/// Counts the counters of the `AddCounters` row `ev`, now written, for the player who put them.
pub(super) fn counters<G: EmitStore + Source>(
    g: &mut G,
    d: &G::Derived,
    prog: &dyn Program,
    ev: &Event,
    came: &mut WatchDied,
) where
    G::Derived: Buffer,
{
    let Some(si) = gx_state::store::resolve(g.regions().slots, ObjRef::from_u32(ev.a)) else {
        return;
    };
    let Some(e) = chars::get(&d.view(), usize::from(si)) else {
        return;
    };
    let r = g.regions();
    let (bf, slot) = (zone::battlefield(r.n), r.slots.get(usize::from(si)));
    // "A creature" is a permanent on the battlefield (CR 109.2), never a card in another zone.
    // Engine point (CR 109.2): wrong, a counter on a card in exile or a graveyard counts too.
    if slot.is_none_or(|s| s.zone != bf) && !gx_state::mutant::on("counter-watch-any-zone") {
        return;
    }
    let n = (ev.c() >> 8).min(u32::from(u16::MAX)) as u16;
    let by = ev.seat();
    let plus = (ev.c() & 0xFF == u32::from(counter::PLUS_ONE)).then_some(edge::PLUS_ONE_PUT);
    for what in [Some(edge::COUNTERS_PUT), plus].into_iter().flatten() {
        watch_hits(
            prog,
            prog.history_watches(),
            what,
            (&e, ev.a, slot),
            by,
            |w| {
                if let Some(c) = came.get_mut(usize::from(by)).and_then(|r| r.get_mut(w)) {
                    *c = c.saturating_add(n);
                }
            },
        );
    }
}
