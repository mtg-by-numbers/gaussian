//! `gx-core::act::joins`: what a batch puts onto the battlefield attacking is an attacking creature as it
//! enters (CR 508.4), so effects on attacking creatures apply to it before anything looks at what entered
//! (CR 611.3c, 603.6a).
//!
//! The effect stages a [`marker`] row behind the moves it covers: a `DeclareAttacker` that names no attacker,
//! only what is attacked, or the attacker it blocks ([`blocks`], CR 509.4). The marker is not a row to emit. Once the batch's rows are written, and before its
//! triggers are matched, [`join`] puts each permanent they brought onto that attack, if it can attack there.
//! It covers the moves in front of it, back to the marker before; what a replacement adds to them (CR 614.1a)
//! stands among them. A batch that waits for a choice keeps its rows, and the marker with them.
//!
//! "Creatures you control enter tapped and attacking instead" is a replacement effect ([`arrive`], CR 614.1d): its
//! marker names the object that enters, and what that attacks is still to be chosen ([`ASKED`]) by its controller as
//! it enters. The batch waits for it as it does for the host of an Aura that isn't cast
//! (`control::replace::entry::attacks`), one question for each such object. Nothing can happen between the
//! question and the answer, so the defender is still there; a player who leaves instead of answering takes the
//! permanent along (CR 800.4a), and with a defender who leaves the list is made anew. The answer makes it a marker like any other,
//! and [`write`] refuses one with no answer.
//!
//! Cost: one test a row, shared with the reflexive marks ([`marked`]).
//!
//! Design: [10-combat.md](../../../../docs/hld/10-combat.md).

use gx_state::event::emit::CREATE_EXTRA;
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::store::ObjRef;
use gx_state::zone::{self, Cause};
use gx_view::derive::{Buffer, PullCx, Source, ViewId};

use super::quiet::emit_rows;
use super::shuffle::Pay;
use super::{ActError, tally};
use crate::replace::{ReplError, Rows};

/// The `cause` byte of a marker row (a real `DeclareAttacker` carries none).
const MARK: u8 = 0xa6;
/// A marker's `flags`, as every row of what enters attacking: it was not declared.
const ENTERED: u8 = 1;
/// A marker's `flags` bit: what enters blocks `b`, it does not attack it.
const BLOCKS: u8 = 2;
/// A marker's `flags` bit: what `a`, the object that enters, attacks is not chosen yet. Such a row is never written.
const ASKED: u8 = 4;
/// Rows heard at a time.
const HEARD: usize = 32;

/// The marker for an attack on `target`.
pub(crate) const fn marker(target: u32) -> Event {
    Event::new(K::DeclareAttacker, 0)
        .with_a(ObjRef::NONE.to_u32())
        .with_b(target)
        .with_cause(MARK)
        .with_flags(ENTERED)
}

/// The marker for the block of attacker `atk` (CR 509.4).
pub(crate) const fn blocks(atk: u32) -> Event {
    marker(atk).with_flags(ENTERED | BLOCKS)
}

/// Whether `ev` is a marker whose defender its controller is still to choose.
#[inline(always)]
pub(crate) fn asked(ev: &Event) -> bool {
    is(ev) && ev.flags() & ASKED != 0
}

/// The move at row `at` puts something onto the battlefield tapped, and attacking what its controller chooses
/// (CR 508.4, 614.1d). An effect that says itself what it attacks keeps that. Outside of its controller's
/// combat it enters tapped alone (CR 506.3b, 508.4).
#[cold]
pub(crate) fn arrive<G: EmitStore + ?Sized>(
    g: &mut G,
    rows: &mut Rows<'_>,
    at: usize,
) -> Result<(), ReplError> {
    // Engine point (CR 508.4, wrong): it enters tapped and attacks nothing.
    if gx_state::mutant::on("enters-tapped-and-idle") {
        return Ok(());
    }
    // Engine point (CR 508.4, wrong): what the effect that put it there says it attacks is chosen anew.
    let said = |r: &Event| is(r) && !asked(r) && !gx_state::mutant::on("said-attack-chosen-anew");
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let plan = &g.regions().turn_plan;
    let (active, step) = (plan.active, plan.cursor);
    let si = usize::from(ObjRef::from_u32(ev.a).slot);
    if rows.rows().iter().any(said)
        || !crate::control::combat::declared::in_combat_phase(step)
        || super::entering::own::counted_ctl(g, si, &ev) != active
    {
        return Ok(());
    }
    let me = super::entering::made_ref_of(g, &ev, si);
    let behind = rows.rows().iter().skip(at + 1);
    let next = behind.take_while(|r| r.kind != K::ZoneMove as u8).count();
    let row = Event {
        batch: ev.batch,
        ..marker(0).with_a(me).with_flags(ENTERED | ASKED)
    };
    rows.insert_plain(at + next, row)
}

/// Whether `ev` is a marker row.
#[inline(always)]
pub(crate) fn is(ev: &Event) -> bool {
    ev.kind == K::DeclareAttacker as u8 && ev.cause == MARK
}

/// Whether `rows` holds a reflexive mark (`trigger::repl_reflex`), and whether a marker: such a batch is never
/// quiet. A replacement may have left the marker alone. One test a row finds that there is neither.
#[inline(always)]
pub(super) fn marked(rows: &[Event]) -> (bool, bool) {
    let may = |e: &Event| e.kind == K::LinkSet as u8 || e.kind == K::DeclareAttacker as u8;
    if rows.iter().any(may) {
        which(rows)
    } else {
        (false, false)
    }
}

