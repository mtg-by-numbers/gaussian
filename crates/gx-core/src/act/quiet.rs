//! Empty-batch and quiet-batch commit paths of `gx-core::act` (D4).

use gx_state::event::emit::{kind_of, seen};
use gx_state::event::{EmitStore, Event, EventKind as K, commit_guard, emit, guard, undo_guard};
use gx_state::journal::{FullLog, Journal, MarkOps};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause, ZoneKind};

use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::shuffle::{self, Pay};
use super::tally::{self, Pre};
use super::{ActError, draw_nth, hand_known, take_batch};
use crate::replace::ReplError;

/// A batch with no row left. One that took its id (a `Replace` batch whose
/// every row was dropped after its choice, CR 614.6, 616.1) names it in an
/// `EmptyBatch` row, so replay takes the ids live play took (#486).
pub(super) fn empty_batch<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    batch: u16,
) -> Result<(), ActError> {
    let ev = Event::new(K::EmptyBatch, batch);
    let taken = g.regions().header.batch_next != batch;
    let r = taken.then(|| emit::<J, L, G>(g, d, log, &ev, &[]));
    r.transpose()
        .map(|_| ())
        .map_err(|err| ActError::Emit { row: 0, err })
}

/// Phase 3 alone, for a batch `listen::unheard` cleared. With no mark open one
/// row is emitted before its batch id is taken: `emit` changes nothing on
/// an error, and taking the id journals nothing and cannot fail, so the
/// pair is all or nothing with no guard. Otherwise the batch runs under the
/// guard as `commit` runs it, and so does a batch that writes a move tally
/// ([`tally::write`], after its rows). Rows, ids and journal bytes are those
/// of `commit` (no phase-2 or phase-4 match, so no `TriggerPend`).
// The one path of most batches: out of line it costs a call and its arguments a batch.
#[inline(always)]
pub(super) fn quiet<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    rows: &[Event],
    batch: u16,
    (pay, pre): (Pay<'_>, Option<&Pre<'_>>),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if let [ev] = rows
        && pre.is_none()
        && ev.kind != K::DamageDealt as u8
        && !super::counters_put::asked(pcx.prog, ev)
        && !g.regions().mb.is_open()
    {
        let mut row = Event { batch, ..*ev };
        if kind_of(row.kind) == Some(K::Draw) {
            row.a = draw_nth(g, row.seat(), 0, &[]);
        }
        emit::<J, L, G>(g, d, log, &row, pay.words)
            .map_err(|err| ActError::Emit { row: 0, err })?;
        return take_batch(g, batch);
    }
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    let res =
        emit_rows::<J, L, G>(g, d, log, pcx.prog, rows, batch, pay).and_then(|()| match pre {
            Some(pre) => tally::write::<J, L, G>((g, d, log, pcx), rows, batch, pre),
            None => Ok(()),
        });
    if let Err(err) = res {
        undo_guard::<J, L, G>(g, d, log, m).map_err(ActError::Batch)?;
        return Err(err);
    }
    commit_guard::<J, L, G>(g, log, m)
        .map_err(|e| ActError::Batch(gx_state::event::EmitError::Mark(e)))
}

/// Writes what `row` leaves on an object for the rest of the turn, right behind it: the players a
/// source damaged (CR 120.3a) and who put counters on an object (CR 122.6).
fn turn_marks<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    prog: &dyn Program,
    (row, i): (&Event, usize),
    pay: Pay<'_>,
) -> Result<(), ActError> {
    let mut put = |g: &mut G, rec: &Event| {
        emit::<J, L, G>(g, d, log, rec, pay.words)
            .map(|_| ())
            .map_err(|err| ActError::Emit { row: i as u16, err })
    };
    if row.kind == K::DamageDealt as u8 {
        for rec in super::toxic::seat_records(g, prog, row) {
            let Some(rec) = rec else { continue };
            put(g, &rec)?;
        }
    }
    match super::counters_put::record(g, prog, row) {
        Some(rec) => put(g, &rec),
        None => Ok(()),
    }
}

/// `b` of row `i`, which may put a card into a library: with who knows it there ([`seen`]). Another row of
/// the batch that puts one at the same place hides which of them lies where from all but their owner
/// (CR 401.4); a token does not, as it is gone before anyone looks (111.7). [`quiet`] writes a lone row
/// without asking this: `listen::unheard` never lets a `ZoneMove` through there.
#[cold]
#[inline(never)]
fn into_library<G: EmitStore + ?Sized>(g: &mut G, rows: &[Event], i: usize, row: &Event) -> u32 {
    let joins = |r: &Event| r.kind == K::ZoneMove as u8 && r.cause != Cause::Create as u8;
    let to = zone::unpack_dest(row.c()).0;
    let r = g.regions();
    if !joins(row) || zone::kind(to, r.n) != ZoneKind::Library {
        return row.b;
    }
    // Engine point `token-hides-the-card-beside-it` (CR 401.4, 111.7): wrong, a token takes a place too.
    let token = |ev: &Event| {
        let sl = r.slots.get(usize::from(ObjRef::from_u32(ev.a).slot));
        sl.is_some_and(|s| s.status & zone::status::TOKEN != 0)
            && !gx_state::mutant::on("token-hides-the-card-beside-it")
    };
    let mut others = rows.iter().enumerate().filter(|&(j, _)| j != i);
    // Engine point `cards-put-together-seen-by-all` (CR 401.4): wrong, everyone sees the order.
    let beside = !gx_state::mutant::on("cards-put-together-seen-by-all")
        && others.any(|(_, o)| joins(o) && o.c() == row.c() && !token(o));
    seen::of(&r, row, beside)
}

