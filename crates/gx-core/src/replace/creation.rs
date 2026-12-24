//! `gx-core::replace::creation`: the effects on the creation of tokens (CR 614.1a, 111.1).
//!
//! The tokens one player creates at once are one event, however many rows stage it. So the effects
//! on it are found over all its rows, each is applied once and to every token it meets, and the
//! player orders them for the event, not token by token (CR 614.5, 616.1, 616.1e, 616.1f).
//!
//! Phase 1 settles them at the event's first row ([`settle`]); what is left for a single row then is
//! how that token enters, an event inside the creation (CR 616.1g).
//!
//! Design: [07-replacement.md](../../../../docs/hld/07-replacement.md).

use super::phase1::{answer_row, apply_one, unasked};
use super::{
    Bits, Chosen, DECLINE, EMPTY, Phase1, Reads, ReplError, Rows, decider_in, each_token, narrow,
    probe, rider,
};
use crate::act::entering::late;
use crate::act::shuffle::ShuffleSource;
use gx_state::event::{EmitStore, Event};
use gx_view::derive::{Buffer, PullCx, Source, View};
use gx_view::repl_index::{self, ReplIndex, flags, routine};

/// Whether the entries `cand` a question offers are effects on a creation.
pub(crate) fn on_creation(idx: &ReplIndex<'_>, cand: &Bits) -> bool {
    repl_index::first(cand).is_some_and(|i| routine::form(idx.entry(i).routine) == routine::REPEAT)
}

/// What [`step`] did at a row.
enum Step {
    /// No effect on the creation is left.
    Settled,
    /// An effect was applied or declined: look again.
    Applied,
    /// The player who creates the tokens chooses.
    Ask(Phase1),
}

/// The effects on the creation among the candidates of row `i`; none for a token that cannot be
/// created (CR 111.5, 614.17c).
///
/// Taken out of the candidates before their steps are compared: the steps that come first, control
/// and copy (CR 616.1b, 616.1c), change how the token enters, which is settled after its creation
/// (CR 616.1g). No compiled card has such an effect yet.
fn on_event<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &Rows<'_>,
    i: usize,
) -> Bits {
    let Some(ev) = rows.rows().get(i) else {
        return EMPTY;
    };
    let done = rows.applied_of(i);
    let mut left = probe(reads.g, reads.prog, idx, ch, ev, &done, rows.rows());
    if narrow(idx, &left).1 {
        return EMPTY;
    }
    let mut out = EMPTY;
    while let Some(j) = repl_index::first(&left) {
        repl_index::remove(&mut left, j);
        let form = routine::form(idx.entry(j).routine);
        // Engine point (CR 616.1g, wrong): another effect's "enters tapped" is ordered with them.
        let tapping =
            form == routine::ZONE_REPL && gx_state::mutant::on("entry-ordered-with-creation");
        if form == routine::REPEAT || tapping {
            repl_index::insert(&mut out, j);
        }
    }
    out
}

/// Whether the change entry `i` makes is made at one row for the whole event: a token added, one
/// of each kind, or an optional swap ([`each_token`]). Any other changes each row it meets.
fn at_one_row(idx: &ReplIndex<'_>, i: usize) -> bool {
    let e = idx.entry(i);
    let mode = routine::arg(e.routine) & routine::TOKEN_MASK;
    routine::each_faces(e.routine).is_some()
        || (mode != 0 && (mode != routine::TOKEN_SWAP || e.flags() & flags::OPTIONAL != 0))
}

/// The slot of the token creation row `ev` makes: no two rows of a batch make one in the same slot.
#[inline(always)]
pub(crate) fn slot(ev: &Event) -> u32 {
    ev.a & 0xFFFF
}

/// The slot of the token row `at` makes.
pub(super) fn made(rows: &Rows<'_>, at: usize) -> u32 {
    rows.rows().get(at).map_or(Rows::NONE, slot)
}

/// Settles the effects on the creation at row `at`, then stages the entry of the token it makes
/// ([`late`]), before the row's own effects (CR 616.1g); `Some` is a question. An answer that is not
/// about the creation stays in `chosen`: it was asked after both.
///
/// Out of phase 1's loop, which looks at rows of every kind.
#[cold]
#[inline(never)]
pub(super) fn settle<'a, G: EmitStore + Source>(
    (g, d, pcx): (&mut G, &mut G::Derived, &mut PullCx<'a>),
    rows: &mut Rows<'_>,
    (at, chosen): (usize, &mut Option<Chosen>),
    shuf: Option<&dyn ShuffleSource>,
    entries: &mut late::Late<'a>,
) -> Result<Option<Phase1>, ReplError>
where
    G::Derived: Buffer,
{
    loop {
        let dv: &G::Derived = d;
        let ic = (&repl_index::read(dv)?, &dv.view());
        let reads = &mut Reads {
            g: &mut *g,
            prog: pcx.prog,
        };
        match step(reads, ic, rows, (at, chosen), shuf)? {
            Step::Settled => break,
            Step::Applied => {}
            Step::Ask(ask) => return Ok(Some(ask)),
        }
    }
    if chosen.is_none() && late::due(g, pcx.prog, entries, rows, at) {
        late::stage(g, d, pcx, entries, (rows, at))?;
    }
    Ok(None)
}

