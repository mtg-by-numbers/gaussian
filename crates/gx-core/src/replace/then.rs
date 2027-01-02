//! `gx-core::replace::then`: a prevention of all the damage whose controller
//! then gains life, mills or exiles cards by the amount prevented (CR 615.1,
//! 615.5, 701.17a).
//!
//! The entry is a `PREVENT` whose argument is `ALL_GAIN_LIFE`,
//! `ALL_EXILE_TOP` or `ALL_MILL + n`. The damage row becomes the rows of what
//! follows, so the prevention and its effect are one modified event, not a
//! trigger. The affected recipient's controller (the seat itself for damage to
//! a player) gains or loses the cards; a controller who has left the game
//! does neither (CR 800.4b).
//!
//! Damage that can't be prevented stays, and what follows is still done (CR 615.12): [`place`]
//! is the one place that says so for every prevention with something after it.

use super::{
    Affected, Event, K, ReplEntry, ReplError, Rows, affected, amount, controller_of, counters,
    result, shield, then_from,
};
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::{Source, View};
use gx_view::repl_index::{
    EMPTY,
    routine::{
        self, ALL_EXILE_TOP as EXILE_TOP, ALL_GAIN_LIFE as GAIN_LIFE, ALL_MILL as MILL,
        ALL_REMOVE_COUNTER,
    },
};

/// Whether `id` is a prevention of all the damage with one of these riders.
pub(super) const fn is_then(id: u16) -> bool {
    let a = routine::arg(id);
    routine::form(id) == routine::PREVENT
        && (a == GAIN_LIFE || a == EXILE_TOP || (a > MILL && a <= MILL + 9))
}

/// Engine point (CR 615.12, 615.5, wrong): what follows a prevention is skipped for unpreventable
/// damage.
pub(super) fn rider_skipped() -> bool {
    gx_state::mutant::on("prevention-rider-skipped-when-unpreventable")
}

/// Engine point (CR 615.12, wrong): the damage "prevented this way" is the damage there was, also
/// when it can't be prevented.
pub(super) fn all_prevented() -> bool {
    gx_state::mutant::on("unpreventable-counts-as-prevented")
}

/// The row that what follows a prevention takes the place of: damage row `at`, or a copy behind
/// it when the damage can't be prevented and so stays (CR 615.12). `None` when nothing follows
/// then: what counts the damage "prevented this way" counts none, and `there` says whether anything
/// else follows.
pub(super) fn place(
    rows: &mut Rows<'_>,
    at: usize,
    there: bool,
) -> Result<Option<usize>, ReplError> {
    if !shield::unpreventable(rows.ev.get(at)) {
        return Ok(Some(at));
    }
    if rider_skipped() || !(there || all_prevented()) {
        return Ok(None);
    }
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    rows.insert_child(at, ev)?;
    Ok(Some(at + 1))
}

/// What follows prevention `e` of the damage of row `at`, which can't be prevented and stays (CR
/// 615.12).
#[cold]
#[inline(never)]
pub(super) fn unprevented<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    e: &ReplEntry,
) -> Result<u8, ReplError> {
    let id = e.routine;
    if routine::form(id) == routine::COUNTER_INSTEAD || routine::arg(id) == ALL_REMOVE_COUNTER {
        return counters::unprevented(rows, at, id);
    }
    // The rows of the others are staged once the entry is applied ([`super::rider::after`]).
    if !then_from::is_from(id)
        && !super::body::is_body(id)
        && let Some(at) = place(rows, at, routine::that_many(id))?
    {
        super::apply_rewrite(g, ch, rows, at, e)?;
    }
    Ok(0)
}

