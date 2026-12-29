//! `gx-core::act::delayed_source`: the source of a delayed triggered ability as it last existed
//! (CR 603.7d, 608.2h).
//!
//! The source of a delayed trigger is the spell or permanent whose ability made it. It has often
//! left by the time the trigger fires, a spell always, and the trigger still asks what it was: whether
//! its damage is dealt by a red source, how large it was, or whether a creature with protection from
//! black can be its target. So [`note`] gives each waiting record of
//! an object that leaves the object's last-known row, in the batch that moves it (`DelayedAdd` with
//! `delayed_add::SOURCE`, `Delayed.named_lki`). `trigger::held::kept_source` hands the row on as the
//! ability is put on the stack; the record's own reference goes with `DelayedEnd` (D17). A source that
//! was gone before the record was made has its row from the ability that made it (`exec::delay`).
//!
//! Only a record whose ability reads its source ([`reads`]) takes a row, and only a program with such
//! an ability asks at all (`gx_prog::rare::DELAYED_SOURCE`).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Delayed triggers").

use gx_state::event::emit::{NO_LKI, TRIG_LKI_WORDS, delayed_add};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_view::ce::part::Program;
use gx_view::derive::{Buffer, PullCx, Source, ViewId};
use gx_view::trig_index::filter;

use super::ActError;
use super::lki::{departing, is_object_move};
use crate::control::step::none_used;
use crate::replace::ReplError;

/// Whether the delayed trigger of `routine` reads its source.
pub(crate) fn reads(prog: &dyn Program, routine: u16) -> bool {
    prog.trigger_by_routine(routine)
        .is_some_and(|t| gx_prog::delayed::reads_source(&t.effect))
}

/// The next waiting record from row `from` on whose source is `obj` and that has no row of it yet.
fn waiting<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    obj: u32,
    from: usize,
) -> Option<usize> {
    let r = g.regions();
    let used = crate::marks::used_rows(r.delayed_free, r.delayed.len());
    used.filter(|&i| i >= from).find(|&i| {
        r.delayed.get(i).is_some_and(|d| {
            d.source == obj
                && d.named_lki == NO_LKI
                && d.subject_filter & filter::PROGRAM != 0
                && reads(prog, d.routine)
        })
    })
}

/// Gives, before `rows` are written, each waiting record whose source one of them moves the source's
/// last-known row.
#[inline]
pub(crate) fn note<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    pcx: &mut PullCx<'_>,
    rows: &[Event],
    batch: u16,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    let r = g.regions();
    if none_used(r.delayed_free, r.delayed.len()) {
        return Ok(());
    }
    for ev in rows.iter().filter(|ev| is_object_move(ev)) {
        if let Some(first) = waiting(g, pcx.prog, ev.a, 0) {
            keep::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx, ev, first, batch)?;
        }
    }
    Ok(())
}

/// The rows of [`note`] for the move `ev`, whose first waiting record is `row`.
#[cold]
#[inline(never)]
fn keep<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    pcx: &mut PullCx<'_>,
    ev: &Event,
    mut row: usize,
    batch: u16,
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    pcx.pull(&*g, &mut *d, ViewId::Chars)
        .map_err(ReplError::Derive)?;
    let Some((words, facts)) = departing(g, (&*d, pcx.prog), ev) else {
        return Ok(());
    };
    let (cause, n) = match facts {
        true => (delayed_add::SOURCE | delayed_add::FACTS, words.len()),
        false => (delayed_add::SOURCE, TRIG_LKI_WORDS),
    };
    let words = words.get(..n).unwrap_or(&words);
    loop {
        let add = Event::new(K::DelayedAdd, batch)
            .with_cause(cause)
            .with_c(row as u32);
        emit::<J, L, G>(g, d, log, &add, words).map_err(|err| ActError::Emit { row: 0, err })?;
        match waiting(g, pcx.prog, ev.a, row + 1) {
            Some(next) => row = next,
            None => return Ok(()),
        }
    }
}