/// Before row `i` is written: who will know the card it moves ([`into_library`]), and the seat whose hand it
/// leaves unseen with cards left there ([`hand_known`]). `exile`: the exile zone, where a card may lie face down.
#[inline(always)]
fn whereabouts<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    i: usize,
    row: &mut Event,
    exile: u8,
) -> Option<u8> {
    // Library numbers are multiples of 3; the battlefield's is one too, so `into_library` looks again.
    let to = row.c() as u8;
    let moves = row.kind == K::ZoneMove as u8 && (to.is_multiple_of(3) || to == exile);
    if moves || hand_known::cast_face_down(row) {
        hides(g, rows, i, row, moves && to != exile)
    } else {
        None
    }
}

/// [`whereabouts`] for a row that may put a card out of sight.
#[cold]
#[inline(never)]
fn hides<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &[Event],
    i: usize,
    row: &mut Event,
    library: bool,
) -> Option<u8> {
    let leaves = hand_known::leaves(g, rows, i, row);
    if library {
        // CR 402.3: the only card of a hand is no question, whether it was shown or not.
        if leaves.is_some_and(|(_, alone)| alone) {
            row.b |= seen::SHOWN;
        }
        row.b = into_library(g, rows, i, row);
    }
    leaves.filter(|&(_, alone)| !alone).map(|(seat, _)| seat)
}

pub(super) fn emit_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    prog: &dyn Program,
    rows: &[Event],
    batch: u16,
    pay: Pay<'_>,
) -> Result<(), ActError> {
    take_batch(g, batch)?;
    let mut shuffled = 0u16;
    // Shuffles waiting for the last row that names a card of their library:
    // (marker row, row to follow). A fifth is settled where its marker stands.
    let mut due = [(0usize, 0usize); 4];
    let mut waiting = 0;
    let exile = zone::exile(g.regions().n);
    for (i, ev) in rows.iter().enumerate() {
        if let Some(m) = shuffle::read(ev) {
            let at = shuffle::last_naming(g, rows, (i, m.0));
            if at > i && gx_state::mutant::on("zonerepl-shuffle-lost-after-move") {
                continue;
            }
            if at > i
                && let Some(slot) = due.get_mut(waiting)
            {
                *slot = (i, at);
                waiting += 1;
                continue;
            }
            shuffle::settle::<J, L, G>(
                (g, d, log),
                (rows, i, batch),
                m,
                (&mut shuffled, pay.shuf),
            )?;
            continue;
        }
        // The current top is the k-th card phase 2 named (`resolved`):
        // the batch's earlier draws took the k cards above it.
        let mut row = Event { batch, ..*ev };
        if kind_of(row.kind) == Some(K::Draw) {
            row.a = draw_nth(g, row.seat(), 0, &[]);
        }
        let hides = whereabouts(g, rows, i, &mut row, exile);
        emit::<J, L, G>(g, d, log, &row, pay.words)
            .map_err(|err| ActError::Emit { row: i as u16, err })?;
        if let Some(seat) = hides {
            hand_known::forget::<J, L, G>((g, d, log), seat, batch)?;
        }
        turn_marks::<J, L, G>((g, d, log), prog, (&row, i), pay)?;
        for &(at, _) in due.iter().take(waiting).filter(|w| w.1 == i) {
            if let Some(m) = rows.get(at).and_then(shuffle::read) {
                shuffle::settle::<J, L, G>(
                    (g, d, log),
                    (rows, at, batch),
                    m,
                    (&mut shuffled, pay.shuf),
                )?;
            }
        }
    }
    Ok(())
}

/// The combat check's rows, emitted and observed (phase 4) until `chars`
/// leaves none, inside the batch's guard.
pub(super) fn leave_combat<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    pcx: &mut PullCx<'_>,
    (batch, pay): (u16, Pay<'_>),
    matches: &mut crate::trigger::Matches,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    loop {
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let mut out = [Event::ZERO; 16];
        let k = crate::control::combat::removals(g, &d.view(), &mut out);
        let Some(gone) = out.get(..k).filter(|x| !x.is_empty()) else {
            return Ok(());
        };
        emit_rows::<J, L, G>(g, d, log, pcx.prog, gone, batch, pay)?;
        crate::trigger::after_write::<J, L, G>(
            g,
            d,
            log,
            pcx,
            (gone, crate::act::lki::LeftRows::default()),
            batch,
            matches,
        )
        .map_err(ActError::Trigger)?;
    }
}

/// CR 509.3e: the count rows of the attackers that lost a blocker in this
/// batch (it left the battlefield, phased out, or stopped being a creature),
/// emitted and observed (phase 4) like the combat check's rows.
pub(super) fn blockers_fell<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    (rows, batch, pay): (&[Event], u16, Pay<'_>),
    (before, matches): (
        &crate::control::combat::count::Counts,
        &mut crate::trigger::Matches,
    ),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 509.3e): a departed blocker stages no count row.
    if gx_state::mutant::on("departed-blocker-count-unstaged") {
        return Ok(());
    }
    let mut out = [Event::ZERO; crate::control::combat::count::CAP];
    let seat = crate::control::step::active(g);
    let k = before.changes(g, rows, seat, &mut out);
    let Some(fell) = out.get(..k).filter(|x| !x.is_empty()) else {
        return Ok(());
    };
    emit_rows::<J, L, G>(g, d, log, pcx.prog, fell, batch, pay)?;
    crate::trigger::after_write::<J, L, G>(
        g,
        d,
        log,
        pcx,
        (fell, crate::act::lki::LeftRows::default()),
        batch,
        matches,
    )
    .map_err(ActError::Trigger)
}
