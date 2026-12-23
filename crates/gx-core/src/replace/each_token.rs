//! `gx-core::replace::each_token`: "if you would create a token of one of these kinds, instead
//! create one of each" (CR 614.1a, 111.1).
//!
//! The sentence is one replacement effect, so it is one entry: with no other effect nobody is
//! asked (CR 616.1), and it applies once, to the whole event. Every creation row it meets becomes
//! the first face, and one token of each other face joins it as a child row. The entry is then
//! spent for all the rows that player creates, those it did not meet too: what another effect
//! turns them into later is the same event, modified (CR 614.5).
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::{Bits, ReplEntry, ReplError, Rows, affected_ok, narrow, probe};
use crate::act::entering::{create_owner, own::create_patch};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::Cause;
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{self, ReplIndex, flags, routine};

/// The player who creates the token of row `ev`, when it is a creation row.
fn creator(ev: &Event) -> Option<u8> {
    let create = ev.event_kind() == Some(K::ZoneMove) && ev.cause == Cause::Create as u8;
    create.then(|| create_owner(ev))
}

/// The index of entry `e`.
fn index_of(idx: &ReplIndex<'_>, e: &ReplEntry) -> Option<usize> {
    let mut live = idx.live();
    while let Some(j) = repl_index::first(&live) {
        repl_index::remove(&mut live, j);
        if idx.entry(j) == *e {
            return Some(j);
        }
    }
    None
}

/// Entry `i`, a token rider ([`routine::is_token_rider`]), was applied to or declined for
/// creation row `at`. One that is one change to the event ("plus an additional token", or an
/// optional swap with its source's other faces) is then used up for every token the player
/// creates in it, and stays so whichever row comes first later (CR 614.5).
#[cold]
#[inline(never)]
pub(super) fn used(idx: &ReplIndex<'_>, rows: &mut Rows<'_>, at: usize, i: usize) {
    let e = idx.entry(i);
    // Whether a creation that is not the event's first takes the entry by itself.
    let later = Event::new(K::ZoneMove, 0).with_a(0xFFFF);
    let each = super::tokens::once_for_event(&e, &later, rows.rows(), |_| true);
    // Engine point (CR 614.5, wrong): only the token it was taken at counts it as used.
    if each || gx_state::mutant::on("one-of-each-first-token-counts") {
        return;
    }
    let whose = rows.rows().get(at).and_then(creator);
    let mut spent = rows.applied_of(at);
    repl_index::insert(&mut spent, i);
    let mut left = spent;
    while let Some(j) = repl_index::first(&left) {
        repl_index::remove(&mut left, j);
        let o = idx.entry(j);
        let face = o.source == e.source
            && routine::is_token_rider(o.routine)
            && e.flags() & o.flags() & flags::OPTIONAL != 0;
        if j != i && !face {
            repl_index::remove(&mut spent, j);
        }
    }
    for (row, done) in rows.ev.iter().zip(rows.applied.iter_mut()).take(rows.n) {
        if whose.is_some() && creator(row) == whose {
            done.iter_mut().zip(&spent).for_each(|(w, s)| *w |= *s);
        }
    }
}

/// Whether another effect competes for the event with entry `e`, the lowest of the candidates
/// `sub` of creation row `at` that need no choice there (CR 616.1). The effect takes the whole
/// event, so the choice belongs before it: a later row of the event that has more candidates,
/// this entry among them, comes before row `at`, and the loop looks again.
#[inline(always)]
pub(super) fn contested<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ic: (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    at: usize,
    (e, first, sub): (&ReplEntry, usize, &Bits),
) -> bool {
    routine::each_faces(e.routine).is_some() && trade(g, prog, ic, rows, at, (first, sub))
}

