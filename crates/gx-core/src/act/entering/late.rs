//! `gx-core::act::entering::late`: how a created token enters is settled after the creation is
//! (CR 616.1g, 614.12, 614.6).
//!
//! Entering is an event inside the creation, so what changes how the token enters (its own "enters
//! with", the counters another permanent adds) is found once no effect on the creation is left, for
//! the token that is created then. Phase 1 stages it ([`stage`]) once those effects are done at the
//! creation's row, before the effects on the entry ("enters tapped"). A suspended batch saves only
//! that it is done so ([`result::LATE`]): the rows before the cursor have their entry, those after it
//! do not, and at the cursor the question tells ([`crate::replace::creation`]).
//!
//! An entry that asks something before its counters are replaced (read ahead, riot, devour) stops
//! phase 1 there ([`crate::replace::Phase1::Ahead`]); the frame saves the place.

use super::{Which, any, apply, gate, grant, own};
use crate::control::replace::MAX_RUNS;
use crate::replace::{ReplError, Rows, result};
use gx_state::event::{EmitStore, Event, EventKind as K};
use gx_state::zone::Cause;
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, PullCx, Source};

/// What one run of phase 1 has read for the tokens it lets in.
pub(crate) struct Late<'a> {
    /// Whether some permanent grants an entry ([`gate::battlefield_grants`]), once asked.
    gate: Option<bool>,
    /// Those permanents, once read.
    granters: Option<grant::Granters<'a>>,
}

impl Late<'_> {
    /// Nothing read. A function, not a constant: a constant is copied whole, granters' room and all,
    /// each time phase 1 starts.
    #[inline(always)]
    pub(crate) const fn new() -> Self {
        Self {
            gate: None,
            granters: None,
        }
    }
}

/// Whether `ev` creates a token or a copy.
pub(crate) fn is_create(ev: &Event) -> bool {
    ev.kind == K::ZoneMove as u8 && ev.cause == Cause::Create as u8
}

/// Engine point (CR 616.1g, 614.12, wrong): the token first meant settles how the token enters.
fn before_creation() -> bool {
    gx_state::mutant::on("token-entry-before-creation")
}

/// Whether how the tokens `rows` creates enter is staged with the batch: one that takes abilities
/// away as its objects enter (CR 613.1f), which phase 1 cannot see.
///
/// Not saved over a question: with one on such a batch, phase 1 goes on as for any other. No card
/// makes tokens that enter so.
pub(super) fn at_once(
    prog: &dyn Program,
    rows: &[Event],
    payload: &[u16],
    no_abilities: bool,
) -> bool {
    rows.iter().any(is_create)
        && (no_abilities || own::staged_remove_all(prog, rows, payload, None) || before_creation())
}

/// Whether the token of creation row `at` has an entry to stage.
#[cold]
#[inline(never)]
pub(crate) fn due<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    late: &mut Late<'_>,
    rows: &Rows<'_>,
    at: usize,
) -> bool {
    if rows.entered == Rows::ALL || before_creation() {
        return false;
    }
    let Some(ev) = rows.rows().get(at).filter(|e| is_create(e)) else {
        return false;
    };
    if with_batch(rows, ev) {
        return false;
    }
    let own = own::create_entry(prog, ev).is_some();
    let granted = prog.has_entry_grants()
        && *late
            .gate
            .get_or_insert_with(|| gate::battlefield_grants(&mut *g, prog));
    own || granted
}

/// Stages the entry of the token creation row `at` makes, right behind the row. Returns whether it
/// asks something before the counters it enters with are replaced (CR 614.12, 702.136a).
#[cold]
#[inline(never)]
pub(crate) fn stage<'a, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'a>,
    late: &mut Late<'a>,
    (rows, at): (&mut Rows<'_>, usize),
) -> Result<bool, ReplError>
where
    G::Derived: Buffer,
{
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let scan = any(g, pcx.prog, &[ev]);
    if !scan.has_entries() {
        return Ok(false);
    }
    let (n, result) = (rows.n, rows.result);
    let done = apply(
        g,
        d,
        pcx,
        (rows, &[]),
        (scan, Which::Row(at)),
        &mut late.granters,
    );
    let asking =
        |rows: &Rows<'_>| (rows.rows().iter().skip(at + 1)).any(super::chosen::ahead_pending);
    let asked = asking(rows);
    let full = matches!(done, Err(ReplError::Staging));
    if asked && !full {
        super::picks::pass((g, d, pcx), rows, at)?;
    }
    if asked && (full || spare(pcx.prog, rows, at).is_none())
        || (asked || full) && as_older(rows, full, rows.n - n)
    {
        for _ in n..rows.n {
            rows.remove(at + 1);
        }
        *rows.ev.get_mut(at).ok_or(ReplError::Staging)? = ev;
        rows.result = result;
        return Ok(false);
    }
    done.map(|_| asked && asking(rows))
}

/// The rows of a batch that still asks how one of its tokens enters. Fewer than phase 1 works with
/// ([`crate::replace::MAX_ROWS`]): the frame of the question must hold them all on the control stack.
const ASKED_ROWS: usize = 384;
const _: () = assert!(ASKED_ROWS <= crate::replace::MAX_ROWS);