/// Applies the rider of `arg` to damage row `at`: the damage is gone and the
/// row is replaced by the rows of the rider, `n` the damage prevented.
pub(super) fn apply<G: EmitStore + ?Sized>(
    g: &mut G,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    at: usize,
    arg: u16,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let seat = match affected(&ev) {
        Affected::Seat(s) => controller_of(g, ch, u32::from(s)),
        Affected::Obj(o) => controller_of(g, ch, o),
        _ => None,
    };
    let n = amount(&ev);
    // Engine point (CR 615.5, wrong): the rider is left out.
    let seat = seat
        .filter(|&s| n != 0 && !crate::exec::each::left(g, s))
        .filter(|_| !gx_state::mutant::on("prevention-then-dropped"));
    let Some(seat) = seat else {
        rows.remove(at);
        return Ok(result::PREVENTED);
    };
    // Engine point (CR 615.5, wrong): the rider goes to the first seat.
    let seat = if gx_state::mutant::on("prevention-then-first-seat") {
        0
    } else {
        seat
    };
    if arg == GAIN_LIFE {
        put(rows, at, 0, Event::gain_life(ev.batch, seat, n, 0))?;
        return Ok(result::PREVENTED);
    }
    // Engine point (CR 615.5, wrong): "twice that many" reads once.
    let times = if arg == EXILE_TOP || gx_state::mutant::on("prevention-then-mill-once") {
        1
    } else {
        u32::from(arg - MILL)
    };
    let count = n.saturating_mul(times) as usize;
    let k = top_rows(g, rows, (at, ev.batch), (seat, count, arg == EXILE_TOP), 0)?;
    if arg != EXILE_TOP {
        // What the library lacks, this player still mills when cards milled for another's damage stay (CR 800.4a).
        let lib = (seat, zone::library(usize::from(seat)), count - k);
        super::milled::note(g, rows, (at, at + k), lib);
    }
    if k == 0 {
        rows.remove(at);
    }
    Ok(result::PREVENTED)
}

/// Stages the moves of the top `count` cards of `seat`'s library, to exile or
/// to the graveyard (a mill), as rows `k`, `k + 1`, ...; returns the next `k`.
/// Several rows of one batch can each be followed by such moves (combat damage of
/// several creatures, CR 510.2), and each takes the cards left by those before it
/// (CR 615.5): a card a row already moves is not on top any more (#6992).
pub(super) fn top_rows<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    (at, batch): (usize, u16),
    (seat, count, exile): (u8, usize, bool),
    mut k: usize,
) -> Result<usize, ReplError> {
    let r = g.regions();
    let lib = (zone::library(usize::from(seat)), r.n);
    let lib = zone::cards(r.order, r.zones, r.index, r.slots, lib);
    let (to, cause) = if exile {
        (zone::exile(r.n), Cause::Exile)
    } else {
        (zone::graveyard(usize::from(seat)), Cause::Mill)
    };
    let mut taken = 0;
    for si in lib {
        if taken == count {
            break;
        }
        let Some(slot) = r.slots.get(usize::from(si)) else {
            continue;
        };
        let obj = ObjRef {
            slot: si,
            incarnation: slot.incarnation,
        };
        if moves(rows, obj.to_u32()) {
            // Engine point (CR 615.5, wrong): a card already gone counts again.
            taken += usize::from(gx_state::mutant::on("prevention-then-same-cards"));
            continue;
        }
        taken += 1;
        let row = Event::zone_move(batch, obj.to_u32(), pack_dest(to, Pos::Top), cause);
        put(rows, at, k, row)?;
        k += 1;
    }
    Ok(k)
}

/// Whether a staged row moves `obj`.
pub(super) fn moves(rows: &Rows<'_>, obj: u32) -> bool {
    let to = |r: &Event| r.event_kind() == Some(K::ZoneMove) && r.a == obj;
    rows.rows().iter().any(to)
}

/// Stages `row` as the `k`th row of the rider: the first takes the place of
/// the damage row, each later one follows it (CR 616.1f: nothing applied yet).
pub(super) fn put(rows: &mut Rows<'_>, at: usize, k: usize, row: Event) -> Result<(), ReplError> {
    if k == 0 {
        *rows.ev.get_mut(at).ok_or(ReplError::Staging)? = row;
        rows.set_applied(at, EMPTY)
    } else {
        rows.insert_child(at + k - 1, row)?;
        rows.set_applied(at + k, EMPTY)
    }
}
