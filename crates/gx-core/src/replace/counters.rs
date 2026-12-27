//! Counter rules of a replacement: a counter on a permanent replaces what
//! would happen to it (CR 122.1c shield; 122.1h finality is the plain
//! `routine::REDIRECT` to exile, [`super::rewrite`]).
//!
//! `routine::COUNTER_INSTEAD` (`arg` is the counter kind): the row becomes a
//! `RemoveCounters` of one counter of that kind on the event's affected
//! object, so a shield counter takes the place of the damage dealt to the
//! permanent or of its destruction. One counter per event, whatever the count
//! (CR 122.1c: one shield counter replaces the whole event); simultaneous
//! damage to the object is one application, one counter (CR 615.13).

use super::{Affected, Event, K, ReplError, Rows, affected, amount, result};
use gx_state::event::EmitStore;
use gx_view::repl_index::routine::{
    self, ALL_PUT_COUNTERS, ALL_PUT_THAT_MANY, ALL_REMOVE_COUNTER, ALL_REMOVE_THAT_MANY,
};

/// Applies counter kind `kind`'s "remove a counter instead" to row `at`
/// (CR 122.1c): the row is replaced by the removal of one counter from the
/// object the row affects. An affected seat (never for this entry: the rules
/// entry's filter is `SELF`, an object) stages nothing and reports the row as
/// modified.
pub(super) fn remove_instead(rows: &mut Rows<'_>, at: usize, kind: u16) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let Affected::Obj(obj) = affected(&ev) else {
        return Ok(result::MODIFIED);
    };
    let damage = ev.event_kind() == Some(K::DamageDealt);
    // One application covers all the simultaneous damage: an earlier row holds the removal.
    if damage && staged_change(rows, at, obj, kind as u8) {
        rows.remove(at);
        return Ok(result::PREVENTED);
    }
    let counter = Event::new(K::RemoveCounters, ev.batch)
        .with_a(obj)
        .with_c(u32::from(kind as u8) | 1 << 8);
    if let Some(r) = rows.ev.get_mut(at) {
        *r = counter;
    }
    if damage {
        absorb_simultaneous(rows, at, obj, Sum::No, kind as u8);
    }
    Ok(result::INSTEAD)
}

/// The +1/+1 counter kind, as a row's counter byte.
const PLUS_ONE: u8 = gx_view::sba_cand::counter::PLUS_ONE;

/// The row of one +1/+1 counter change a prevention staged on object `obj`
/// (CR 615.5): the removal of one counter, or the putting of `n` by player `by`.
fn plus_one(batch: u16, obj: u32, put: bool, n: u32, by: Option<u8>) -> Event {
    let kind = u32::from(PLUS_ONE);
    let k = if put {
        K::AddCounters
    } else {
        K::RemoveCounters
    };
    let ev = Event::new(k, batch)
        .with_a(obj)
        .with_c(kind | n.min(0xFFFF) << 8);
    match by {
        // Engine point (CR 109.5, wrong): the row names no player, so the controller of the
        // permanent is heard as the one who puts them.
        Some(p) if put && !gx_state::mutant::on("prevention-counters-name-no-putter") => {
            ev.with_seat(p)
        }
        _ => ev,
    }
}