/// Limit (CR 614.12a): the rows the batch has left once creation row `at` has its entry, for what its
/// answers add. `None`: not even its question has room; the token then enters with nothing its text asks for
/// or gives, and the game goes on. Left free are the counters that later tokens which ask nothing enter with,
/// and a row that shows a later token asks. The later questions themselves are not provided for: each is
/// asked while there is room, so a batch whose questions and answers all fit is asked in full.
pub(crate) fn spare(prog: &dyn Program, rows: &Rows<'_>, at: usize) -> Option<usize> {
    let mut keep = 0;
    let mut asks = false;
    if rows.n > ASKED_ROWS / 2 {
        let later = rows.rows().iter().skip(at + 1).filter(|ev| is_create(ev));
        for e in later.filter_map(|ev| own::create_entry(prog, ev)) {
            let first = e.counted().is_some() || e.counter(0, 0).is_some();
            let plain = usize::from(first) + usize::from(e.counter(1, 0).is_some());
            asks |= own::asks_any(&e);
            keep += if own::asks_any(&e) { 0 } else { plain };
        }
    }
    ASKED_ROWS.checked_sub(rows.n + keep + usize::from(asks))
}

/// The flag of a mark row whose token's entry an older engine staged with the batch ([`older`]).
const WITH_BATCH: u8 = 1;

/// Whether an older engine staged the entry of token `ev` with the batch: it is staged, whatever an
/// effect has made of the token since (CR 614.5).
pub(super) fn with_batch(rows: &Rows<'_>, ev: &Event) -> bool {
    rows.rows().iter().any(|r| {
        r.a as u16 == ev.a as u16 && r.flags() == WITH_BATCH && super::chosen::link_of(r).is_some()
    })
}

/// The tokens of the batch an older engine asked for before their creation was settled.
fn asked_older(rows: &Rows<'_>) -> usize {
    let asked = |ev: &&Event| {
        rows.rows().iter().any(|r| {
            r.a as u16 == ev.a as u16
                && r.flags() == WITH_BATCH
                && super::chosen::link_of(r).is_some_and(super::chosen::is_ahead)
        })
    };
    let tokens = rows.rows().iter().filter(|ev| is_create(ev));
    tokens.filter(asked).count()
}

/// Whether an older engine began the batch and it has too many tokens for each one with no mark yet to
/// be asked, with `new` rows each, or is `full` already. It then goes on as that engine did, which gave
/// those tokens no such entry: a saved game never stops here that went on there.
fn as_older(rows: &Rows<'_>, full: bool, new: usize) -> bool {
    let older = asked_older(rows);
    // The rows of each token asked before split the effects used on the creation into one more run
    // of the frame.
    if older == 0 || full || older >= MAX_RUNS {
        return older > 0;
    }
    let has = |ev: &Event| {
        rows.rows()
            .iter()
            .any(|r| r.a as u16 == ev.a as u16 && super::chosen::link_of(r).is_some())
    };
    let others = (rows.rows().iter()).filter(|ev| is_create(ev) && !has(ev));
    rows.n + new * others.count() > ASKED_ROWS
}

/// Records in a batch that creates tokens and stops for a question that their entries are staged
/// after their creation ([`result::LATE`]).
#[cold]
#[inline(never)]
pub(crate) fn staged_so(rows: &mut Rows<'_>) {
    if !before_creation() && rows.rows().iter().any(is_create) {
        rows.result |= result::LATE;
    }
}

/// Reads a batch saved by an engine that staged the entries that ask early (CR 702.155b, 702.136a)
/// with it, before the creation was settled: the tokens from row `cursor` on that have an answer
/// keep that entry ([`with_batch`]), and so does every token with amplify, whose answer leaves no
/// mark (CR 702.38a).
#[inline(always)]
pub(crate) fn older<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    cursor: usize,
) -> Result<(), ReplError> {
    if rows.result & result::LATE != 0 || !rows.rows().iter().any(is_create) {
        return Ok(());
    }
    mark_older(g, prog, rows, cursor)
}

#[cold]
#[inline(never)]
fn mark_older<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
    cursor: usize,
) -> Result<(), ReplError> {
    staged_so(rows);
    let mut i = cursor;
    while let Some(ev) = rows.rows().get(i).copied() {
        i += 1;
        if !is_create(&ev) {
            continue;
        }
        let mut found = false;
        for r in rows.ev.iter_mut().take(rows.n) {
            if r.a as u16 == ev.a as u16
                && super::chosen::link_of(r).is_some_and(super::chosen::is_ahead)
            {
                *r = r.with_flags(WITH_BATCH);
                found = true;
            }
        }
        if !found && own::create_entry(prog, &ev).is_some_and(|e| e.amplify != 0) {
            let me = super::made_ref_of(g, &ev, usize::from(ev.a as u16));
            let none = u32::from(crate::chosen::DEVOUR_LINK);
            let mark = super::chosen::mark_row(ev.batch, me, crate::chosen::DEVOUR_LINK);
            super::insert(rows, i, mark.with_b(none).with_flags(WITH_BATCH))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use gx_view::derive::NoProgram;

    /// Limit (CR 613.1f, 616.1g): a batch that takes all abilities away as its tokens enter is
    /// staged whole, for the tokens first meant. No card makes such tokens.
    #[test]
    fn tokens_that_enter_without_abilities_are_staged_with_the_batch() {
        let token = Event::new(K::ZoneMove, 0).with_cause(Cause::Create as u8);
        let other = Event::new(K::Draw, 0);
        assert!(at_once(&NoProgram, &[other, token], &[], true));
        assert!(!at_once(&NoProgram, &[other, token], &[], false));
        assert!(!at_once(&NoProgram, &[other], &[], true));
    }
}
