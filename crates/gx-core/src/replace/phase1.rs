//! Phase 1's loop (07 "Flow"): each member replaced to completion, stopping
//! at the first choice.
//!
//! The loop writes no store row (phase 1 writes nothing), so one pull of
//! `repl_index` keeps the index and `chars` current for every row and every
//! rewrite (#379). Only a final `DamageDealt` row's results pull again (a
//! `chars` pull, in `advance`); the index is pulled once more after one, a
//! fresh-mask test when nothing moved.

use super::{
    Chosen, DECLINE, Phase1, PullCx, Reads, ReplError, Rows, advance, alike, apply_entry, narrow,
    owner_of, probe, protection, result, rider, shield_answer_ok,
};
use crate::act::shuffle::ShuffleSource;
use gx_state::event::{EmitStore, EventKind as K};
use gx_view::derive::{Buffer, Source, View};
use gx_view::repl_index::{self, Bits, ReplIndex, flags};

/// Phase 1 from row `cursor` (07 "Flow"): each member replaced to
/// completion; `chosen` is an entry the decider picked for row `cursor`, or
/// [`super::DECLINE`] with an optional entry it declined. A lone candidate
/// applies with no choice only when it is mandatory, and so does the first of
/// several that are one ability over again ([`super::alike`]; 07 "Replace
/// frame step").
pub fn phase1<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    cursor: usize,
    chosen: Option<Chosen>,
) -> Result<Phase1, ReplError>
where
    G::Derived: Buffer,
{
    phase1_via(g, d, pcx, rows, cursor, chosen, None)
}

/// [`phase1`] with an optional chance source for die rerolls (CR 706.2b).
pub fn phase1_via<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'_>,
    rows: &mut Rows<'_>,
    mut cursor: usize,
    mut chosen: Option<Chosen>,
    shuf: Option<&dyn ShuffleSource>,
) -> Result<Phase1, ReplError>
where
    G::Derived: Buffer,
{
    let mut stale = true;
    while cursor < rows.n {
        if stale {
            // The pull refreshes `chars` first; both are then read shared.
            repl_index::refresh_only(g, d, &pcx.prog, &mut pcx.work)?;
            stale = false;
        }
        let dv: &G::Derived = d;
        let idx = repl_index::read(dv)?;
        let ch = dv.view();
        let ev = *rows.ev.get(cursor).ok_or(ReplError::Staging)?;
        // CR 702.16e: protection prevents the damage before any entry.
        if protection::prevents(g, pcx.prog, &ch, &ev) {
            rows.remove(cursor);
            rows.result |= result::PREVENTED;
            chosen = None;
            continue;
        }
        let (ap, rs) = (rows.applied_of(cursor), rows.rows());
        let cand = probe(g, pcx.prog, &idx, &ch, &ev, &ap, rs);
        if let Some(c) = chosen.take() {
            if let Some(i) = answer_row(
                &mut Reads {
                    g: &mut *g,
                    prog: pcx.prog,
                },
                &idx,
                &ch,
                rows,
                (cursor, &cand, c),
                shuf,
            )? {
                rider::after(g, pcx.prog, &ch, (&idx, rows), cursor, &idx.entry(i))?;
            }
            continue;
        }
        if repl_index::is_empty(&cand) {
            stale = ev.event_kind() == Some(K::DamageDealt);
            cursor = advance(g, d, pcx, rows, cursor)?;
            continue;
        }
        let (sub, cant) = narrow(&idx, &cand);
        let first = repl_index::first(&sub).unwrap_or(0);
        let e = idx.entry(first);
        let mandatory = e.flags() & flags::OPTIONAL == 0;
        let n = repl_index::count(&sub);
        // A shield two sources contend for is the shield's player's choice
        // (CR 615.7), even when it is the lone candidate.
        let lone = n == 1
            && mandatory
            && !super::shield_contested(
                &mut Reads {
                    g: &mut *g,
                    prog: pcx.prog,
                },
                &idx,
                &ch,
                rows,
                cursor,
                first,
            );
        if cant || lone || (n > 1 && alike::all(g, &idx, &ch, &sub, (first, &e))) {
            apply_one(g, (&idx, &ch), rows, (cursor, first, 0), shuf)?;
            rider::after(g, pcx.prog, &ch, (&idx, rows), cursor, &e)?;
            continue;
        }
        // A lone entry its affected object's owner decides (903.9b) asks
        // that owner; otherwise the 616.1 decider chooses.
        let owner = (n == 1 && repl_index::commander::owner_decides(&e))
            .then(|| owner_of(g, ev.a))
            .flatten();
        let decider = owner.unwrap_or_else(|| super::decider_in(g, &ch, &ev, rows.rows()));
        return Ok(Phase1::Choose {
            cursor,
            cand: sub,
            decider,
        });
    }
    if rows.result & result::HAS_PATCH != 0 {
        prune_orphan_patches(rows);
    }
    Ok(Phase1::Done)
}

/// Drops any staged `PatchAdd` whose token creation was replaced away in phase 1 (CR 707.9b).
#[cold]
#[inline(never)]
fn prune_orphan_patches(rows: &mut Rows<'_>) {
    rows.result &= !result::HAS_PATCH;
    if rows.rows().iter().any(|e| e.kind == K::CeAdd as u8) {
        return;
    }
    for i in (0..rows.n).rev() {
        let Some(ev) = rows.ev.get(i).filter(|e| e.kind == K::PatchAdd as u8) else {
            continue;
        };
        let id = ev.c() as u8;
        let held = rows.rows().iter().any(|r| {
            r.kind == K::ZoneMove as u8
                && r.cause == gx_state::zone::Cause::Create as u8
                && r.flags() & gx_state::event::emit::CREATE_PATCH != 0
                && (r.b >> 24) as u8 == id
        });
        if !held {
            rows.remove(i);
        }
    }
}

/// The decider's answer `c` for row `at` among candidates `cand`: apply
/// the entry (with split amount for a contested finite shield), or decline an
/// optional entry or declinable contested shield (it joins the applied set).
fn answer_row<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    idx: &ReplIndex<'_>,
    ch: &View<'_>,
    rows: &mut Rows<'_>,
    (at, cand, c): (usize, &Bits, Chosen),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<Option<usize>, ReplError> {
    let (sub, _) = narrow(idx, cand);
    let i = usize::from(c.entry & !DECLINE);
    if !repl_index::has(&sub, i) || !shield_answer_ok(reads, idx, ch, rows, at, i, c) {
        return Err(ReplError::NotCandidate(c.entry));
    }
    if c.entry & DECLINE != 0 {
        if let Some(a) = rows.applied.get_mut(at) {
            repl_index::insert(a, i);
        }
        // Engine point (CR 614.1a, 616.1, wrong): a declined optional token
        // replacement still makes its token.
        if gx_state::mutant::on("token-may-declined-applies")
            && repl_index::routine::is_token_rider(idx.entry(i).routine)
        {
            return Ok(Some(i));
        }
        return Ok(None);
    }
    apply_one(reads.g, (idx, ch), rows, (at, i, c.amount), shuf)?;
    Ok(Some(i))
}

/// [`apply_entry`], or its chance twin for a coin or die roll when `shuf` is given (CR 705.3, 706.2).
#[inline(always)]
fn apply_one<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (at, i, amount): (usize, usize, u8),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<(), ReplError> {
    if shuf.is_some() && rows.ev.get(at).is_some_and(|e| e.kind == K::Chance as u8) {
        return super::chance::apply_entry(g, idx, rows, (at, i), shuf);
    }
    apply_entry(g, idx, ch, rows, at, i, amount)
}