/// Applies a prevention of all the damage with a counter rider
/// (`ALL_REMOVE_COUNTER`, `ALL_PUT_COUNTERS`, CR 615.5) to
/// damage row `at`: the damage is gone, and its row becomes the change of the
/// damaged permanent's +1/+1 counters, one removed whatever the damage was, or
/// one put for each 1 damage prevented. A recipient that is not a permanent
/// has no counters: the damage is only prevented. `by` is the player whose
/// effect it is, who puts them (CR 109.5).
pub(super) fn prevent_and_change(
    rows: &mut Rows<'_>,
    at: usize,
    arg: u16,
    by: Option<u8>,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let put = matches!(arg, ALL_PUT_COUNTERS | ALL_PUT_THAT_MANY);
    let many = arg == ALL_REMOVE_THAT_MANY;
    let change_staged =
        matches!(affected(&ev), Affected::Obj(o) if staged_change(rows, at, o, PLUS_ONE));
    // Engine point (CR 615.5, wrong): the counters are left out.
    if gx_state::mutant::on("prevention-counters-dropped") {
        rows.remove(at);
        return Ok(result::PREVENTED);
    }
    // Engine points (CR 615.5, wrong): "that many" removes one; a putting rider puts one counter.
    let n = if many {
        if gx_state::mutant::on("prevention-remove-one-not-many") {
            1
        } else {
            amount(&ev)
        }
    } else if !put {
        rider_count(&ev)
    } else if gx_state::mutant::on("prevention-rider-one-per-event") {
        amount(&ev).min(1)
    } else {
        amount(&ev)
    };
    match affected(&ev) {
        // One change for all simultaneous damage: an earlier row holds it.
        Affected::Obj(_) if change_staged => rows.remove(at),
        Affected::Obj(obj) => {
            let sum = match arg {
                ALL_PUT_COUNTERS => Sum::Prevented,
                ALL_PUT_THAT_MANY | ALL_REMOVE_THAT_MANY => Sum::There,
                _ => Sum::No,
            };
            let n = n.saturating_add(absorb_simultaneous(rows, at, obj, sum, PLUS_ONE));
            if n == 0 {
                rows.remove(at);
                return Ok(result::PREVENTED);
            }
            if let Some(r) = rows.ev.get_mut(at) {
                *r = plus_one(ev.batch, obj, put, n, by);
            }
        }
        _ => rows.remove(at),
    }
    Ok(result::PREVENTED)
}

/// How many counters a removal rider takes: one for the event.
fn rider_count(ev: &Event) -> u32 {
    // Engine point (CR 615.5, wrong): one counter for each 1 damage.
    if gx_state::mutant::on("prevention-rider-once-for-each-damage") {
        amount(ev)
    } else {
        1
    }
}

/// A counter rider's prevention, or a shield counter's, that cannot prevent
/// (CR 615.12): the damage stays, and the removal still takes its counter, as
/// a row after it, once for the simultaneous damage; nothing was prevented, so
/// a putting rider puts none.
pub(super) fn unprevented(
    rows: &mut Rows<'_>,
    at: usize,
    routine_id: u16,
) -> Result<u8, ReplError> {
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let arg = routine::arg(routine_id);
    let shield = routine::form(routine_id) == routine::COUNTER_INSTEAD;
    if !shield && super::then::rider_skipped() {
        return Ok(0);
    }
    let kind = if shield { arg as u8 } else { PLUS_ONE };
    if let Affected::Obj(obj) = affected(&ev)
        && (shield || arg == ALL_REMOVE_COUNTER)
        && !staged_change(rows, at, obj, kind)
    {
        let row = Event::new(K::RemoveCounters, ev.batch)
            .with_a(obj)
            .with_c(u32::from(kind) | 1 << 8);
        rows.insert_child(at, row)?;
    }
    Ok(0)
}

/// Whether routine `id` is a prevention of all the damage with a counter rider.
pub(super) const fn is_rider(id: u16) -> bool {
    routine::form(id) == routine::PREVENT
        && matches!(
            routine::arg(id),
            ALL_REMOVE_COUNTER | ALL_PUT_COUNTERS | ALL_PUT_THAT_MANY | ALL_REMOVE_THAT_MANY
        )
}

/// Engine point (CR 615.5, 122.1c, wrong): each source takes its own counter change.
fn per_source(kind: u8) -> bool {
    if kind == gx_view::sba_cand::counter::SHIELD {
        gx_state::mutant::on("shield-counter-per-source")
    } else {
        gx_state::mutant::on("prevention-rider-per-source")
    }
}

