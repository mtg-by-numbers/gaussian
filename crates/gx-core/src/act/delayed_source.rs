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
//! The text that follows damage a made effect prevented is dealt with alike (CR 615.5): the shield row of the
//! effect takes the row (`ShieldAdd` with `shield_add::SOURCE`, `emit::shield_lki`), [`text`] hands it on to the
//! ability that the text is while it runs, and its reference goes with the shield's.
//!
//! Only a record whose ability reads its source ([`reads`]) takes a row, and only a program with such
//! an ability asks at all (`gx_prog::rare::DELAYED_SOURCE`).
//!
//! Design: [08-triggers.md](../../../../docs/hld/08-triggers.md) ("Delayed triggers").

use gx_state::event::emit::{
    NO_LKI, TRIG_LKI_WORDS, delayed_add, lki_row_facts, lki_to_bytes, maker, shield_add,
    shield_lki, shield_spent, source_lki_cause,
};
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

/// The routine of the text that follows what the shield row `sh` prevents, if it has one (CR 615.5).
pub(crate) fn text_of(
    prog: &dyn Program,
    sh: &gx_state::store::d07_replacement::Shield,
) -> Option<u16> {
    // Engine point (CR 608.2h, wrong): what made a prevention that a text follows is not remembered.
    gx_view::repl_index::body_text(prog, sh)
        .filter(|_| !gx_state::mutant::on("shield-text-source-forgotten"))
}

/// The next shield row from `from` on that `obj` made, whose text reads it and which has no row of it yet.
fn followed<G: EmitStore + ?Sized>(
    g: &mut G,
    prog: &dyn Program,
    obj: u32,
    from: usize,
) -> Option<usize> {
    let r = g.regions();
    let mut used =
        crate::marks::used_rows(r.shields_free, r.shields.len()).skip_while(|&i| i < from);
    used.find(|&i| {
        r.shields.get(i).is_some_and(|sh| {
            maker(r.lki, sh) == obj
                && shield_lki(sh) == NO_LKI
                && text_of(prog, sh).is_some_and(|t| reads(prog, t))
        })
    })
}

/// The holders of a last-known row of their source that waits: where the next one is, and the event that gives
/// it the row.
type Holder<G> = (fn(&mut G, &dyn Program, u32, usize) -> Option<usize>, K);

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
    const {
        assert!(
            delayed_add::SOURCE == shield_add::SOURCE && delayed_add::FACTS == shield_add::FACTS
        )
    };
    let r = g.regions();
    let holders: [(bool, Holder<G>); 2] = [
        (
            none_used(r.delayed_free, r.delayed.len()),
            (waiting::<G>, K::DelayedAdd),
        ),
        (
            none_used(r.shields_free, r.shields.len()),
            (followed::<G>, K::ShieldAdd),
        ),
    ];
    for (_, of) in holders.into_iter().filter(|(none, _)| !none) {
        for ev in rows.iter().filter(|ev| is_object_move(ev)) {
            if let Some(first) = of.0(g, pcx.prog, ev.a, 0) {
                keep::<J, L, G>((&mut *g, &mut *d, &mut *log), pcx, ev, (of, first), batch)?;
            }
        }
    }
    Ok(())
}

/// The rows of [`note`] for the move `ev`, whose first holder of `next` is `row`.
#[cold]
#[inline(never)]
fn keep<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    pcx: &mut PullCx<'_>,
    ev: &Event,
    ((next, kind), mut row): (Holder<G>, usize),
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
        let add = Event::new(kind, batch).with_cause(cause).with_c(row as u32);
        emit::<J, L, G>(g, d, log, &add, words).map_err(|err| ActError::Emit { row: 0, err })?;
        match next(g, pcx.prog, ev.a, row + 1) {
            Some(next) => row = next,
            None => return Ok(()),
        }
    }
}

/// A text of `source` that follows damage is the ability `on` now: hands it the last-known row of `source` that
/// a shield keeps, and ends a shield that stood for this text alone (CR 608.2h, 615.5).
#[cold]
#[inline(never)]
pub(crate) fn text<J: Journal, L: FullLog + ?Sized, G: EmitStore + Source>(
    (g, d, log): (&mut G, &mut G::Derived, &mut L),
    source: u32,
    on: u32,
    batch: u16,
) -> Result<(), gx_state::event::EmitError>
where
    G::Derived: Buffer,
{
    const N: usize = TRIG_LKI_WORDS + gx_state::facts::WORDS;
    let r = g.regions();
    let mut kept = crate::marks::used_rows(r.shields_free, r.shields.len()).filter_map(|i| {
        let sh = r.shields.get(i)?;
        (shield_lki(sh) != NO_LKI && maker(r.lki, sh) == source).then_some((i, sh))
    });
    let Some(first) = kept.next() else {
        return Ok(());
    };
    let done = core::iter::once(first)
        .chain(kept)
        .find(|(_, sh)| shield_spent(sh))
        .map(|(i, _)| i);
    let Some(l) = r.lki.get(usize::from(shield_lki(first.1))) else {
        return Ok(());
    };
    let facts = lki_row_facts(l, r.lki_spill).unwrap_or(0);
    let mut w = [0u16; N];
    gx_state::event::emit::bytes_to_words(&lki_to_bytes(l), &mut w);
    if let Some(x) = w.get_mut(TRIG_LKI_WORDS..) {
        x.copy_from_slice(&gx_state::facts::to_words(facts));
    }
    let ev = Event::new(K::SourceLki, batch)
        .with_b(on)
        .with_cause(source_lki_cause::FACTS);
    emit::<J, L, G>(g, d, log, &ev, &w)?;
    if let Some(i) = done {
        let end = Event::new(K::ShieldEnd, batch).with_c(i as u32);
        emit::<J, L, G>(g, d, log, &end, &[])?;
    }
    Ok(())
}
