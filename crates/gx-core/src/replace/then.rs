//! `gx-core::replace::then`: a prevention of all the damage whose controller
//! then gains life, mills or exiles cards by the amount prevented (CR 615.1,
//! 615.5, 701.17a).
//!
//! The entry is a `PREVENT` whose argument is `ALL_GAIN_LIFE`,
//! `ALL_EXILE_TOP` or `ALL_MILL + n`. The damage row becomes the rows of what
//! follows, so the prevention and its effect are one modified event, not a
//! trigger. The affected recipient's controller (the seat itself for damage to
//! a player) gains or loses the cards; a controller who has left the game
//! does neither (CR 800.4b). Damage that can't be prevented never reaches
//! here: nothing was prevented (CR 615.12).

use super::{Affected, Event, K, ReplError, Rows, affected, amount, controller_of, result};
use gx_state::event::EmitStore;
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, Pos, pack_dest};
use gx_view::derive::View;
use gx_view::repl_index::{EMPTY, routine};

/// `routine::ALL_GAIN_LIFE`, `ALL_EXILE_TOP` and `ALL_MILL`, as the compile has them.
const GAIN_LIFE: u16 = 0xFFB;
const EXILE_TOP: u16 = 0xFFA;
const MILL: u16 = 0xFE0;

/// Whether `id` is a prevention of all the damage with one of these riders.
pub(super) const fn is_then(id: u16) -> bool {
    routine::form(id) == routine::PREVENT
        && matches!(routine::arg(id), GAIN_LIFE | EXILE_TOP | 0xFE1..=0xFE9)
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
    let lib = zone::segment(r.order, r.zones, r.index, zone::library(usize::from(seat)));
    let (to, cause) = if exile {
        (zone::exile(r.n), Cause::Exile)
    } else {
        (zone::graveyard(usize::from(seat)), Cause::Mill)
    };
    let mut taken = 0;
    for &si in lib {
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
