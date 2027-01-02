//! Departing sources of waiting abilities (CR 113.7a, 603.3, 608.2h, 702.26b): the stage of one source, shared by the
//! batch's stage and by the sources it has no room for. Those are captured and told to their abilities one at a
//! time as the batch is written, before any of its rows runs, so a batch that takes away more than
//! [`MAX_SNAPS`](super::MAX_SNAPS) of them needs no more memory.
//!
//! Limit: the `Lki` rows (`gx-state`'s `LKI_ROWS`), one for each source; past them the batch is a counted capacity
//! stall.
//!
//! Design: [08-triggers.md](../../../../../docs/hld/08-triggers.md).

use gx_state::event::emit::{Regions, source_lki_cause};
use gx_state::event::{EmitStore, Event, EventKind as K, emit};
use gx_state::journal::{FullLog, Journal};
use gx_state::zone;
use gx_view::ce::part::Program;
use gx_view::derive::Buffer;

use super::pending::{
    Asks, PendingImage, PendingStage, emit_pending_snaps, has_pending, pack_pending_lki,
    pending_awaiting, record_pending,
};
use super::target::Packed;
use super::{Snap, StackStage, departs, left, packed, record_for, stack_awaits};
use crate::act::ActError;
use crate::replace::ReplError;

/// Stages the image of the object `ev` takes away for every stack ability and pending trigger that awaits it.
/// One image serves every holder: a stack ability and a pending trigger of the same source stage the same words,
/// so `lki_find` gives them one row (CR 113.7a, 608.2h).
pub(super) fn record_source<B: ?Sized>(
    r: &Regions<'_, B>,
    stack: &[u16],
    pending_any: bool,
    prog: &dyn Program,
    (ev, p): (&Event, &Packed<'_>),
    stacked: &mut StackStage,
    pending: &mut PendingStage,
) -> Result<(), ReplError> {
    let on_stack = !stack.is_empty() && stack_awaits(r, stack, ev.a);
    if !on_stack && !(pending_any && pending_awaiting(r, ev.a).next().is_some()) {
        return Ok(());
    }
    let (words, facts) = pack_pending_lki(ev, p);
    let image = PendingImage::new(words, facts, left::awaited(r, prog, stack, ev.a));
    let on_stack = if stack.is_empty() {
        Ok(())
    } else {
        record_for(
            (r.slots, r.choices, r.lki, r.n),
            stack,
            ev.a,
            image,
            stacked,
        )
    };
    if pending_any {
        record_pending(pending_awaiting(r, ev.a), image, pending)?;
    }
    on_stack
}

/// Emits the `SourceLki` of every staged row of a stack ability.
pub(super) fn emit_stack<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    (stack, images): (&[Snap], &[PendingImage]),
    (asks, batch): (Asks, u16),
) -> Result<(), ActError> {
    for snap in stack {
        let Some(img) = images.get(usize::from(snap.image)) else {
            continue;
        };
        let ev = Event::new(K::SourceLki, batch)
            .with_b(snap.stack_obj)
            .with_cause(
                snap.of
                    | if img.facts {
                        source_lki_cause::FACTS
                    } else {
                        0
                    }
                    | if img.attacked {
                        source_lki_cause::ATTACKED
                    } else {
                        0
                    }
                    | if asks.fought {
                        source_lki_cause::FOUGHT
                    } else {
                        0
                    }
                    | if asks.stickers {
                        source_lki_cause::STICKERS
                    } else {
                        0
                    },
            );
        let n = gx_state::event::emit::TRIG_LKI_WORDS
            + if img.facts { gx_state::facts::WORDS } else { 0 };
        let words = img.lki_words.get(..n).unwrap_or(&img.lki_words);
        emit::<J, L, G>(g, d, log, &ev, words).map_err(|err| ActError::Emit { row: 0, err })?;
    }
    Ok(())
}

/// The sources the batch's stage has no room for, one at a time. No row of the batch has run yet, so one that was
/// told is told the same image again at most, which changes nothing.
#[cold]
#[inline(never)]
pub(super) fn emit_sources<J: Journal, L: FullLog + ?Sized, G: EmitStore + ?Sized>(
    g: &mut G,
    d: &mut G::Derived,
    log: &mut L,
    rows: &[Event],
    (prog, batch): (&dyn Program, u16),
) -> Result<(), ActError>
where
    G::Derived: Buffer,
{
    // Engine point (CR 113.7a, 608.2h): wrong, nothing is known of the sources past the first ones.
    if gx_state::mutant::on("wide-departure-forgets-a-source") {
        return Ok(());
    }
    let asks = Asks::of(prog);
    for ev in rows.iter().filter(|ev| departs(ev)) {
        let (mut stacked, mut pending) = (StackStage::NEW, PendingStage::NEW);
        {
            let v = d.view();
            let (r, (piles, _)) = g.regions_piles();
            let stack = zone::segment(r.order, r.zones, r.index, zone::stack(r.n));
            let pending_any = has_pending(r.pending.len(), r.pending_free);
            let Some(p) = packed(&r, (&v, prog, piles), ev, true) else {
                continue;
            };
            let at = (ev, &p);
            record_source(&r, stack, pending_any, prog, at, &mut stacked, &mut pending)?;
        }
        emit_stack::<J, L, G>(g, d, log, stacked.view(), (asks, batch))?;
        emit_pending_snaps::<J, L, G>(g, d, log, pending.view(), (asks, batch))?;
    }
    Ok(())
}
