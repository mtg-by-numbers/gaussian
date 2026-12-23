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
use gx_state::event::emit::CREATE_PATCH;
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::Cause;
use gx_view::ce::part::Program;
use gx_view::derive::{Source, View};
use gx_view::repl_index::{self, ReplIndex, routine};

/// The player who creates the token of row `ev`, when it is a creation row. A copy with an
/// exception holds its patch there (CR 707.9b): `None`, and it takes the effect by itself.
fn creator(ev: &Event) -> Option<u32> {
    let create = ev.event_kind() == Some(K::ZoneMove) && ev.cause == Cause::Create as u8;
    (create && ev.flags() & CREATE_PATCH == 0).then_some(ev.b >> 24)
}

/// Whether another effect competes for the event with entry `e`, the lowest of the candidates
/// `sub` of creation row `at` that need no choice there (CR 616.1). The effect takes the whole
/// event, so the choice belongs before it: a later row of the event that has more candidates,
/// this entry among them, trades places with row `at`, and the loop looks again.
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
            if let Some(r) = rows.ev.get_mut(..rows.n) {
                r.swap(at, i);
            }
            if let Some(r) = rows.applied.get_mut(..rows.n) {
                r.swap(at, i);
            }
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
    let mut live = idx.live();
    let entry = loop {
        let j = repl_index::first(&live).ok_or(ReplError::Staging)?;
        repl_index::remove(&mut live, j);
        if idx.entry(j) == *e {
            break j;
        }
    };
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
