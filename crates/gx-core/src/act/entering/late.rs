//! `gx-core::act::entering::late`: how a created token enters is settled after the creation is
//! (CR 616.1g, 614.12, 614.6).
//!
//! Entering is an event inside the creation, so what changes how the token enters (its own "enters
//! with", the counters another permanent adds) is found once no effect on the creation is left, for
//! the token that is created then. Phase 1 stages it ([`stage`]) once those effects are done at the
//! creation's row, before the effects on the entry ("enters tapped"). A suspended batch saves
//! nothing for this: the rows before the cursor have their entry, those after it do not, and at the
//! cursor the question tells ([`crate::replace::creation`]).
//!
//! An entry that asks something before phase 1 (read ahead, riot, devour) is still staged with the
//! batch, for the token first meant (#7045).

use super::{Which, any, apply, gate, grant, own};
use crate::replace::{ReplError, Rows};
use gx_prog::enter::Entry;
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
    if asked_early(rows, ev) {
        return false;
    }
    let own = own::create_entry(prog, ev).is_some();
    let granted = prog.has_entry_grants()
        && *late
            .gate
            .get_or_insert_with(|| gate::battlefield_grants(&mut *g, prog));
    own || granted
}

/// Stages the entry of the token creation row `at` makes, right behind the row, unless it was staged
/// with the batch ([`asks_early`]).
#[cold]
#[inline(never)]
pub(crate) fn stage<'a, G: EmitStore + Source>(
    g: &mut G,
    d: &mut G::Derived,
    pcx: &mut PullCx<'a>,
    late: &mut Late<'a>,
    (rows, at): (&mut Rows<'_>, usize),
) -> Result<(), ReplError>
where
    G::Derived: Buffer,
{
    let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
    let scan = any(g, pcx.prog, &[ev]);
    if scan.has_entries() {
        let which = (scan, Which::Row(at));
        apply(g, d, pcx, (rows, &[]), which, &mut late.granters)?;
    }
    Ok(())
}

/// Whether the entry rows `new` ask something before phase 1 (CR 702.155b, 702.136a): such an entry
/// is staged with the batch, for the token first meant.
fn asks_early(new: &[Event]) -> bool {
    new.iter().any(super::chosen::ahead_pending)
}

/// Whether the batch holds the answered question of token `ev`: its entry was staged with the batch,
/// whatever an effect has made of the token since (CR 614.5).
pub(super) fn asked_early(rows: &Rows<'_>, ev: &Event) -> bool {
    // Engine point (CR 614.5, wrong): the token changed since gets a second entry.
    !gx_state::mutant::on("early-entry-staged-again")
        && rows.rows().iter().any(|r| {
            r.a as u16 == ev.a as u16
                && super::chosen::link_of(r).is_some_and(super::chosen::is_ahead)
        })
}

/// Before an effect makes other tokens of those `rows` creates: a token with devour
/// or amplify keeps a mark of it. Their answer can leave none (CR 702.38a, 702.82a), and the new
/// token no longer shows that its entry is staged ([`asked_early`]).
#[cold]
#[inline(never)]
pub(crate) fn keep_marks<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    rows: &mut Rows<'_>,
) -> Result<(), ReplError> {
    let mut i = 0;
    while let Some(ev) = rows.rows().get(i).copied() {
        i += 1;
        let asks = |e: Entry| e.devour != 0 || e.amplify != 0;
        if is_create(&ev)
            && !asked_early(rows, &ev)
            && own::create_entry(prog, &ev).is_some_and(asks)
        {
            let me = super::made_ref_of(g, &ev, usize::from(ev.a as u16));
            let none = u32::from(crate::chosen::DEVOUR_LINK);
            let mark = super::chosen::mark_row(ev.batch, me, crate::chosen::DEVOUR_LINK);
            super::insert(rows, i, mark.with_b(none))?;
        }
    }
    Ok(())
}

/// Takes the rows staged for the entry of row `i` out again: those added since the batch had `n`
/// rows, from row `at` on. The rows the token was created with (an Aura's `Attach`) stay. Returns
/// the row after them.
pub(super) fn unstage(rows: &mut Rows<'_>, i: usize, (at, n): (usize, usize)) -> usize {
    // Engine point (CR 616.1g, wrong): the token's own rows go too.
    let own = if gx_state::mutant::on("late-entry-drops-created-rows") {
        at - (i + 1)
    } else {
        0
    };
    for _ in 0..rows.n - n + own {
        rows.remove(at - own);
    }
    at - own
}

/// Whether the entry just staged behind creation row `at`, up to row `end`, is not for this pass
/// `which` of [`apply`].
pub(super) fn not_now(which: Which, rows: &Rows<'_>, (at, end): (usize, usize)) -> bool {
    let new = rows.rows().get(at + 1..end).unwrap_or(&[]);
    match which {
        Which::All => false,
        Which::Early => rows.rows().get(at).is_some_and(is_create) && !asks_early(new),
        Which::Row(_) => asks_early(new),
    }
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
