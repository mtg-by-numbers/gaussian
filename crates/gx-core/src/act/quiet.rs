//! Empty-batch and quiet-batch commit paths of `gx-core::act` (D4).

use gx_state::event::emit::kind_of;
use gx_state::event::{EmitStore, Event, EventKind as K, commit_guard, emit, guard, undo_guard};
use gx_state::facts;
use gx_state::journal::{FullLog, Journal, MarkOps};
use gx_state::store::{self, ObjRef};
use gx_state::zone;

use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::shuffle::{self, Pay};
use super::tally::{self, Pre};
use super::{ActError, draw_nth, take_batch};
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
pub(super) fn quiet<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    rows: &[Event],
    batch: u16,
    (pay, pre): (Pay<'_>, &Pre),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if let [ev] = rows
        && !pre.any()
        && !g.regions().mb.is_open()
    {
        let mut row = Event { batch, ..*ev };
        let k = kind_of(row.kind);
        let entered = k == Some(K::ZoneMove) && is_bf_entry(g, &row);
        if k == Some(K::Draw) {
            row.a = draw_nth(g, row.seat(), 0);
        }
        let made = emit::<J, L, G>(g, d, log, &row, pay.words)
            .map_err(|err| ActError::Emit { row: 0, err })?;
        if entered {
            emit_entered::<J, L, G>(g, d, log, made, batch, 0)?;
        }
        return take_batch(g, batch);
    }
    let m = guard::<J, L, G>(g, log).map_err(|e| ActError::Batch(e.into()))?;
    let res = emit_rows::<J, L, G>(g, d, log, rows, batch, pay)
        .and_then(|()| tally::write::<J, L, G>((g, d, log, pcx), rows, batch, pre));
    if let Err(err) = res {
        undo_guard::<J, L, G>(g, d, log, m).map_err(ActError::Batch)?;
        return Err(err);
    }
    commit_guard::<J, L, G>(g, log, m)
        .map_err(|e| ActError::Batch(gx_state::event::EmitError::Mark(e)))
}

/// Phase 3: takes the batch id, then emits every row in order.
pub(super) fn emit_rows<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    batch: u16,
    pay: Pay<'_>,
) -> Result<(), ActError> {
    take_batch(g, batch)?;
    let mut shuffled = 0u16;
    let mut had_damage = false;
    for (i, ev) in rows.iter().enumerate() {
        if let Some(m) = shuffle::read(ev) {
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
        let k = kind_of(row.kind);
        let entered = k == Some(K::ZoneMove) && is_bf_entry(g, &row);
        if k == Some(K::Draw) {
            row.a = draw_nth(g, row.seat(), 0);
        }
        let made = emit::<J, L, G>(g, d, log, &row, pay.words)
            .map_err(|err| ActError::Emit { row: i as u16, err })?;
        if entered {
            emit_entered::<J, L, G>(g, d, log, made, batch, i)?;
        } else if k == Some(K::DamageDealt) {
            had_damage = true;
        }
    }
    if had_damage {
        emit_batch_damage_history::<J, L, G>(g, d, log, rows, batch)?;
    }
    Ok(())
}

/// Emits damage turn-history flags (`WAS_DEALT_DAMAGE_THIS_TURN`,
/// `DEALT_DAMAGE_THIS_TURN`) for positive `DamageDealt` rows in `rows`
/// (CR 120.2a, 120.3, 120.3d, 701.15a).
#[cold]
#[inline(never)]
fn emit_batch_damage_history<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    batch: u16,
) -> Result<(), ActError> {
    use facts::{DEALT_DAMAGE_THIS_TURN as DLT, WAS_DEALT_DAMAGE_THIS_TURN as WAS, id};
    for (i, row) in rows.iter().enumerate() {
        if kind_of(row.kind) != Some(K::DamageDealt) || row.c() == 0 {
            continue;
        }
        for (obj, field, fid) in [
            (row.b, WAS, id::WAS_DEALT_DAMAGE_THIS_TURN),
            (row.a, DLT, id::DEALT_DAMAGE_THIS_TURN),
        ] {
            if obj >= crate::exec::SEAT_LIMIT {
                emit_bf_flag_if_unset::<J, L, G>((g, d, log), obj, (field, fid), (batch, i))?;
            }
        }
    }
    Ok(())
}

/// Whether `ZoneMove` `row` moves an object onto the battlefield from another
/// zone or creates it there once a turn is under way (CR 103.6, 400.7, 403.4).
#[inline]
fn is_bf_entry<G: EmitStore + ?Sized>(g: &mut G, row: &Event) -> bool {
    let r = g.regions();
    if r.turn_plan.turn_no == 0 {
        return false;
    }
    let bf = zone::battlefield(r.n);
    if zone::unpack_dest(row.c()).0 != bf {
        return false;
    }
    row.cause == zone::Cause::Create as u8
        || store::resolve(r.slots, ObjRef::from_u32(row.a))
            .and_then(|si| r.slots.get(usize::from(si)))
            .is_some_and(|s| s.zone != bf)
}

/// Records `ENTERED_THIS_TURN` on the newly entered battlefield permanent
/// `made` (CR 400.7, 403.4).
#[cold]
#[inline(never)]
fn emit_entered<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    made: ObjRef,
    batch: u16,
    at: usize,
) -> Result<(), ActError> {
    if made.incarnation == 0 {
        return Ok(());
    }
    let ev = Event::new(K::Designate, batch)
        .with_a(made.to_u32())
        .with_c(u32::from(facts::id::ENTERED_THIS_TURN));
    emit::<J, L, G>(g, d, log, &ev, &[])
        .map(|_| ())
        .map_err(|err| ActError::Emit {
            row: at as u16,
            err,
        })
}

/// Emits `Designate(id)` on `obj` if it is a live, phased-in battlefield
/// permanent whose `field` bit is still 0.
fn emit_bf_flag_if_unset<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    obj: u32,
    (field, id): (facts::Field, u8),
    (batch, at): (u16, usize),
) -> Result<(), ActError> {
    let needs = {
        let r = g.regions();
        let bf = zone::battlefield(r.n);
        store::resolve(r.slots, ObjRef::from_u32(obj)).is_some_and(|si| {
            let j = usize::from(si);
            r.slots
                .get(j)
                .is_some_and(|s| s.zone == bf && s.status & zone::status::PHASED_OUT == 0)
                && r.facts.get(j).is_some_and(|&w| facts::get(w, field) == 0)
        })
    };
    if !needs {
        return Ok(());
    }
    let ev = Event::new(K::Designate, batch)
        .with_a(obj)
        .with_c(u32::from(id));
    emit::<J, L, G>(g, d, log, &ev, &[])
        .map(|_| ())
        .map_err(|err| ActError::Emit {
            row: at as u16,
            err,
        })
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
        emit_rows::<J, L, G>(g, d, log, gone, batch, pay)?;
        crate::trigger::after_write::<J, L, G>(g, d, log, pcx, (gone, &[]), batch, matches)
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
    emit_rows::<J, L, G>(g, d, log, fell, batch, pay)?;
    crate::trigger::after_write::<J, L, G>(g, d, log, pcx, (fell, &[]), batch, matches)
        .map_err(ActError::Trigger)
}