/// Whether entry `i` makes other tokens of those created.
fn swaps(idx: &ReplIndex<'_>, i: usize) -> bool {
    routine::arg(idx.entry(i).routine) & routine::TOKEN_MASK == routine::TOKEN_SWAP
}

/// The next effect on the creation event of row `at` (CR 616.1). The event is settled at its first
/// row; a later one has effects of its own only when it joined the batch since.
fn step<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    ic: (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (at, chosen): (usize, &mut Option<Chosen>),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<Step, ReplError> {
    let Some(whose) = rows.rows().get(at).and_then(each_token::creator) else {
        return Ok(Step::Settled);
    };
    let same =
        |rows: &Rows<'_>, i: usize| rows.rows().get(i).and_then(each_token::creator) == Some(whose);
    // Engine point (CR 616.1, 614.5, wrong): each token's effects are found and used by themselves.
    if gx_state::mutant::on("creation-effects-per-token")
        || ((0..at).any(|i| same(rows, i)) && repl_index::is_empty(&on_event(reads, ic, rows, at)))
    {
        return Ok(Step::Settled);
    }
    // Engine point (CR 616.1, wrong): only the effects on the first token are ordered.
    let end = if gx_state::mutant::on("one-of-each-goes-first") {
        at + 1
    } else {
        rows.n
    };
    let mut cand = EMPTY;
    for i in at..end {
        if same(rows, i) {
            let more = on_event(reads, ic, rows, i);
            cand.iter_mut().zip(&more).for_each(|(w, m)| *w |= *m);
        }
    }
    // An answer about how the token enters is the row's own.
    let mine = |c: &Chosen| repl_index::has(&cand, usize::from(c.entry & !DECLINE));
    let (i, answer) = if let Some(c) = chosen.take_if(|c| mine(c)) {
        (usize::from(c.entry & !DECLINE), Some(c))
    } else {
        let Some(first) = repl_index::first(&cand) else {
            return Ok(Step::Settled);
        };
        let n = repl_index::count(&cand);
        let e = ic.0.entry(first);
        if unasked(reads, ic, rows, at, (first, &e, &cand, n)).is_none() {
            let ev = *rows.ev.get(at).ok_or(ReplError::Staging)?;
            return Ok(Step::Ask(Phase1::Choose {
                cursor: at,
                cand,
                own_cand: false,
                decider: decider_in(reads.g, ic.1, &ev, rows.rows()),
            }));
        }
        (first, None)
    };
    take(reads, ic, rows, (at, i, answer), shuf)?;
    Ok(Step::Applied)
}

/// Applies entry `i` to the event whose first row is `at`, or declines it (`answer`), and marks it
/// used for all the tokens of the event (CR 614.5).
fn take<G: EmitStore + Source + ?Sized>(
    reads: &mut Reads<'_, G>,
    (idx, ch): (&ReplIndex<'_>, &View<'_>),
    rows: &mut Rows<'_>,
    (at, i, answer): (usize, usize, Option<Chosen>),
    shuf: Option<&dyn ShuffleSource>,
) -> Result<(), ReplError> {
    let whose = rows.rows().get(at).and_then(each_token::creator);
    let one = at_one_row(idx, i);
    if swaps(idx, i) && answer.is_none_or(|c| c.entry & DECLINE == 0) {
        late::keep_marks(reads.g, reads.prog, rows)?;
    }
    let n = rows.n;
    // The last row first: what an effect adds joins behind its row and moves no row still to do.
    for k in 0..n - at {
        let r = if one { at + k } else { n - 1 - k };
        if rows.rows().get(r).and_then(each_token::creator) != whose {
            continue;
        }
        let met = on_event(reads, (idx, ch), rows, r);
        if !repl_index::has(&met, i) {
            continue;
        }
        let done = if let Some(c) = answer {
            answer_row(reads, idx, ch, rows, (r, &met, c), shuf)?
        } else {
            apply_one(reads.g, (idx, ch), rows, (r, i, 0), shuf)?;
            Some(i)
        };
        if done.is_some() {
            rider::after(reads.g, reads.prog, ch, (idx, rows), r, &idx.entry(i))?;
        }
        if one {
            return Ok(());
        }
    }
    for (row, used) in rows.ev.iter().zip(rows.applied.iter_mut()).take(rows.n) {
        if each_token::creator(row) == whose {
            repl_index::insert(used, i);
        }
    }
    Ok(())
}