#[cold]
#[inline(never)]
fn trade<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    at: usize,
    (first, sub): (usize, &Bits),
) -> bool {
    let whose = rows.rows().get(at).and_then(creator);
    // Engine point (CR 616.1, wrong): only the effects on the first token are ordered.
    if whose.is_none() || gx_state::mutant::on("one-of-each-goes-first") {
        return false;
    }
    let taken = rows.applied_of(at);
    for i in at + 1..rows.n {
        let Some(row) = rows.rows().get(i).copied() else {
            continue;
        };
        if creator(&row) != whose {
            continue;
        }
        let done = rows.applied_of(i);
        let cand = probe(g, prog, idx, ch, &row, &done, rows.rows());
        let (more, _) = narrow(idx, &cand);
        // What row `at` has already taken was chosen for the event, on whichever row.
        let new = more
            .iter()
            .zip(sub.iter().zip(&taken))
            .any(|(m, (s, t))| m & !(s | t) != 0);
        if new && repl_index::has(&more, first) {
            // The patch a copy holds is made before it (CR 707.9b).
            let id = u32::from(create_patch(&row));
            let patch = (at..i).find(|&p| {
                let r = rows.rows().get(p);
                id != 0 && r.is_some_and(|r| r.kind == K::PatchAdd as u8 && r.c() == id)
            });
            if let Some(p) = patch {
                rows.lift(p, at);
            }
            rows.lift(i, at + usize::from(patch.is_some()));
            return true;
        }
    }
    false
}

/// After entry `e`, a [`routine::TOKEN_EACH`] rider whose faces are `faces` (the first and how
/// many follow), applied to creation row `at`: the same for every other row of the event it
/// meets, and the entry marked applied on them all.
#[cold]
#[inline(never)]
pub(super) fn after<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (idx, rows): (&ReplIndex<'_>, &mut Rows<'_>),
    (at, e, faces): (usize, &ReplEntry, (u16, u16)),
) -> Result<(), ReplError> {
    let whose = rows.rows().get(at).and_then(creator);
    let entry = index_of(idx, e).ok_or(ReplError::Staging)?;
    // Engine point (CR 614.5, wrong): each token takes the effect by itself.
    let alone = gx_state::mutant::on("one-of-each-for-each-token");
    // The last row first: what is added joins behind its row and moves no row still to do. A row
    // before `at` has met every effect it can.
    for i in (0..rows.n).rev() {
        let Some(row) = rows.rows().get(i).copied() else {
            continue;
        };
        if i != at {
            let mut done = rows.applied_of(i);
            if alone || whose.is_none() || creator(&row) != whose || repl_index::has(&done, entry) {
                continue;
            }
            let meets = i > at && affected_ok(g, prog, ch, e, (&row, rows.rows()));
            repl_index::insert(&mut done, entry);
            rows.set_applied(i, done)?;
            if !meets {
                continue;
            }
        }
        set(g, prog, ch, (idx, &mut *rows), (i, e, faces))?;
    }
    Ok(())
}

/// After token rider `e` applied to creation row `at`: its token, and the rider used up
/// ([`used`]).
pub(super) fn rider<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (idx, rows): (&ReplIndex<'_>, &mut Rows<'_>),
    at: usize,
    e: &ReplEntry,
) -> Result<(), ReplError> {
    super::tokens::rider(g, prog, ch, (idx, &mut *rows), at, e)?;
    if let Some(i) = index_of(idx, e) {
        used(idx, rows, at, i);
    }
    Ok(())
}

/// Makes row `at` the first of `faces` and adds a token of each other one, as the riders that do
/// one of the two make them ([`super::tokens::rider`]).
fn set<G: EmitStore + Source + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    ch: &View<'_>,
    (idx, rows): (&ReplIndex<'_>, &mut Rows<'_>),
    (at, e, (first, more)): (usize, &ReplEntry, (u16, u16)),
) -> Result<(), ReplError> {
    let mut one = *e;
    one.routine = routine::code(routine::REPEAT, routine::TOKEN_SWAP | first);
    super::tokens::rider(g, prog, ch, (idx, &mut *rows), at, &one)?;
    // Engine point (CR 614.5, wrong): each added face counts the tokens the ones before it added.
    let again = gx_state::mutant::on("one-of-each-counts-its-own");
    // A child joins right after the row: the last face first keeps the printed order.
    for k in (1..=more).rev() {
        one.routine = routine::code(routine::REPEAT, routine::TOKEN_PLUS | (first + k));
        for _ in 0..if again { 1 << (k - 1) } else { 1 } {
            super::tokens::rider(g, prog, ch, (idx, &mut *rows), at, &one)?;
        }
    }
    Ok(())
}

/// Engine point (CR 614.1a, 616.1, wrong): one such effect alone is asked about.
#[inline(always)]
pub(super) fn asked(e: &ReplEntry) -> bool {
    gx_state::mutant::on("one-of-each-asked-alone") && routine::each_faces(e.routine).is_some()
}