/// Whether a row before `at` already holds this prevention's change of counter
/// kind `kind` for `obj` in the batch: simultaneous damage on one object is one
/// event for the rider and for a shield counter (CR 615.5, 122.1c, 615.13).
pub(super) fn staged_change(rows: &Rows<'_>, at: usize, obj: u32, kind: u8) -> bool {
    if per_source(kind) {
        return false;
    }
    let (Some(me), Some(before)) = (rows.ev.get(at), rows.ev.get(..at)) else {
        return false;
    };
    let kind = u32::from(kind);
    before.iter().any(|r| {
        matches!(r.event_kind(), Some(K::AddCounters | K::RemoveCounters))
            && r.batch == me.batch
            && r.a == obj
            && u32::from(r.c[0]) == kind
    })
}

/// Which of the later damage of the batch [`absorb_simultaneous`] counts.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Sum {
    /// None.
    No,
    /// What is prevented.
    Prevented,
    /// All of it, also what can't be prevented (CR 615.12).
    There,
}

/// Removes the later preventable damage rows on `obj` (this application
/// prevents them); returns the damage `sum` counts. Unpreventable stays.
pub(super) fn absorb_simultaneous(
    rows: &mut Rows<'_>,
    at: usize,
    obj: u32,
    sum: Sum,
    kind: u8,
) -> u32 {
    if per_source(kind) {
        return 0;
    }
    let mut total = 0u32;
    let mut j = at + 1;
    while j < rows.n {
        match rows.ev.get(j).copied() {
            Some(r)
                if r.event_kind() == Some(K::DamageDealt)
                    && matches!(affected(&r), Affected::Obj(o) if o == obj) =>
            {
                let stays = super::shield::unpreventable(Some(&r));
                if sum == Sum::There || (sum == Sum::Prevented && !stays) {
                    total = total.saturating_add(amount(&r));
                }
                if stays {
                    j += 1;
                } else {
                    rows.remove(j);
                }
            }
            _ => j += 1,
        }
    }
    total
}

/// Of the first `n` results `out` of a damage event, a removal of loyalty or defense counters takes
/// no more than the permanent has, less what the earlier rows `done` of the same event take off it
/// (CR 120.3c, 120.3h, 122.1, 510.2): a trigger may ask how many were removed. A removal of none is
/// dropped. The number of results left. Engine point: the damage is said to be removed.
#[inline]
pub(super) fn only_what_is_there<G: EmitStore + ?Sized>(
    g: &mut G,
    done: &[Event],
    out: &mut [Event],
    n: usize,
) -> usize {
    let removal = |e: &Event| e.kind == K::RemoveCounters as u8;
    match out.iter().take(n).position(removal) {
        Some(at) => capped(g, done, out, (n, at)),
        None => n,
    }
}

/// [`only_what_is_there`] of the removal at `at`.
#[cold]
#[inline(never)]
fn capped<G: EmitStore + ?Sized>(
    g: &mut G,
    done: &[Event],
    out: &mut [Event],
    (n, at): (usize, usize),
) -> usize {
    if gx_state::mutant::LIVE && gx_state::mutant::on("removed-counters-are-the-damage") {
        return n;
    }
    let Some(ev) = out.get(at).copied() else {
        return n;
    };
    let id = ev.c() & 0xff;
    let r = g.regions();
    let have = gx_state::store::resolve(r.slots, gx_state::store::ObjRef::from_u32(ev.a))
        .and_then(|si| r.slots.get(usize::from(si)))
        .map_or(0, |s| {
            gx_view::sba_cand::counters_in(r.counter_spill, s, id as u8)
        });
    let same =
        |e: &&Event| e.kind == ev.kind && e.batch == ev.batch && e.a == ev.a && e.c() & 0xff == id;
    let gone: u32 = done.iter().filter(same).map(|e| e.c() >> 8).sum();
    let left = (ev.c() >> 8).min(have.saturating_sub(gone));
    if left == 0 {
        out.copy_within(at + 1..n, at);
        return n - 1;
    }
    if let Some(e) = out.get_mut(at) {
        *e = ev.with_c(id | left << 8);
    }
    n
}