/// [`marked`] for a batch with a row of either kind.
#[cold]
#[inline(never)]
fn which(rows: &[Event]) -> (bool, bool) {
    (crate::trigger::repl_reflex::any(rows), rows.iter().any(is))
}

/// Whether `ev` brings something onto the battlefield of an `n`-seat store.
pub(crate) fn enters(n: usize, ev: &Event) -> bool {
    ev.kind == K::ZoneMove as u8 && zone::unpack_dest(ev.c()).0 == zone::battlefield(n)
}

/// Whether row `at` of `rows` is a marker with nothing left to cover: what would have entered left with its
/// owner (CR 800.4a).
pub(crate) fn idle(n: usize, rows: &[Event], at: usize) -> bool {
    rows.get(at).is_some_and(is) && !rows.iter().any(|e| enters(n, e))
}

/// The marker that covers the move at row `i`: the next one, else (the rows were put in turn order) the last.
fn covering(rows: &[Event], i: usize) -> Option<&Event> {
    let behind = rows.iter().skip(i).find(|e| is(e));
    behind.or_else(|| rows.iter().rev().find(|e| is(e)))
}

/// Writes `rows` and what is counted of them (`pre`). With markers among them (`joins`), which are no rows to
/// write, what entered is then put onto its attack ([`join`]).
#[inline(always)]
pub(super) fn write<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    rows: &[Event],
    (batch, pay, pre): (u16, Pay<'_>, Option<&tally::Pre<'_>>),
    joins: bool,
    matches: &mut crate::trigger::Matches<'_>,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if joins {
        if rows.iter().any(asked) {
            return Err(ActError::Replace(ReplError::Staging));
        }
        let mut base = 0usize;
        for run in rows.split(is) {
            emit_rows::<J, L, G>(
                g,
                d,
                log,
                pcx.prog,
                (run, batch, pay),
                Some((matches, base)),
            )?;
            base += run.len() + 1;
        }
    } else {
        emit_rows::<J, L, G>(g, d, log, pcx.prog, (rows, batch, pay), Some((matches, 0)))?;
    }
    if let Some(pre) = pre {
        tally::write::<J, L, G>((g, d, log, pcx), rows, batch, pre)?;
    }
    if joins {
        join::<J, L, G>((g, d, log, pcx), rows, batch)?;
    }
    Ok(())
}

/// Puts what the written `rows` brought onto the battlefield onto the attack or the block their markers name, and
/// lets the triggers hear it (CR 508.4, 509.4). Anything that can't fight there only enters (506.3).
#[cold]
#[inline(never)]
fn join<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    rows: &[Event],
    batch: u16,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 508.4, 611.3c): wrong, it attacks only after it has entered.
    if gx_state::mutant::on("attacks-after-it-entered") {
        return Ok(());
    }
    let n = g.regions().n;
    let mut on = [Event::ZERO; HEARD];
    let mut k = 0;
    for (i, ev) in rows.iter().enumerate().filter(|(_, e)| enters(n, e)) {
        let Some(m) = covering(rows, i) else { continue };
        // Engine point (CR 508.4, 614.1a): wrong, what a replacement adds to a creation attacks only after it.
        if ev.cause == Cause::Create as u8
            && ev.flags() & CREATE_EXTRA == CREATE_EXTRA
            && gx_state::mutant::on("added-token-attacks-after-it-entered")
        {
            continue;
        }
        let slot = ObjRef::from_u32(ev.a).slot;
        let Some(s) = g.regions().slots.get(usize::from(slot)) else {
            continue;
        };
        let incarnation = s.incarnation;
        let o = ObjRef { slot, incarnation }.to_u32();
        pcx.pull(&*g, d, ViewId::Chars).map_err(ReplError::Derive)?;
        let joined = if m.flags() & BLOCKS != 0 {
            crate::exec::entered_blocker(g, d, (o, m.b), pcx.prog.side_flags())
        } else {
            [crate::exec::entered_attacker(g, d, o, m.b), None, None]
        };
        for row in joined.into_iter().flatten() {
            let row = Event { batch, ..row };
            emit::<J, L, G>(g, d, log, &row, &[])
                .map_err(|err| ActError::Emit { row: i as u16, err })?;
            if k == HEARD {
                // Engine point (CR 508.4): wrong, no trigger hears more than the last few of many.
                if !gx_state::mutant::on("first-of-many-attackers-unheard") {
                    hear::<J, L, G>((g, d, log, pcx), &on, batch)?;
                }
                k = 0;
            }
            if let Some(at) = on.get_mut(k) {
                *at = row;
                k += 1;
            }
        }
    }
    hear::<J, L, G>((g, d, log, pcx), on.get(..k).unwrap_or(&[]), batch)
}

/// The triggers on a creature that enters attacking (CR 508.4), for the attackers `rows`.
fn hear<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log, pcx): (&mut G, &mut G::Derived, &mut L, &mut PullCx<'_>),
    rows: &[Event],
    batch: u16,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    if rows.is_empty() {
        return Ok(());
    }
    let left = super::lki::LeftRows::default();
    crate::trigger::with_matches(rows.len(), |m| {
        crate::trigger::after_write::<J, L, G>(g, d, log, pcx, (rows, left), batch, m)
    })
    .map_err(ActError::Trigger)
}
